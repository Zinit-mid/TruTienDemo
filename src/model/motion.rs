use anyhow::{anyhow, ensure, Result};
use glam::{Mat4, Quat, Vec3, Vec4};
use gltf::{
    animation::{util::ReadOutputs, Interpolation},
    mesh::{Mode, Semantic},
    scene::Transform,
};
use std::collections::{HashMap, HashSet};

mod morph;
use morph::MorphTrack;

const MAX_TRIANGLES: usize = 13_333;
const MAX_NODES: usize = 32_768;
const MAX_KEYFRAMES: usize = 1_000_000;
const MAX_ATTRIBUTES: usize = 2_000_000;

type Edge = [[f32; 3]; 2];

#[derive(Default)]
pub struct Pose {
    pub lines: Vec<Edge>,
    pub bones: Vec<Edge>,
    pub surfaces: Vec<Surface>,
}

pub struct Surface {
    pub material: Option<usize>,
    pub textured: bool,
    pub vertices: Vec<SurfaceVertex>,
}

#[derive(Clone, Copy)]
pub struct SurfaceVertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub has_morph: bool,
    pub playable: bool,
    tracks: Vec<Track>,
    morph_tracks: Vec<MorphTrack>,
}

impl Clip {
    fn time(&self, seconds: f32) -> f32 {
        if seconds.is_finite() {
            seconds.clamp(0.0, self.duration)
        } else {
            0.0
        }
    }
}

pub struct SpriteAnchorNode {
    pub index: usize,
    pub name: String,
}

struct Track {
    node: usize,
    times: Vec<f32>,
    values: Vec<Vec4>,
    property: Property,
    interpolation: Interpolation,
}

#[derive(Clone, Copy)]
enum Property {
    Translation,
    Rotation,
    Scale,
}

#[derive(Clone, Copy)]
enum Local {
    Matrix(Mat4),
    Trs {
        translation: Vec3,
        rotation: Quat,
        scale: Vec3,
    },
}

impl Local {
    fn matrix(self) -> Mat4 {
        match self {
            Self::Matrix(matrix) => matrix,
            Self::Trs {
                translation,
                rotation,
                scale,
            } => Mat4::from_scale_rotation_translation(scale, rotation, translation),
        }
    }

    fn apply(&mut self, property: Property, value: Vec4) {
        if let Self::Trs {
            translation,
            rotation,
            scale,
        } = self
        {
            match property {
                Property::Translation => *translation = value.truncate(),
                Property::Rotation => *rotation = Quat::from_array(value.to_array()).normalize(),
                Property::Scale => *scale = value.truncate(),
            }
        }
    }
}

impl Track {
    fn sample(&self, time: f32) -> Vec4 {
        let stride = if self.interpolation == Interpolation::CubicSpline {
            3
        } else {
            1
        };
        let value = |key: usize| self.values[key * stride + (stride / 2)];
        let next = self.times.partition_point(|&key| key <= time);
        if next == 0 {
            return value(0);
        }
        let last = next - 1;
        if next == self.times.len() || self.interpolation == Interpolation::Step {
            return value(last);
        }
        let duration = self.times[next] - self.times[last];
        let t = (time - self.times[last]) / duration;
        if self.interpolation == Interpolation::CubicSpline {
            let t2 = t * t;
            let t3 = t2 * t;
            return value(last) * (2.0 * t3 - 3.0 * t2 + 1.0)
                + self.values[last * 3 + 2] * (duration * (t3 - 2.0 * t2 + t))
                + value(next) * (-2.0 * t3 + 3.0 * t2)
                + self.values[next * 3] * (duration * (t3 - t2));
        }
        if matches!(self.property, Property::Rotation) {
            let a = Quat::from_array(value(last).to_array()).normalize();
            let b = Quat::from_array(value(next).to_array()).normalize();
            Vec4::from_array(a.slerp(b, t).to_array())
        } else {
            value(last).lerp(value(next), t)
        }
    }
}

struct Skin {
    joints: Vec<usize>,
    inverse: Vec<Mat4>,
}

struct Primitive {
    node: usize,
    skin: Option<usize>,
    material: Option<usize>,
    textured: bool,
    vertices: Vec<Vertex>,
    triangles: Vec<[usize; 3]>,
    morph_positions: Vec<Option<Vec<Vec3>>>,
}

