use super::{HashMap, Interpolation, Primitive, ReadOutputs, Result, Vec3, MAX_ATTRIBUTES};
use anyhow::{anyhow, ensure};
use gltf::accessor::{DataType, Dimensions, Iter};

const MAX_TARGETS: usize = 256;

pub(super) struct MorphTarget {
    pub(super) positions: Option<Vec<Vec3>>,
    pub(super) normals: Option<Vec<Vec3>>,
    pub(super) tangents: Option<Vec<Vec3>>,
}

fn read_vec3_delta<'a, 'b>(
    accessor: Option<gltf::Accessor<'a>>,
    label: &str,
    data: impl Fn(gltf::Buffer<'a>) -> Option<&'b [u8]> + Copy,
    count: usize,
    remap: &HashMap<usize, usize>,
    attributes: &mut usize,
) -> Result<Option<Vec<Vec3>>> {
    let Some(accessor) = accessor else {
        return Ok(None);
    };
    *attributes = attributes.saturating_add(count);
    ensure!(
        *attributes <= MAX_ATTRIBUTES,
        "Morph target vượt giới hạn dữ liệu xem trước"
    );
    ensure!(
        accessor.count() == count
            && accessor.dimensions() == Dimensions::Vec3
            && accessor.data_type() == DataType::F32,
        "Dữ liệu {label} của morph target không hợp lệ"
    );
    let values = Iter::<[f32; 3]>::new(accessor, data)
        .ok_or_else(|| anyhow!("Thiếu dữ liệu {label} của morph target"))?;
    let mut deltas = vec![Vec3::ZERO; remap.len()];
    let mut decoded = 0;
    for (index, value) in values.enumerate() {
        let value = Vec3::from_array(value);
        ensure!(value.is_finite(), "Tọa độ morph target không hợp lệ");
        if let Some(&vertex) = remap.get(&index) {
            deltas[vertex] = value;
            decoded += 1;
        }
    }
    ensure!(decoded == remap.len(), "Thiếu đỉnh của morph target");
    Ok(Some(deltas))
}

pub(super) fn targets<'a, 'b>(
    primitive: &gltf::Primitive<'a>,
    data: impl Fn(gltf::Buffer<'a>) -> Option<&'b [u8]> + Copy,
    count: usize,
    remap: &HashMap<usize, usize>,
    attributes: &mut usize,
) -> Result<Vec<MorphTarget>> {
    let targets = primitive.morph_targets();
    ensure!(
        targets.len() <= MAX_TARGETS,
        "Mô hình có quá nhiều morph target"
    );
    targets
        .map(|target| {
            Ok(MorphTarget {
                positions: read_vec3_delta(
                    target.positions(),
                    "POSITION",
                    data,
                    count,
                    remap,
                    attributes,
                )?,
                normals: read_vec3_delta(
                    target.normals(),
                    "NORMAL",
                    data,
                    count,
                    remap,
                    attributes,
                )?,
                tangents: read_vec3_delta(
                    target.tangents(),
                    "TANGENT",
                    data,
                    count,
                    remap,
                    attributes,
                )?,
            })
        })
        .collect()
}

pub(super) fn default_weights(
    nodes: &[gltf::Node<'_>],
    primitives: &[Primitive],
) -> Result<HashMap<usize, Vec<f32>>> {
    let mut defaults: HashMap<usize, Vec<f32>> = HashMap::new();
    for primitive in primitives {
        let node = &nodes[primitive.node];
        let count = primitive.morph_targets.len();
        if let Some(previous) = defaults.get(&primitive.node) {
            ensure!(
                previous.len() == count,
                "Số morph target khác nhau trong một mesh"
            );
            continue;
        }
        let mesh = node.mesh().expect("Primitive đã được đọc từ mesh của node");
        ensure!(
            mesh.primitives()
                .all(|part| part.morph_targets().len() == count),
            "Số morph target khác nhau trong một mesh"
        );
        let weights = node
            .weights()
            .or_else(|| mesh.weights())
            .map_or_else(|| vec![0.0; count], <[f32]>::to_vec);
        ensure!(
            weights.len() == count && weights.iter().all(|weight| weight.is_finite()),
            "Trọng số mặc định của morph target không hợp lệ"
        );
        defaults.insert(primitive.node, weights);
    }
    defaults.retain(|_, weights| !weights.is_empty());
    Ok(defaults)
}

pub(super) struct MorphTrack {
    pub(super) node: usize,
    times: Vec<f32>,
    values: Vec<f32>,
    width: usize,
    interpolation: Interpolation,
}

impl MorphTrack {
    pub(super) fn read<'a, 'b>(
        channel: gltf::animation::Channel<'a>,
        data: impl Fn(gltf::Buffer<'a>) -> Option<&'b [u8]> + Copy,
        width: usize,
        budget: &mut usize,
    ) -> Option<Self> {
        let sampler = channel.sampler();
        let count = sampler.input().count();
        let interpolation = sampler.interpolation();
        let stride = if interpolation == Interpolation::CubicSpline {
            3
        } else {
            1
        };
        let output = count.checked_mul(width)?.checked_mul(stride)?;
        let cost = count.checked_add(output)?;
        if count == 0
            || sampler.input().dimensions() != Dimensions::Scalar
            || sampler.input().data_type() != DataType::F32
            || sampler.output().dimensions() != Dimensions::Scalar
            || sampler.output().count() != output
            || cost > *budget
        {
            return None;
        }
        *budget -= cost;
        let reader = channel.reader(data);
        let times: Vec<_> = reader.read_inputs()?.collect();
        let ReadOutputs::MorphTargetWeights(weights) = reader.read_outputs()? else {
            return None;
        };
        let values: Vec<_> = weights.into_f32().collect();
        if times.len() != count
            || values.len() != output
            || times.iter().any(|time| !time.is_finite() || *time < 0.0)
            || times.windows(2).any(|pair| pair[0] >= pair[1])
            || values.iter().any(|weight| !weight.is_finite())
        {
            return None;
        }
        Some(Self {
            node: channel.target().node().index(),
            times,
            values,
            width,
            interpolation,
        })
    }

    pub(super) fn duration(&self) -> f32 {
        self.times[self.times.len() - 1]
    }

    pub(super) fn sample(&self, time: f32) -> Option<Vec<f32>> {
        let next = self.times.partition_point(|&key| key <= time);
        let previous = next.saturating_sub(1);
        let cubic = self.interpolation == Interpolation::CubicSpline;
        let stride = if cubic { 3 } else { 1 };
        let value = |key: usize, offset: usize| {
            let start = (key * stride + offset) * self.width;
            &self.values[start..start + self.width]
        };
        let start = value(previous, usize::from(cubic));
        if next == 0 || next == self.times.len() || self.interpolation == Interpolation::Step {
            return Some(start.to_vec());
        }
        let end = value(next, usize::from(cubic));
        let duration = self.times[next] - self.times[previous];
        let t = (time - self.times[previous]) / duration;
        let mut result = Vec::with_capacity(self.width);
        if cubic {
            let t2 = t * t;
            let t3 = t2 * t;
            let outgoing = value(previous, 2);
            let incoming = value(next, 0);
            for i in 0..self.width {
                result.push(
                    start[i] * (2.0 * t3 - 3.0 * t2 + 1.0)
                        + outgoing[i] * (duration * (t3 - 2.0 * t2 + t))
                        + end[i] * (-2.0 * t3 + 3.0 * t2)
                        + incoming[i] * (duration * (t3 - t2)),
                );
            }
        } else {
            result.extend(start.iter().zip(end).map(|(a, b)| a * (1.0 - t) + b * t));
        }
        result
            .iter()
            .all(|weight| weight.is_finite())
            .then_some(result)
    }
}
