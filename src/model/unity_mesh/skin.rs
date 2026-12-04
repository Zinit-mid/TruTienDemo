use super::{half_to_f32, Channel, MeshGlb, Reader, Stream};
use crate::{catalog::Asset, source};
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
            ensure!(
                decomposable(&pose),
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
                    1 => half_to_f32(u16::from_le_bytes(value.try_into()?)),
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

    pub(super) fn add_to_document(self, asset: &Asset, glb: &mut MeshGlb, document: &mut Value) {
        if self.inverse.is_empty() {
            return;
        }
        let first_joint = 2;
        let joints: Vec<_> = (first_joint..first_joint + self.rest.len()).collect();
        let mut notes = Vec::new();
        let mut rig = match source::unity_mesh_rig(asset, self.rest.len()) {
            Ok(rig) => rig,
            Err(error) => {
                notes.push(format!(
                    "Không dựng được cây xương từ dữ liệu cảnh Unity: {error:#}"
                ));
                None
            }
        };
        if let Some(rig) = &mut rig {
            notes.append(&mut rig.notes);
        }
        let localized = rig.as_ref().and_then(|rig| {
            let mut matrices = rig
                .joints
                .iter()
                .enumerate()
                .map(|(i, joint)| {
                    joint
                        .parent
                        .map_or(self.rest[i], |parent| self.inverse[parent] * self.rest[i])
                })
                .collect::<Vec<_>>();
            if !matrices.iter().all(decomposable) {
                notes.push("Bind pose Unity có xương bị lệch trục. Bỏ cây xương cảnh".to_owned());
                return None;
            }
            // A joint whose Transform parent is its parent joint takes its scene pose,
            // which is the rest pose Unity animates from. Other joints keep the bind pose.
            let scene = rig
                .joints
                .iter()
                .zip(&mut matrices)
                .map(|(joint, matrix)| match joint.frame {
                    Some(frame) if joint.direct_parent && decomposable(&frame) => {
                        *matrix = frame;
                        true
                    }
                    _ => false,
                })
                .collect::<Vec<_>>();
            Some((matrices, scene))
        });
        let resolved = localized.is_some();
        let skin_name = if resolved {
            "Unity Scene Rig"
        } else {
            "Unity Bind Pose"
        };
        let mut nodes = vec![document["nodes"][0].clone(), json!({"name":skin_name})];
        nodes[0]["skin"] = json!(0);
        let mut children = vec![Vec::new(); joints.len() + first_joint];
        for (i, matrix) in self.rest.into_iter().enumerate() {
            let (name, matrix, parent) =
                if let (Some(rig), Some((matrices, _))) = (&rig, &localized) {
                    (
                        rig.joints[i].name.clone(),
                        matrices[i],
                        rig.joints[i].parent.map_or(1, |index| first_joint + index),
                    )
                } else {
                    let name = self.hashes.get(i).map_or_else(
                        || format!("Joint_{i}"),
                        |hash| format!("Joint_{i}_{hash:08X}"),
                    );
                    (name, matrix, 1)
                };
            children[parent].push(first_joint + i);
            nodes.push(json!({"name":name,"matrix":matrix.to_cols_array()}));
        }
        for (node, children) in nodes
            .iter_mut()
            .zip(children)
            .filter(|(_, children)| !children.is_empty())
        {
            node["children"] = json!(children);
        }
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
        if let (Some(rig), Some((matrices, scene))) = (rig, localized) {
            add_animations(
                glb,
                document,
                &mut nodes,
                first_joint,
                rig,
                (&matrices, &scene),
                &mut notes,
            );
        }
        if !notes.is_empty() {
            let mut extras = Map::new();
            extras.insert(crate::model::UNITY_NOTES.to_owned(), json!(notes));
            document["asset"]["extras"] = Value::Object(extras);
        }
        document["nodes"] = json!(nodes);
        document["scenes"][0]["nodes"] = json!([0, 1]);
        document["skins"] =
            json!([{"name":skin_name,"skeleton":1,"joints":joints,"inverseBindMatrices":inverse}]);
    }
}