struct Vertex {
    point: Vec3,
    uv: [f32; 2],
    color: [f32; 4],
    weights: Vec<(usize, f32)>,
}

pub(super) struct Scene {
    locals: Vec<Local>,
    parents: Vec<Option<usize>>,
    order: Vec<usize>,
    skins: Vec<Option<Skin>>,
    primitives: Vec<Primitive>,
    morph_defaults: HashMap<usize, Vec<f32>>,
    bone_edges: Vec<[usize; 2]>,
    pub(super) clips: Vec<Clip>,
    pub(super) sprite_anchors: Vec<SpriteAnchorNode>,
    center: Vec3,
    extent: f32,
    warnings: Vec<String>,
}

impl Scene {
    pub(super) fn read(doc: &gltf::Document, buffers: &[Vec<u8>]) -> Result<Self> {
        let data = |buffer: gltf::Buffer<'_>| buffers.get(buffer.index()).map(Vec::as_slice);
        let roots = doc
            .default_scene()
            .or_else(|| doc.scenes().next())
            .ok_or_else(|| anyhow!("Không có scene"))?;
        let count = doc.nodes().len();
        ensure!(count <= MAX_NODES, "Mô hình vượt giới hạn node xem trước");
        let mut parents = vec![None; count];
        let locals: Vec<_> = doc
            .nodes()
            .map(|node| {
                for child in node.children() {
                    ensure!(
                        parents[child.index()].replace(node.index()).is_none(),
                        "Một node có nhiều cha"
                    );
                }
                Ok(match node.transform() {
                    Transform::Matrix { matrix } => {
                        Local::Matrix(Mat4::from_cols_array_2d(&matrix))
                    }
                    Transform::Decomposed {
                        translation,
                        rotation,
                        scale,
                    } => Local::Trs {
                        translation: Vec3::from_array(translation),
                        rotation: Quat::from_array(rotation).normalize(),
                        scale: Vec3::from_array(scale),
                    },
                })
            })
            .collect::<Result<_>>()?;
        let order = hierarchy(
            doc,
            doc.nodes()
                .filter(|node| parents[node.index()].is_none())
                .map(|node| node.index()),
        );
        ensure!(order.len() == count, "Cây node có chu trình");
        let mut depth = vec![0; count];
        for &node in &order {
            depth[node] = parents[node].map_or(0, |parent| depth[parent] + 1);
            ensure!(depth[node] < 256, "Cây mô hình lồng quá sâu");
        }
        let visible = hierarchy(doc, roots.nodes().map(|node| node.index()));
        let nodes: Vec<_> = doc.nodes().collect();
        let used_skins: HashSet<_> = visible
            .iter()
            .filter_map(|&i| nodes[i].skin().map(|s| s.index()))
            .collect();
        let mut joint_count = 0;
        let skins: Vec<_> = doc
            .skins()
            .map(|skin| {
                if !used_skins.contains(&skin.index()) {
                    return Ok(None);
                }
                let joints: Vec<_> = skin.joints().map(|joint| joint.index()).collect();
                joint_count += joints.len();
                ensure!(joint_count <= MAX_NODES, "Mô hình vượt giới hạn số xương");
                let reader = skin.reader(data);
                let inverse = if let Some(accessor) = skin.inverse_bind_matrices() {
                    ensure!(
                        accessor.count() >= joints.len(),
                        "Thiếu inverse bind matrix cho xương"
                    );
                    reader
                        .read_inverse_bind_matrices()
                        .ok_or_else(|| anyhow!("Thiếu inverse bind matrix"))?
                        .take(joints.len())
                        .map(|matrix| Mat4::from_cols_array_2d(&matrix))
                        .collect()
                } else {
                    vec![Mat4::IDENTITY; joints.len()]
                };
                ensure!(
                    !joints.is_empty()
                        && inverse.len() == joints.len()
                        && inverse.iter().all(|matrix| matrix.is_finite()),
                    "Skin không hợp lệ"
                );
                Ok(Some(Skin { joints, inverse }))
            })
            .collect::<Result<_>>()?;
        let bone_edges = skeleton_edges(&skins, &parents);
        let mut warnings = Vec::new();
        let primitives = read_meshes(doc, &visible, &skins, data, &mut warnings)?;
        let mut used_nodes = vec![false; count];
        for primitive in &primitives {
            let inputs = primitive
                .skin
                .and_then(|index| skins[index].as_ref())
                .map_or_else(
                    || std::slice::from_ref(&primitive.node),
                    |skin| skin.joints.as_slice(),
                );
            for &input in inputs {
                let mut current = Some(input);
                while let Some(index) = current {
                    if std::mem::replace(&mut used_nodes[index], true) {
                        break;
                    }
                    current = parents[index];
                }
            }
        }
        let mut sprite_anchors: Vec<_> = nodes
            .iter()
            .filter(|node| used_nodes[node.index()])
            .map(|node| SpriteAnchorNode {
                index: node.index(),
                name: node.name().unwrap_or_default().to_owned(),
            })
            .collect();
        sprite_anchors.sort_unstable_by_key(|node| (depth[node.index], node.index));
        let morph_defaults = morph::default_weights(&nodes, &primitives)?;
        let clips = read_clips(doc, &locals, &morph_defaults, data, &mut warnings);
        let mut scene = Self {
            locals,
            parents,
            order,
            skins,
            primitives,
            morph_defaults,
            bone_edges,
            clips,
            sprite_anchors,
            center: Vec3::ZERO,
            extent: 1.0,
            warnings,
        };
        let bind = scene.pose(None, 0.0, false, false);
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = Vec3::splat(f32::NEG_INFINITY);
        for point in bind.lines.iter().flatten() {
            let point = Vec3::from_array(*point);
            low = low.min(point);
            high = high.max(point);
        }
        if low.is_finite() && high.is_finite() {
            scene.center = low * 0.5 + high * 0.5;
            scene.extent = (high - low).max_element().clamp(1.0e-9, f32::MAX);
        }
        Ok(scene)
    }

