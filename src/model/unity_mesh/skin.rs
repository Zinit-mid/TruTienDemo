use super::{half, Channel, MeshGlb, Reader, Stream};
use anyhow::{bail, ensure, Result};
use glam::{Mat4, Vec3};
use serde_json::{json, Map, Value};

const MAX_JOINTS: usize = 4096;

pub(super) struct Skin {
    inverse: Vec<Mat4>,
    rest: Vec<Mat4>,
    hashes: Vec<u32>,
}

impl Skin {
    pub(super) fn read(reader: &mut Reader<'_>) -> Result<Self> {
        for _ in 0..4 {
            ensure!(reader.u32()? == 0, "Mesh Unity có blend shape chưa hỗ trợ");
        }
        let raw = reader.array(MAX_JOINTS, 64)?;
        let mut inverse = Vec::with_capacity(raw.len() / 64);
        let mut rest = Vec::with_capacity(raw.len() / 64);
        let reflect = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        for matrix in raw.as_chunks::<64>().0 {
            let mut elements = [0.0; 16];
            for (element, bytes) in elements.iter_mut().zip(matrix.as_chunks::<4>().0) {
                *element = f32::from_le_bytes(*bytes);
            }
            // Unity serializes matrix fields row by row. glam and glTF use columns.
            let unity = Mat4::from_cols_array(&elements).transpose();
            ensure!(
                unity.is_finite()
                    && elements[12..16] == [0.0, 0.0, 0.0, 1.0]
                    && unity.determinant().is_finite()
                    && unity.determinant() != 0.0,
                "Inverse bind matrix Unity không hợp lệ"
            );
            let bind = reflect * unity * reflect;
            let pose = bind.inverse();
            ensure!(pose.is_finite(), "Không đảo được bind matrix Unity");
            // A glTF node matrix must be decomposable into rotation, scale and translation.
            let axes =
                [pose.x_axis, pose.y_axis, pose.z_axis].map(|axis| axis.truncate().try_normalize());
            let [Some(x), Some(y), Some(z)] = axes else {
                bail!("Tư thế xương Unity có trục không hợp lệ");
            };
            ensure!(
                x.dot(y).abs().max(x.dot(z).abs()).max(y.dot(z).abs()) <= 1e-4,
                "Tư thế xương Unity có shear, cần cây xương gốc để xuất GLB"
            );
            inverse.push(bind);
            rest.push(pose);
        }
        let hashes = reader
            .array(MAX_JOINTS, 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| u32::from_le_bytes(*bytes))
            .collect::<Vec<_>>();
        ensure!(
            hashes.is_empty() || hashes.len() == inverse.len(),
            "Số bone hash và bind matrix Unity không khớp"
        );
        reader.take(4)?; // Root bone hash does not encode hierarchy.
        reader.array(MAX_JOINTS, 24)?; // Bone bounds
        ensure!(
            reader.u32()? == 0,
            "Mesh Unity có số ảnh hưởng xương biến thiên chưa hỗ trợ"
        );
        Ok(Self {
            inverse,
            rest,
            hashes,
        })
    }