fn add_animations(
    glb: &mut MeshGlb,
    document: &mut Value,
    nodes: &mut [Value],
    first_joint: usize,
    rig: source::UnityRig,
    (matrices, scene): (&[Mat4], &[bool]),
    notes: &mut Vec<String>,
) {
    let mut animations = Vec::new();
    for clip in rig.clips {
        // Tracks are local to the Transform parent. A joint that keeps its bind pose
        // can only be animated when that pose matches its Transform.
        let total = clip.tracks.len();
        let tracks = clip
            .tracks
            .into_iter()
            .filter(|(joint, _)| {
                scene[*joint]
                    || rig.joints[*joint]
                        .frame
                        .is_some_and(|frame| frame.abs_diff_eq(matrices[*joint], 1e-4))
            })
            .collect::<Vec<_>>();
        if tracks.len() < total && notes.len() <= 32 {
            notes.push(if tracks.is_empty() {
                format!(
                    "Bỏ clip \"{}\": xương được animate có tư thế cảnh khác bind pose",
                    clip.name
                )
            } else {
                format!(
                    "Clip \"{}\": bỏ {}/{total} track trên xương có tư thế cảnh khác bind pose",
                    clip.name,
                    total - tracks.len()
                )
            });
        }
        if tracks.is_empty() {
            continue;
        }
        let mut channels = Vec::new();
        let mut samplers = Vec::new();
        for (joint, track) in tracks {
            let node = &mut nodes[first_joint + joint];
            if node
                .as_object_mut()
                .and_then(|node| node.remove("matrix"))
                .is_some()
            {
                let (scale, rotation, translation) =
                    matrices[joint].to_scale_rotation_translation();
                node["translation"] = json!(translation.to_array());
                node["rotation"] = json!(rotation.to_array());
                node["scale"] = json!(scale.to_array());
            }
            let count = track.times.len();
            let start = glb.bin.len();
            for time in &track.times {
                glb.bin.extend(time.to_le_bytes());
            }
            let input = glb.accessor(
                start,
                None,
                json!({
                    "componentType":5126,"count":count,"type":"SCALAR",
                    "min":[track.times[0]],"max":[track.times[count-1]],
                }),
            );
            let start = glb.bin.len();
            let dimensions = track.property.dimensions();
            let mut write = |sample: [f32; 4]| {
                for component in &sample[..dimensions] {
                    glb.bin.extend(component.to_le_bytes());
                }
            };
            let (interpolation, sample_count) = match track.samples {
                source::UnitySamples::Cubic(samples) => {
                    samples.into_iter().flatten().for_each(&mut write);
                    ("CUBICSPLINE", 3 * count)
                }
                source::UnitySamples::Step(samples) => {
                    samples.into_iter().for_each(&mut write);
                    ("STEP", count)
                }
                source::UnitySamples::Linear(samples) => {
                    samples.into_iter().for_each(&mut write);
                    ("LINEAR", count)
                }
            };
            let output = glb.accessor(start, None, json!({
                "componentType":5126,"count":sample_count,"type":if dimensions == 4 {"VEC4"} else {"VEC3"},
            }));
            channels.push(json!({"sampler":samplers.len(),"target":{"node":first_joint+joint,"path":track.property.path()}}));
            samplers.push(json!({"input":input,"output":output,"interpolation":interpolation}));
        }
        animations.push(json!({"name":clip.name,"channels":channels,"samplers":samplers}));
    }
    if !animations.is_empty() {
        document["animations"] = json!(animations);
    }
}

fn decomposable(matrix: &Mat4) -> bool {
    let axes =
        [matrix.x_axis, matrix.y_axis, matrix.z_axis].map(|axis| axis.truncate().try_normalize());
    let [Some(x), Some(y), Some(z)] = axes else {
        return false;
    };
    matrix.is_finite() && x.dot(y).abs().max(x.dot(z).abs()).max(y.dot(z).abs()) <= 1e-4
}