    pub(super) fn material_indices(&self) -> HashSet<usize> {
        self.primitives
            .iter()
            .filter_map(|primitive| primitive.material)
            .collect()
    }

    pub(super) fn add_warnings(&mut self, warnings: Vec<String>) {
        self.warnings.extend(warnings);
    }

    pub(super) fn notice(&self) -> Option<String> {
        (!self.warnings.is_empty()).then(|| self.warnings.join("\n"))
    }

    pub(super) fn has_skeleton(&self) -> bool {
        !self.bone_edges.is_empty()
    }

    pub(super) fn pose(
        &self,
        clip: Option<usize>,
        time: f32,
        show_bones: bool,
        solid: bool,
    ) -> Pose {
        let world = self.world_matrices(clip, time);
        let weights = self.morph_weights(clip, time);
        self.pose_from_world(&world, &weights, show_bones, solid, Vec3::ZERO)
    }

    pub(super) fn sprite_anchor(&self, index: usize) -> Result<Vec3> {
        ensure!(
            self.sprite_anchors.iter().any(|node| node.index == index),
            "Node gốc không thuộc hình học của mô hình"
        );
        let position = self.world_matrices(None, 0.0)[index].w_axis.truncate();
        ensure!(position.is_finite(), "Vị trí node gốc không hợp lệ");
        Ok(position)
    }

    pub(super) fn sprite_pose(
        &self,
        clip: Option<usize>,
        time: f32,
        anchor: Option<(usize, Vec3)>,
    ) -> Result<(Pose, Option<[f32; 2]>)> {
        let world = self.world_matrices(clip, time);
        let mut offset = Vec3::ZERO;
        let root_motion = if let Some((index, origin)) = anchor {
            let point = world[index].w_axis;
            offset = Vec3::new(point.x - origin.x, 0.0, point.z - origin.z);
            ensure!(offset.is_finite(), "Độ dời của node gốc không hợp lệ");
            Some([offset.x, offset.z])
        } else {
            None
        };
        Ok((
            self.pose_from_world(&world, &self.morph_weights(clip, time), false, true, offset),
            root_motion,
        ))
    }

