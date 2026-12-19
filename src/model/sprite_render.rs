use super::{AlphaMode, Appearance, Model, Pose, SurfaceVertex, Texture, WrappingMode};
use crate::media::{check_size, Grid, NamedSpriteClip, SpriteClip, SpriteSetup};
use anyhow::{ensure, Context, Result};
use glam::{Vec2, Vec3, Vec4};
use image::{imageops, Rgba, RgbaImage};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeSet;

pub const SPRITE_DIRECTION_COUNTS: [u32; 4] = [4, 8, 16, 32];

// Quarter-degree units represent all four heading intervals exactly.
const YAW_UNITS_PER_TURN: u32 = 360 * 4;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SpriteRenderClip {
    pub index: usize,
    pub looped: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SpriteRenderOptions {
    pub directions: u32,
    pub size: u32,
    pub fps: u32,
    pub pitch_degrees: u32,
    pub clip: Option<usize>,
    pub looped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_node: Option<usize>,
}

impl Default for SpriteRenderOptions {
    fn default() -> Self {
        Self {
            directions: 4,
            size: 128,
            fps: 10,
            pitch_degrees: 20,
            clip: None,
            looped: true,
            anchor_node: None,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Direction {
    name: String,
    #[serde(rename = "yaw_degrees", serialize_with = "serialize_yaw")]
    yaw_units: u32,
    first_frame: u32,
    last_frame: u32,
}

fn serialize_yaw<S: Serializer>(units: &u32, serializer: S) -> Result<S::Ok, S::Error> {
    if units.is_multiple_of(4) {
        serializer.serialize_u32(units / 4)
    } else {
        serializer.serialize_f32(*units as f32 / 4.0)
    }
}

fn yaw_units(index: u32, directions: u32) -> u32 {
    YAW_UNITS_PER_TURN * index / directions
}

pub(crate) struct Rendered {
    pub image: RgbaImage,
    pub setup: SpriteSetup,
    pub clips: Vec<RenderedClip>,
}

#[derive(Serialize)]
pub(crate) struct RenderedClip {
    pub source_index: Option<usize>,
    pub name: Option<String>,
    #[serde(rename = "loop")]
    pub looped: bool,
    pub directions: Vec<Direction>,
    pub sample_seconds: Vec<f32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub root_motion_xz: Vec<[f32; 2]>,
}

fn sample_count(duration: f32, fps: u32, looped: bool) -> u32 {
    ((duration * fps as f32).ceil() as u32)
        .saturating_add(u32::from(!looped))
        .max(1)
}

fn plan_clips(
    model: &Model,
    settings: SpriteRenderOptions,
    selected: &[SpriteRenderClip],
) -> Result<(Vec<RenderedClip>, u32)> {
    let mut clips = Vec::new();
    let mut total = 0u32;
    let mut indices = BTreeSet::new();
    let mut names = BTreeSet::new();
    let batch = !selected.is_empty();
    ensure!(
        selected.len() <= (512 / settings.directions) as usize,
        "Số clip đã vượt giới hạn 512 khung"
    );
    let choices = if batch {
        selected
            .iter()
            .map(|clip| (Some(clip.index), clip.looped))
            .collect()
    } else {
        vec![(settings.clip, settings.looped)]
    };
    for (source_index, looped) in choices {
        ensure!(indices.insert(source_index), "Clip 3D đã được chọn hai lần");
        let source = source_index
            .map(|index| {
                let clip = model
                    .clips()
                    .get(index)
                    .context("Không tìm thấy chuyển động 3D")?;
                ensure!(
                    clip.playable && clip.duration.is_finite() && clip.duration >= 0.0,
                    "Chuyển động {} chưa thể dựng thành sprite",
                    clip.name
                );
                Ok::<_, anyhow::Error>(clip)
            })
            .transpose()?;
        let duration = source.map_or(0.0, |clip| clip.duration);
        let count = sample_count(duration, settings.fps, looped);
        let end = total.saturating_add(count.saturating_mul(settings.directions));
        ensure!(
            end <= 512,
            "Tối đa 512 khung. Hãy giảm số clip, FPS hoặc số hướng"
        );
        let name = source.map(|clip| clip.name.clone());
        let prefix = if batch {
            let raw: String = name
                .as_deref()
                .unwrap_or_default()
                .chars()
                .filter(|ch| !ch.is_control())
                .take(120)
                .collect();
            let base = if raw.trim().is_empty() {
                "clip"
            } else {
                raw.trim()
            };
            let mut unique = base.to_owned();
            let mut suffix = 2;
            while !names.insert(unique.clone()) {
                unique = format!("{base}_{suffix}");
                suffix += 1;
            }
            format!("{unique}_")
        } else {
            String::new()
        };
        let directions = (0..settings.directions)
            .map(|i| {
                let yaw = yaw_units(i, settings.directions);
                let degrees = yaw / 4;
                let fraction = ["", "_25", "_5", "_75"][(yaw % 4) as usize];
                Direction {
                    name: format!("{prefix}huong_{degrees:03}{fraction}"),
                    yaw_units: yaw,
                    first_frame: total + i * count + 1,
                    last_frame: total + (i + 1) * count,
                }
            })
            .collect();
        let sample_seconds = (0..count)
            .map(|i| (i as f32 / settings.fps as f32).min(duration))
            .collect();
        clips.push(RenderedClip {
            source_index,
            name,
            looped,
            directions,
            sample_seconds,
            root_motion_xz: Vec::new(),
        });
        total = end;
    }
    Ok((clips, total))
}

pub(crate) fn render_sprites(
    model: &Model,
    settings: SpriteRenderOptions,
    selected: &[SpriteRenderClip],
    check: impl Fn() -> Result<()>,
    mut update: impl FnMut(u32, u32, &str),
) -> Result<Rendered> {
    let SpriteRenderOptions {
        directions,
        size,
        fps,
        pitch_degrees,
        ..
    } = settings;
    ensure!(
        SPRITE_DIRECTION_COUNTS.contains(&directions)
            && [64, 128, 256].contains(&size)
            && (1..=30).contains(&fps)
            && pitch_degrees <= 60,
        "Cấu hình dựng sprite 3D không hợp lệ"
    );
    let (mut clips, total) = plan_clips(model, settings, selected)?;
    let scene = model
        .scene
        .as_ref()
        .context("Mô hình không có bề mặt dựng được")?;
    let anchor = settings
        .anchor_node
        .map(|index| scene.sprite_anchor(index).map(|origin| (index, origin)))
        .transpose()?;
    let preferred = clips
        .iter()
        .map(|clip| clip.sample_seconds.len() as u32)
        .max()
        .unwrap_or(1)
        .min(8192 / size);
    let columns = (1..=total.min(8192 / size))
        .filter(|&columns| check_size(columns * size, total.div_ceil(columns) * size).is_ok())
        .min_by_key(|&columns| {
            (
                columns.abs_diff(preferred),
                columns * total.div_ceil(columns),
            )
        })
        .context("Sheet quá lớn. Hãy giảm kích thước, FPS hoặc số hướng")?;
    let rows = total.div_ceil(columns);
    let mut minimum = Vec3::splat(f32::INFINITY);
    let mut maximum = Vec3::splat(f32::NEG_INFINITY);
    update(0, total, "Tính khung chung cho chuyển động");
    for clip in &mut clips {
        for &seconds in &clip.sample_seconds {
            check()?;
            let (pose, root_motion) = scene.sprite_pose(clip.source_index, seconds, anchor)?;
            clip.root_motion_xz.extend(root_motion);
            for vertex in pose.surfaces.iter().flat_map(|s| &s.vertices) {
                let point = Vec3::from_array(vertex.position);
                if point.is_finite() {
                    minimum = minimum.min(point);
                    maximum = maximum.max(point);
                }
            }
        }
    }
    let center = minimum * 0.5 + maximum * 0.5;
    let half = maximum * 0.5 - minimum * 0.5;
    let radius = half.x.hypot(half.z);
    let (sin_pitch, cos_pitch) = (pitch_degrees as f32).to_radians().sin_cos();
    let extent = radius.max(half.y * cos_pitch + radius * sin_pitch);
    ensure!(
        center.is_finite() && extent.is_finite() && extent > 0.0,
        "Mô hình không có bề mặt dựng được"
    );
    let scale = (size as f32 * 0.45) / extent;
    ensure!(scale.is_finite(), "Kích thước mô hình không hợp lệ");
    let cameras: Vec<_> = (0..directions)
        .map(|i| {
            let yaw_degrees = yaw_units(i, directions) as f32 / 4.0;
            let (sin_yaw, cos_yaw) = yaw_degrees.to_radians().sin_cos();
            Camera {
                center,
                scale,
                midpoint: size as f32 * 0.5,
                sin_yaw,
                cos_yaw,
                sin_pitch,
                cos_pitch,
            }
        })
        .collect();
    let mut sheet = RgbaImage::new(columns * size, rows * size);
    let mut raster = Raster::new(size);
    let mut rendered = 0;
    for clip in &clips {
        for (frame, &seconds) in clip.sample_seconds.iter().enumerate() {
            check()?;
            let (pose, _) = scene.sprite_pose(clip.source_index, seconds, anchor)?;
            for (direction, camera) in clip.directions.iter().zip(&cameras) {
                check()?;
                let image = raster.draw(&pose, &model.appearance, camera, &check)?;
                let index = direction.first_frame - 1 + frame as u32;
                imageops::replace(
                    &mut sheet,
                    &image,
                    i64::from(index % columns * size),
                    i64::from(index / columns * size),
                );
                rendered += 1;
                update(rendered, total, &direction.name);
            }
        }
    }
    ensure!(
        sheet.pixels().any(|pixel| pixel.0[3] != 0),
        "Mô hình không có pixel nhìn thấy từ các hướng đã chọn"
    );
    let animations: Vec<_> = clips
        .iter()
        .flat_map(|clip| {
            clip.directions
                .iter()
                .map(move |direction| (clip.looped, direction))
        })
        .map(|(looped, direction)| NamedSpriteClip {
            clip: SpriteClip {
                name: direction.name.clone(),
                frames: Some([direction.first_frame, direction.last_frame]),
                play_once: !looped,
                godot: true,
                ..Default::default()
            },
            fps,
        })
        .collect();
    let setup = SpriteSetup {
        grid: Grid { columns, rows, fps },
        clip: animations[0].clip.clone(),
        animations,
        ..Default::default()
    };
    Ok(Rendered {
        image: sheet,
        setup,
        clips,
    })
}

struct Camera {
    center: Vec3,
    scale: f32,
    midpoint: f32,
    sin_yaw: f32,
    cos_yaw: f32,
    sin_pitch: f32,
    cos_pitch: f32,
}

impl Camera {
    fn view(&self, point: [f32; 3]) -> Vec3 {
        let Vec3 { x, y, z } = Vec3::from_array(point) - self.center;
        let forward = z * self.cos_yaw - x * self.sin_yaw;
        Vec3::new(
            x * self.cos_yaw + z * self.sin_yaw,
            y * self.cos_pitch - forward * self.sin_pitch,
            y * self.sin_pitch + forward * self.cos_pitch,
        )
    }

    fn pixel(&self, view: Vec3) -> Vec2 {
        Vec2::new(
            self.midpoint + view.x * self.scale,
            self.midpoint - view.y * self.scale,
        )
    }
}

struct Triangle {
    vertices: [SurfaceVertex; 3],
    view: [Vec3; 3],
    material: Option<usize>,
    textured: bool,
}

impl Triangle {
    fn depth(&self) -> f32 {
        self.view.iter().map(|p| p.z / 3.0).sum()
    }
}

struct Raster {
    size: u32,
    depth: Vec<f32>,
    color: Vec<Vec4>,
    budget: u64,
    linear: [f32; 256],
}

impl Raster {
    fn new(size: u32) -> Self {
        let count = (size * size) as usize;
        Self {
            size,
            depth: vec![f32::NEG_INFINITY; count],
            color: vec![Vec4::ZERO; count],
            budget: 200_000_000,
            linear: std::array::from_fn(|i| to_linear(i as f32 / 255.0)),
        }
    }

    fn draw(
        &mut self,
        pose: &Pose,
        appearance: &Appearance,
        camera: &Camera,
        check: &impl Fn() -> Result<()>,
    ) -> Result<RgbaImage> {
        self.depth.fill(f32::NEG_INFINITY);
        self.color.fill(Vec4::ZERO);
        let mut transparent = Vec::new();
        for surface in &pose.surfaces {
            let blend = appearance.material(surface.material).alpha_mode == AlphaMode::Blend;
            for (index, &vertices) in surface.vertices.as_chunks::<3>().0.iter().enumerate() {
                if index % 64 == 0 {
                    check()?;
                }
                let view = vertices.map(|v| camera.view(v.position));
                if !view.iter().all(|p| p.is_finite()) {
                    continue;
                }
                let triangle = Triangle {
                    vertices,
                    view,
                    material: surface.material,
                    textured: surface.textured,
                };
                if blend {
                    transparent.push(triangle);
                } else {
                    self.paint(&triangle, appearance, camera)?;
                }
            }
        }
        transparent.sort_by(|a, b| a.depth().total_cmp(&b.depth()));
        for (index, triangle) in transparent.iter().enumerate() {
            if index % 64 == 0 {
                check()?;
            }
            self.paint(triangle, appearance, camera)?;
        }
        Ok(RgbaImage::from_fn(self.size, self.size, |x, y| {
            let color = self.color[(y * self.size + x) as usize];
            let alpha = color.w;
            if alpha <= 0.0 {
                return Rgba([0; 4]);
            }
            let rgb = (color.truncate() / alpha)
                .to_array()
                .map(|c| byte(to_srgb(c.clamp(0.0, 1.0))));
            Rgba([rgb[0], rgb[1], rgb[2], byte(alpha)])
        }))
    }

    fn paint(
        &mut self,
        triangle: &Triangle,
        appearance: &Appearance,
        camera: &Camera,
    ) -> Result<()> {
        let material = appearance.material(triangle.material);
        let [a, b, c] = triangle.view.map(|p| camera.pixel(p));
        let area = (b - a).perp_dot(c - a);
        if !area.is_finite() || area.abs() < 0.00001 || (area > 0.0 && !material.double_sided) {
            return Ok(());
        }
        let min = a.min(b).min(c).floor().max(Vec2::ZERO);
        let max = a.max(b).max(c).ceil().min(Vec2::splat(self.size as f32));
        let width = (max.x as u32).saturating_sub(min.x as u32);
        let height = (max.y as u32).saturating_sub(min.y as u32);
        self.budget = self.budget.checked_sub(u64::from(width) * u64::from(height))
            .context("Mô hình quá phức tạp để dựng sprite ở cấu hình này. Hãy giảm kích thước, FPS hoặc số hướng")?;
        let edges = [(b, c), (c, a), (a, b)].map(|(start, end)| {
            if area > 0.0 {
                (start, end)
            } else {
                (end, start)
            }
        });
        let inverse = area.abs().recip();
        let normal = (triangle.view[1] - triangle.view[0])
            .cross(triangle.view[2] - triangle.view[0])
            .normalize_or_zero();
        let facing = if area < 0.0 { normal } else { -normal };
        let intensity = if material.unlit {
            1.0
        } else {
            0.44 + 0.56 * facing.dot(Vec3::new(-0.3, 0.65, 1.0).normalize()).max(0.0)
        };
        let texture = material
            .texture
            .filter(|_| triangle.textured)
            .and_then(|index| appearance.textures.get(&index));
        let tint = Vec4::from_array(material.base_color);
        let emissive = if material.unlit {
            Vec3::ZERO
        } else {
            Vec3::from_array(material.emissive)
        };
        for y in min.y as u32..max.y as u32 {
            for x in min.x as u32..max.x as u32 {
                let point = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let weights = edges.map(|(start, end)| edge(start, end, point));
                if weights.iter().any(|&w| w < 0.0) {
                    continue;
                }
                let weights = weights.map(|weight| weight * inverse);
                let z: f32 = triangle
                    .view
                    .iter()
                    .zip(weights)
                    .map(|(p, w)| p.z * w)
                    .sum();
                let index = (y * self.size + x) as usize;
                if z < self.depth[index] {
                    continue;
                }
                let mut uv = Vec2::ZERO;
                let mut vertex_color = Vec4::ZERO;
                for (v, w) in triangle.vertices.into_iter().zip(weights) {
                    uv += Vec2::from_array(v.uv) * w;
                    vertex_color += Vec4::from_array(v.color) * w;
                }
                let color = tint
                    * vertex_color
                    * texture
                        .filter(|_| uv.is_finite())
                        .map_or(Vec4::ONE, |texture| sample(texture, uv, &self.linear));
                if !color.is_finite()
                    || (material.alpha_mode == AlphaMode::Mask && color.w < material.alpha_cutoff)
                {
                    continue;
                }
                let rgb = (color.truncate() * intensity + emissive).clamp(Vec3::ZERO, Vec3::ONE);
                if material.alpha_mode == AlphaMode::Blend {
                    let alpha = color.w.clamp(0.0, 1.0);
                    self.color[index] =
                        (rgb * alpha).extend(alpha) + self.color[index] * (1.0 - alpha);
                } else {
                    self.color[index] = rgb.extend(1.0);
                    self.depth[index] = z;
                }
            }
        }
        Ok(())
    }
}

fn edge(start: Vec2, end: Vec2, point: Vec2) -> f32 {
    let direction = end - start;
    let value = direction.perp_dot(point - start);
    // A sample on a shared edge belongs to only one of its triangles.
    if value == 0.0 && !(direction.y < 0.0 || direction.y == 0.0 && direction.x > 0.0) {
        -f32::MIN_POSITIVE
    } else {
        value
    }
}

fn sample(texture: &Texture, uv: Vec2, linear: &[f32; 256]) -> Vec4 {
    let axis = |position: f32, size: u32, wrap| {
        let position = match wrap {
            WrappingMode::ClampToEdge => position.clamp(0.0, 1.0),
            WrappingMode::Repeat => position.rem_euclid(1.0),
            WrappingMode::MirroredRepeat => 1.0 - (position.rem_euclid(2.0) - 1.0).abs(),
        };
        ((position * size as f32) as u32).min(size - 1)
    };
    let [r, g, b, a] = texture
        .pixels
        .get_pixel(
            axis(uv.x, texture.pixels.width(), texture.wrap_s),
            axis(uv.y, texture.pixels.height(), texture.wrap_t),
        )
        .0;
    Vec4::new(
        linear[r as usize],
        linear[g as usize],
        linear[b as usize],
        f32::from(a) / 255.0,
    )
}

fn to_linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(value: f32) -> f32 {
    if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

fn byte(value: f32) -> u8 {
    (value * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Surface;

    #[test]
    fn opaque_depth_is_independent_of_submission_order() -> Result<()> {
        let triangle = |z, color| Surface {
            material: None,
            textured: false,
            vertices: [[-1.0, -1.0, z], [1.0, -1.0, z], [0.0, 1.0, z]]
                .map(|position| SurfaceVertex {
                    position,
                    normal: [0.0, 0.0, 1.0],
                    tangent: [1.0, 0.0, 0.0, 1.0],
                    color,
                    uv: [0.0; 2],
                })
                .to_vec(),
        };
        let near = || triangle(1.0, [0.0, 1.0, 0.0, 1.0]);
        let far = || triangle(-1.0, [1.0, 0.0, 0.0, 1.0]);
        let camera = Camera {
            center: Vec3::ZERO,
            scale: 6.0,
            midpoint: 8.0,
            sin_yaw: 0.0,
            cos_yaw: 1.0,
            sin_pitch: 0.0,
            cos_pitch: 1.0,
        };
        let mut raster = Raster::new(16);
        let appearance = Appearance::default();
        let first = Pose {
            surfaces: vec![near(), far()],
            ..Default::default()
        };
        let second = Pose {
            surfaces: vec![far(), near()],
            ..Default::default()
        };
        let first = raster.draw(&first, &appearance, &camera, &|| Ok(()))?;
        let second = raster.draw(&second, &appearance, &camera, &|| Ok(()))?;
        assert_eq!(first, second);
        let [red, green, blue, alpha] = first.get_pixel(8, 8).0;
        assert_eq!([red, blue, alpha], [0, 0, 255]);
        assert!(green > 0);
        assert_eq!(first.get_pixel(0, 0).0, [0; 4]);
        Ok(())
    }
}