    pub(super) fn attributes(
        &self,
        glb: &mut MeshGlb,
        attributes: &mut Map<String, Value>,
        count: usize,
        channels: &[Channel],
        streams: &[Stream],
        vertices: &[u8],
    ) -> Result<()> {
        let weights = channels.get(12).copied().filter(|c| c.dimension > 0);
        let joints = channels.get(13).copied().filter(|c| c.dimension > 0);
        if self.inverse.is_empty() {
            ensure!(
                weights.is_none() && joints.is_none(),
                "Mesh Unity có trọng số nhưng thiếu bind matrix"
            );
            return Ok(());
        }
        let (Some(weights), Some(joints)) = (weights, joints) else {
            bail!("Mesh Unity thiếu kênh trọng số hoặc chỉ mục xương");
        };
        ensure!(
            weights.dimension == joints.dimension,
            "Số thành phần trọng số và chỉ mục xương không khớp"
        );
        ensure!(
            matches!(weights.format, 0 | 1 | 2 | 4),
            "Định dạng trọng số xương Unity chưa hỗ trợ"
        );
        ensure!(
            matches!(joints.format, 6..=11),
            "Định dạng chỉ mục xương Unity chưa hỗ trợ"
        );

        let weight_size = weights.component_size()?;
        let joint_size = joints.component_size()?;
        let weight_stream = streams[weights.stream];
        let joint_stream = streams[joints.stream];
        let start = glb.bin.len();
        let mut normalized = Vec::with_capacity(count);
        for vertex in 0..count {
            let weight_at = weight_stream.offset + weights.offset + vertex * weight_stream.stride;
            let joint_at = joint_stream.offset + joints.offset + vertex * joint_stream.stride;
            let mut indices = [0u16; 4];
            let mut values = [0.0f32; 4];
            for slot in 0..weights.dimension {
                let value = &vertices[weight_at + slot * weight_size..][..weight_size];
                let weight = match weights.format {
                    0 => f32::from_le_bytes(value.try_into()?),
                    1 => half(u16::from_le_bytes(value.try_into()?)),
                    2 => f32::from(value[0]) / 255.0,
                    _ => f32::from(u16::from_le_bytes(value.try_into()?)) / 65535.0,
                };
                ensure!(
                    weight.is_finite() && weight >= 0.0,
                    "Trọng số xương Unity không hợp lệ"
                );
                if weight == 0.0 {
                    continue;
                }
                let raw = &vertices[joint_at + slot * joint_size..][..joint_size];
                ensure!(
                    joints.format != 7 || raw[0] <= i8::MAX as u8,
                    "Chỉ mục xương Unity âm"
                );
                let index = match joint_size {
                    1 => u32::from(raw[0]),
                    2 => u32::from(u16::from_le_bytes(raw.try_into()?)),
                    _ => u32::from_le_bytes(raw.try_into()?),
                };
                ensure!(
                    (index as usize) < self.inverse.len(),
                    "Chỉ mục xương Unity vượt số bind matrix"
                );
                let index = index as u16;
                let target = (0..slot)
                    .find(|&i| values[i] > 0.0 && indices[i] == index)
                    .unwrap_or(slot);
                indices[target] = index;
                values[target] += weight;
            }
            let sum: f32 = values.iter().sum();
            ensure!(
                sum.is_finite() && sum > 0.0,
                "Đỉnh Unity không có trọng số xương hợp lệ"
            );
            normalized.push(values.map(|weight| weight / sum));
            for joint in indices {
                glb.bin.extend(joint.to_le_bytes());
            }
        }
        let joints = glb.accessor(
            start,
            Some(34962),
            json!({"componentType":5123,"count":count,"type":"VEC4"}),
        );
        let start = glb.bin.len();
        for weight in normalized.into_iter().flatten() {
            glb.bin.extend(weight.to_le_bytes());
        }
        let weights = glb.accessor(
            start,
            Some(34962),
            json!({"componentType":5126,"count":count,"type":"VEC4"}),
        );
        attributes.insert("JOINTS_0".into(), json!(joints));
        attributes.insert("WEIGHTS_0".into(), json!(weights));
        Ok(())
    }

    pub(super) fn add_to_document(self, glb: &mut MeshGlb, document: &mut Value) {
        if self.inverse.is_empty() {
            return;
        }
        let first_joint = 2;
        let joints: Vec<_> = (first_joint..first_joint + self.rest.len()).collect();
        let mut nodes = vec![
            document["nodes"][0].clone(),
            json!({"name":"Unity Bind Pose","children":joints}),
        ];
        nodes[0]["skin"] = json!(0);
        nodes.extend(self.rest.into_iter().enumerate().map(|(i, matrix)| {
            let name = self.hashes.get(i).map_or_else(
                || format!("Joint_{i}"),
                |hash| format!("Joint_{i}_{hash:08X}"),
            );
            json!({"name":name,"matrix":matrix.to_cols_array()})
        }));
        let count = self.inverse.len();
        let start = glb.bin.len();
        for value in self
            .inverse
            .into_iter()
            .flat_map(|bind| bind.to_cols_array())
        {
            glb.bin.extend(value.to_le_bytes());
        }
        let inverse = glb.accessor(
            start,
            None,
            json!({"componentType":5126,"count":count,"type":"MAT4"}),
        );
        document["nodes"] = json!(nodes);
        document["scenes"][0]["nodes"] = json!([0, 1]);
        document["skins"] = json!([{"name":"Unity Bind Pose","skeleton":1,"joints":joints,"inverseBindMatrices":inverse}]);
    }
}