    fn world_matrices(&self, clip: Option<usize>, time: f32) -> Vec<Mat4> {
        let mut local = self.locals.clone();
        if let Some(clip) = clip.and_then(|index| self.clips.get(index)) {
            let time = clip.time(time);
            for track in &clip.tracks {
                let value = track.sample(time);
                if value.is_finite()
                    && (!matches!(track.property, Property::Rotation)
                        || value.length_squared() > 1.0e-12)
                {
                    local[track.node].apply(track.property, value);
                }
            }
        }
        let mut world = vec![Mat4::IDENTITY; local.len()];
        for &index in &self.order {
            let matrix = local[index].matrix();
            world[index] = self.parents[index].map_or(matrix, |parent| world[parent] * matrix);
        }
        world
    }

    fn morph_weights(&self, clip: Option<usize>, time: f32) -> HashMap<usize, Vec<f32>> {
        clip.and_then(|index| self.clips.get(index))
            .map(|clip| {
                let time = clip.time(time);
                clip.morph_tracks
                    .iter()
                    .filter_map(|track| track.sample(time).map(|weights| (track.node, weights)))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn pose_from_world(
        &self,
        world: &[Mat4],
        weights: &HashMap<usize, Vec<f32>>,
        show_bones: bool,
        solid: bool,
        offset: Vec3,
    ) -> Pose {
        let palettes: Vec<_> = self
            .skins
            .iter()
            .map(|skin| {
                skin.as_ref().map(|skin| {
                    skin.joints
                        .iter()
                        .zip(&skin.inverse)
                        .map(|(&joint, &inverse)| world[joint] * inverse)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let normalize = |point: Vec3| ((point - offset - self.center) / self.extent).to_array();
        let mut result = Pose::default();
        for primitive in &self.primitives {
            let palette = primitive.skin.and_then(|skin| palettes[skin].as_deref());
            let weights = weights
                .get(&primitive.node)
                .or_else(|| self.morph_defaults.get(&primitive.node));
            let active_targets: Vec<_> = weights
                .into_iter()
                .flatten()
                .zip(&primitive.morph_positions)
                .filter_map(|(&weight, target)| {
                    target
                        .as_deref()
                        .filter(|_| weight != 0.0)
                        .map(|deltas| (weight, deltas))
                })
                .collect();
            let points: Vec<_> = primitive
                .vertices
                .iter()
                .enumerate()
                .map(|(index, vertex)| {
                    let position = active_targets
                        .iter()
                        .fold(vertex.point, |point, (weight, deltas)| {
                            point + deltas[index] * *weight
                        });
                    let point = if let Some(palette) = palette {
                        // The joint palette is in world space, so applying the mesh node again would double-transform it.
                        vertex
                            .weights
                            .iter()
                            .map(|&(joint, weight)| {
                                palette[joint].transform_point3(position) * weight
                            })
                            .sum()
                    } else {
                        world[primitive.node].transform_point3(position)
                    };
                    normalize(point)
                })
                .collect();
            let mut surface = Surface {
                material: primitive.material,
                textured: primitive.textured,
                vertices: Vec::new(),
            };
            for &triangle in &primitive.triangles {
                let [a, b, c] = triangle.map(|index| points[index]);
                if !a.into_iter().chain(b).chain(c).all(f32::is_finite) {
                    continue;
                }
                if solid {
                    surface.vertices.extend(triangle.map(|index| SurfaceVertex {
                        position: points[index],
                        uv: primitive.vertices[index].uv,
                        color: primitive.vertices[index].color,
                    }));
                } else {
                    result.lines.extend([[a, b], [b, c], [c, a]]);
                }
            }
            if !surface.vertices.is_empty() {
                result.surfaces.push(surface);
            }
        }
        if show_bones {
            result.bones = self
                .bone_edges
                .iter()
                .filter_map(|edge| {
                    let edge = edge.map(|node| normalize(world[node].w_axis.truncate()));
                    edge.iter().flatten().all(|v| v.is_finite()).then_some(edge)
                })
                .collect();
        }
        result
    }
}

fn hierarchy(doc: &gltf::Document, roots: impl Iterator<Item = usize>) -> Vec<usize> {
    let nodes: Vec<_> = doc.nodes().collect();
    let mut stack: Vec<_> = roots.collect();
    let mut order = Vec::new();
    let mut visited = vec![false; nodes.len()];
    while let Some(index) = stack.pop() {
        if !std::mem::replace(&mut visited[index], true) {
            order.push(index);
            stack.extend(nodes[index].children().map(|child| child.index()));
        }
    }
    order
}

fn skeleton_edges(skins: &[Option<Skin>], parents: &[Option<usize>]) -> Vec<[usize; 2]> {
    let mut edges = HashSet::new();
    for skin in skins.iter().flatten() {
        let joints: HashSet<_> = skin.joints.iter().copied().collect();
        let mut connected = HashSet::new();
        for &joint in &skin.joints {
            let mut ancestor = parents[joint];
            while let Some(index) = ancestor {
                if joints.contains(&index) {
                    edges.insert([index, joint]);
                    connected.extend([index, joint]);
                    break;
                }
                ancestor = parents[index];
            }
        }
        edges.extend(
            skin.joints
                .iter()
                .filter(|joint| !connected.contains(joint))
                .map(|&joint| [joint; 2]),
        );
    }
    let mut edges: Vec<_> = edges.into_iter().collect();
    edges.sort_unstable();
    edges
}

fn read_meshes<'a>(
    doc: &gltf::Document,
    visible: &[usize],
    skins: &[Option<Skin>],
    data: impl Fn(gltf::Buffer<'_>) -> Option<&'a [u8]> + Copy,
    warnings: &mut Vec<String>,
) -> Result<Vec<Primitive>> {
    let nodes: Vec<_> = doc.nodes().collect();
    let mut result = Vec::new();
    let mut remaining = MAX_TRIANGLES;
    let mut attributes = 0_usize;
    for &node in visible {
        let Some(mesh) = nodes[node].mesh() else {
            continue;
        };
        let skin = nodes[node].skin().map(|skin| skin.index());
        for primitive in mesh.primitives() {
            if primitive.mode() != Mode::Triangles {
                continue;
            }
            if remaining == 0 {
                warnings.push(format!("Xem trước tối đa {MAX_TRIANGLES} tam giác"));
                return Ok(result);
            }
            let Some(accessor) = primitive.get(&Semantic::Positions) else {
                continue;
            };
            attributes = attributes.saturating_add(accessor.count());
            ensure!(
                attributes <= MAX_ATTRIBUTES,
                "Mô hình vượt giới hạn đỉnh xem trước"
            );
            let reader = primitive.reader(data);
            let positions: Vec<_> = reader
                .read_positions()
                .ok_or_else(|| anyhow!("Thiếu dữ liệu đỉnh"))?
                .collect();
            let count = positions.len();
            let material = primitive.material();
            let base_texture = material.pbr_metallic_roughness().base_color_texture();
            let transform = base_texture
                .as_ref()
                .and_then(|info| info.texture_transform());
            let uv_set = transform
                .as_ref()
                .and_then(|t| t.tex_coord())
                .or_else(|| base_texture.as_ref().map(|info| info.tex_coord()));
            let uvs = uv_set
                .and_then(|set| {
                    if primitive.get(&Semantic::TexCoords(set))?.count() != count {
                        return None;
                    }
                    Some(reader.read_tex_coords(set)?.into_f32().collect::<Vec<_>>())
                })
                .filter(|points| points.len() == count);
            if uv_set.is_some() && uvs.is_none() && warnings.len() < 16 {
                warnings.push(format!(
                    "Thiếu TEXCOORD cho vật liệu #{}",
                    material.index().map_or(0, |id| id + 1)
                ));
            }
            let colors = primitive
                .get(&Semantic::Colors(0))
                .filter(|accessor| accessor.count() == count)
                .and_then(|_| reader.read_colors(0))
                .map(|values| values.into_rgba_f32().collect::<Vec<_>>());
            let mut influences = Vec::new();
            if let Some(skin) = skin {
                let joints = &skins[skin]
                    .as_ref()
                    .ok_or_else(|| anyhow!("Thiếu skin"))?
                    .joints;
                let sets: Vec<_> = primitive
                    .attributes()
                    .filter_map(|(semantic, _)| {
                        if let Semantic::Joints(set) = semantic {
                            Some(set)
                        } else {
                            None
                        }
                    })
                    .collect();
                ensure!(
                    !sets.is_empty() && sets.len() <= 4,
                    "Skin cần từ 1 đến 4 bộ JOINTS/WEIGHTS"
                );
                attributes = attributes.saturating_add(count.saturating_mul(sets.len() * 2));
                ensure!(
                    attributes <= MAX_ATTRIBUTES,
                    "Skin vượt giới hạn dữ liệu xem trước"
                );
                for set in sets {
                    ensure!(
                        primitive
                            .get(&Semantic::Joints(set))
                            .is_some_and(|v| v.count() == count)
                            && primitive
                                .get(&Semantic::Weights(set))
                                .is_some_and(|v| v.count() == count),
                        "Số trọng số khác số đỉnh"
                    );
                    let indices: Vec<_> = reader
                        .read_joints(set)
                        .ok_or_else(|| anyhow!("Thiếu JOINTS"))?
                        .into_u16()
                        .collect();
                    let weights: Vec<_> = reader
                        .read_weights(set)
                        .ok_or_else(|| anyhow!("Thiếu WEIGHTS"))?
                        .into_f32()
                        .collect();
                    ensure!(
                        indices.len() == count && weights.len() == count,
                        "Thiếu dữ liệu trọng số"
                    );
                    influences.push((indices, weights));
                }
                ensure!(
                    influences.iter().all(|(indices, weights)| {
                        indices
                            .iter()
                            .flatten()
                            .all(|&index| usize::from(index) < joints.len())
                            && weights
                                .iter()
                                .flatten()
                                .all(|value| value.is_finite() && *value >= 0.0)
                    }),
                    "Chỉ số hoặc trọng số xương không hợp lệ"
                );
            }
            let mut indices: Box<dyn Iterator<Item = u32>> = match reader.read_indices() {
                Some(indices) => Box::new(indices.into_u32()),
                None => Box::new(0..count as u32),
            };
            let mut vertices = Vec::new();
            let mut remap = HashMap::new();
            let mut triangles = Vec::new();
            for _ in 0..remaining {
                let (Some(a), Some(b), Some(c)) = (indices.next(), indices.next(), indices.next())
                else {
                    break;
                };
                let mut triangle = [0; 3];
                for (slot, source) in triangle.iter_mut().zip([a, b, c]) {
                    let source = source as usize;
                    let point = *positions
                        .get(source)
                        .ok_or_else(|| anyhow!("Chỉ số đỉnh vượt phạm vi"))?;
                    *slot = *remap.entry(source).or_insert_with(|| {
                        let mut weights: Vec<_> = influences
                            .iter()
                            .flat_map(|(indices, weights)| {
                                indices[source]
                                    .into_iter()
                                    .map(usize::from)
                                    .zip(weights[source])
                                    .filter(|&(_, weight)| weight > 0.0)
                            })
                            .collect();
                        let total: f32 = weights.iter().map(|&(_, weight)| weight).sum();
                        if total.is_finite() && total > 0.0 {
                            for (_, weight) in &mut weights {
                                *weight /= total;
                            }
                        } else if !influences.is_empty() {
                            weights = vec![(0, 1.0)];
                        }
                        vertices.push(Vertex {
                            point: Vec3::from_array(point),
                            uv: preview_uv(uvs.as_ref().map(|uv| uv[source]), transform.as_ref()),
                            color: colors
                                .as_ref()
                                .and_then(|colors| colors.get(source))
                                .copied()
                                .filter(|color| color.iter().all(|component| component.is_finite()))
                                .unwrap_or([1.0; 4]),
                            weights,
                        });
                        vertices.len() - 1
                    });
                }
                triangles.push(triangle);
            }
            remaining -= triangles.len();
            let morph_positions =
                morph::positions(&primitive, data, count, &remap, &mut attributes)?;
            result.push(Primitive {
                node,
                skin,
                material: material.index(),
                textured: uvs.is_some(),
                vertices,
                triangles,
                morph_positions,
            });
            if remaining == 0 && indices.next().is_some() {
                warnings.push(format!("Xem trước tối đa {MAX_TRIANGLES} tam giác"));
                return Ok(result);
            }
        }
    }
    Ok(result)
}

fn preview_uv(
    uv: Option<[f32; 2]>,
    transform: Option<&gltf::texture::TextureTransform<'_>>,
) -> [f32; 2] {
    let uv = uv.unwrap_or_default();
    let result = if let Some(t) = transform {
        let [x, y] = std::array::from_fn(|i| uv[i] * t.scale()[i]);
        let [offset_x, offset_y] = t.offset();
        let (sin, cos) = t.rotation().sin_cos();
        [offset_x + x * cos - y * sin, offset_y + x * sin + y * cos]
    } else {
        uv
    };
    if result.iter().all(|component| component.is_finite()) {
        result
    } else {
        [0.0; 2]
    }
}

fn read_clips<'a>(
    doc: &gltf::Document,
    locals: &[Local],
    morph_defaults: &HashMap<usize, Vec<f32>>,
    data: impl Fn(gltf::Buffer<'_>) -> Option<&'a [u8]> + Copy,
    warnings: &mut Vec<String>,
) -> Vec<Clip> {
    let mut budget = MAX_KEYFRAMES;
    let mut invalid = 0;
    let clips = doc
        .animations()
        .map(|animation| {
            let name = animation
                .name()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Clip {}", animation.index() + 1));
            let mut clip = Clip {
                name,
                duration: 0.0,
                playable: false,
                has_morph: false,
                tracks: Vec::new(),
                morph_tracks: Vec::new(),
            };
            for channel in animation.channels() {
                use gltf::animation::Property as Target;
                let property = match channel.target().property() {
                    Target::Translation => Property::Translation,
                    Target::Rotation => Property::Rotation,
                    Target::Scale => Property::Scale,
                    Target::MorphTargetWeights => {
                        clip.has_morph = true;
                        let node = channel.target().node().index();
                        match morph_defaults.get(&node).and_then(|defaults| {
                            MorphTrack::read(channel, data, defaults.len(), &mut budget)
                        }) {
                            Some(track) => {
                                clip.duration = clip.duration.max(track.duration());
                                clip.morph_tracks.push(track);
                            }
                            None => invalid += 1,
                        }
                        continue;
                    }
                };
                let node = channel.target().node().index();
                let sampler = channel.sampler();
                let count = sampler.input().count();
                let interpolation = sampler.interpolation();
                let output = count.saturating_mul(if interpolation == Interpolation::CubicSpline {
                    3
                } else {
                    1
                });
                if count == 0
                    || sampler.output().count() != output
                    || count.saturating_add(output) > budget
                    || matches!(locals[node], Local::Matrix(_))
                {
                    invalid += 1;
                    continue;
                }
                budget -= count + output;
                let reader = channel.reader(data);
                let (Some(times), Some(values)) = (reader.read_inputs(), reader.read_outputs())
                else {
                    invalid += 1;
                    continue;
                };
                let times: Vec<_> = times.collect();
                let values: Vec<_> = match values {
                    ReadOutputs::Translations(values) | ReadOutputs::Scales(values) => values
                        .map(|value| Vec3::from_array(value).extend(0.0))
                        .collect(),
                    ReadOutputs::Rotations(values) => {
                        values.into_f32().map(Vec4::from_array).collect()
                    }
                    ReadOutputs::MorphTargetWeights(_) => {
                        unreachable!("Morph channel skipped above")
                    }
                };
                if times.len() != count
                    || values.len() != output
                    || times.iter().any(|value| !value.is_finite() || *value < 0.0)
                    || times.windows(2).any(|pair| pair[0] >= pair[1])
                    || values.iter().any(|value| !value.is_finite())
                    || (matches!(property, Property::Rotation)
                        && values
                            .iter()
                            .skip(usize::from(interpolation == Interpolation::CubicSpline))
                            .step_by(output / count)
                            .any(|value| {
                                !value.length_squared().is_finite()
                                    || value.length_squared() < 1.0e-12
                            }))
                {
                    invalid += 1;
                    continue;
                }
                clip.duration = clip.duration.max(times[count - 1]);
                clip.tracks.push(Track {
                    node,
                    times,
                    values,
                    property,
                    interpolation,
                });
            }
            clip.playable = !clip.tracks.is_empty() || !clip.morph_tracks.is_empty();
            clip
        })
        .collect();
    if invalid > 0 {
        warnings.push(format!(
            "Bỏ qua {invalid} kênh chuyển động lỗi hoặc vượt giới hạn"
        ));
    }
    clips
}
