use crate::{
    catalog::{Asset, Origin},
    source,
};
use anyhow::{anyhow, ensure, Context, Result};
use base64::Engine as _;
use gltf::buffer;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::{Component, Path};
use std::sync::Arc;
use zip::ZipArchive;

const ASSET_LIMIT: u64 = 128 * 1024 * 1024;
const BUFFER_LIMIT: u64 = 192 * 1024 * 1024;
mod appearance;
mod glb;
mod messiah_mesh;
mod motion;
mod sprite_render;
mod unity_mesh;
pub use appearance::{AlphaMode, Appearance, MagFilter, MinFilter, Texture, WrappingMode};
pub use motion::{Clip, Pose, SpriteAnchorNode, Surface, SurfaceVertex};
pub(crate) use sprite_render::render_sprites;
pub use sprite_render::{SpriteRenderClip, SpriteRenderOptions, SPRITE_DIRECTION_COUNTS};

fn half_to_f32(bits: u16) -> f32 {
    let value = u32::from(bits);
    let sign = (value & 0x8000) << 16;
    let fraction = value & 1023;
    let exponent = (value >> 10) & 31;
    match exponent {
        0 => f32::from_bits(sign | (fraction as f32 * 2.0_f32.powi(-24)).to_bits()),
        31 => f32::from_bits(sign | 0x7f80_0000 | (fraction << 13)),
        _ => f32::from_bits(sign | ((exponent + 112) << 23) | (fraction << 13)),
    }
}

pub struct Model {
    pub information: Value,
    pub lines: Vec<[[f32; 3]; 2]>,
    pub notice: Option<String>,
    pub appearance: Arc<Appearance>,
    scene: Option<Box<motion::Scene>>,
}

/// Key under `asset.extras` of a converted Unity Mesh GLB that lists what was left out.
pub(crate) const UNITY_NOTES: &str = "gameAssetStudioNotes";

/// Reasons recorded while converting a Unity Mesh, such as skipped clips or tracks.
pub fn unity_notes(glb: &[u8]) -> Vec<String> {
    gltf::binary::Glb::from_slice(glb)
        .ok()
        .and_then(|glb| serde_json::from_slice::<Value>(&glb.json).ok())
        .and_then(|json| {
            json["asset"]["extras"][UNITY_NOTES]
                .as_array()
                .map(|notes| {
                    notes
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
        })
        .unwrap_or_default()
}

pub fn is_unity_mesh(asset: &Asset) -> bool {
    matches!(&asset.origin, Origin::UnityObject(object) if object.class_id == 43)
}

pub fn unity_mesh_glb(asset: &Asset) -> Result<Vec<u8>> {
    ensure!(is_unity_mesh(asset), "Nguồn không phải Mesh Unity");
    let bytes = source::bytes(asset, ASSET_LIMIT)?;
    unity_mesh::convert(asset, &bytes).context("Không dựng được Mesh Unity. Có thể xuất nguyên bản")
}

pub(crate) fn is_messiah_mesh_header(head: &[u8]) -> bool {
    messiah_mesh::recognizes(head)
}

pub fn is_convertible_mesh(asset: &Asset) -> bool {
    is_unity_mesh(asset) || asset.format == "MESSIAH MESH"
}

pub fn mesh_glb(asset: &Asset) -> Result<Vec<u8>> {
    if is_unity_mesh(asset) {
        unity_mesh_glb(asset)
    } else {
        ensure!(
            asset.format == "MESSIAH MESH",
            "Nguồn không phải mesh được hỗ trợ"
        );
        let input = source::bytes(asset, ASSET_LIMIT)?;
        messiah_mesh::convert(&asset.name, &input)
            .context("Không dựng được mesh tĩnh Messiah. Có thể xuất nguyên bản")
    }
}

pub fn preview(asset: &Asset) -> Result<Model> {
    let input = if is_convertible_mesh(asset) {
        mesh_glb(asset)?
    } else {
        source::bytes(asset, ASSET_LIMIT)?
    };
    let gltf = gltf::Gltf::from_slice(&input).context("glTF không hợp lệ")?;
    let info = information(&gltf.document);
    let result = (|| -> Result<_> {
        let buffers = read_buffers(asset, &gltf)?;
        let mut scene = motion::Scene::read(&gltf.document, &buffers)?;
        let (appearance, warnings) =
            Appearance::read(asset, &gltf.document, &buffers, &scene.material_indices());
        scene.add_warnings(warnings);
        if is_unity_mesh(asset) {
            scene.add_warnings(unity_notes(&input));
        }
        if is_unity_mesh(asset)
            && gltf
                .skins()
                .any(|skin| skin.name() == Some("Unity Bind Pose"))
        {
            scene.add_warnings(vec![
                "Xương được dựng từ bind pose. Tên và cây xương gốc cần dữ liệu cảnh Unity."
                    .to_owned(),
            ]);
        }
        let lines = scene.pose(None, 0.0, false, false).lines;
        let notice = scene.notice();
        Ok((Some(Box::new(scene)), lines, notice, appearance))
    })();
    let (scene, lines, notice, appearance) = result.unwrap_or_else(|error| {
        (
            None,
            Vec::new(),
            Some(format!("Không dựng được lưới 3D: {error:#}")),
            Appearance::default(),
        )
    });
    Ok(Model {
        information: info,
        lines,
        notice,
        appearance: Arc::new(appearance),
        scene,
    })
}

impl Model {
    pub fn sprite_anchor_nodes(&self) -> &[SpriteAnchorNode] {
        self.scene
            .as_ref()
            .map_or(&[], |scene| scene.sprite_anchors.as_slice())
    }

    pub fn clips(&self) -> &[Clip] {
        self.scene
            .as_ref()
            .map_or(&[], |scene| scene.clips.as_slice())
    }

    pub fn has_skeleton(&self) -> bool {
        self.scene
            .as_ref()
            .is_some_and(|scene| scene.has_skeleton())
    }

    pub fn pose(&self, clip: Option<usize>, seconds: f32, bones: bool) -> Pose {
        self.scene.as_ref().map_or_else(Pose::default, |scene| {
            scene.pose(clip, seconds, bones, false)
        })
    }
    pub fn surface_pose(&self, clip: Option<usize>, seconds: f32, bones: bool) -> Pose {
        self.scene.as_ref().map_or_else(Pose::default, |scene| {
            scene.pose(clip, seconds, bones, true)
        })
    }
}

pub fn inspect(asset: &Asset) -> Result<Value> {
    let input = source::bytes(asset, ASSET_LIMIT)?;
    let gltf = gltf::Gltf::from_slice(&input).context("glTF không hợp lệ")?;
    Ok(information(&gltf.document))
}

fn information(document: &gltf::Document) -> Value {
    let clips: Vec<_> = document.animations().map(|clip| {
        let duration = clip.samplers().filter_map(|sampler| sampler.input().max())
            .filter_map(|max| max.get(0).and_then(Value::as_f64))
            .filter(|value| value.is_finite())
            .fold(0.0_f64, f64::max);
        json!({"name": clip.name(), "samplers": clip.samplers().count(), "duration_seconds": duration})
    }).collect();
    let dependencies: Vec<_> = document
        .buffers()
        .filter_map(|v| match v.source() {
            buffer::Source::Uri(uri) if !uri.starts_with("data:") => Some(uri.to_owned()),
            _ => None,
        })
        .chain(document.images().filter_map(|v| match v.source() {
            gltf::image::Source::Uri { uri, .. } if !uri.starts_with("data:") => {
                Some(uri.to_owned())
            }
            _ => None,
        }))
        .collect();
    json!({
        "meshes": document.meshes().len(),
        "materials": document.materials().len(),
        "textures": document.textures().len(),
        "skins": document.skins().map(|skin| json!({"name": skin.name(), "joints": skin.joints().len()})).collect::<Vec<_>>(),
        "animations": clips,
        "dependencies": dependencies,
    })
}

fn read_buffers(asset: &Asset, gltf: &gltf::Gltf) -> Result<Vec<Vec<u8>>> {
    let mut buffers = Vec::new();
    let mut byte_count = 0;
    for buffer in gltf.buffers() {
        byte_count += buffer.length() as u64;
        ensure!(byte_count <= BUFFER_LIMIT, "Bộ đệm 3D vượt 192 MiB");
        let mut bytes = match buffer.source() {
            buffer::Source::Bin => {
                let data = gltf
                    .blob
                    .as_deref()
                    .ok_or_else(|| anyhow!("Thiếu khối BIN"))?;
                ensure!(data.len() as u64 <= BUFFER_LIMIT, "Khối BIN quá lớn");
                data.to_vec()
            }
            buffer::Source::Uri(uri) => read_buffer(asset, uri, buffer.length())?,
        };
        ensure!(bytes.len() >= buffer.length(), "Bộ đệm glTF thiếu dữ liệu");
        bytes.truncate(buffer.length());
        buffers.push(bytes);
    }
    Ok(buffers)
}

fn read_buffer(asset: &Asset, uri: &str, expected: usize) -> Result<Vec<u8>> {
    let data = read_dependency(asset, uri, expected as u64)?;
    ensure!(data.len() == expected, "Kích thước tệp phụ không khớp");
    Ok(data)
}

fn read_dependency(asset: &Asset, uri: &str, limit: u64) -> Result<Vec<u8>> {
    if let Some(data) = uri.strip_prefix("data:") {
        let (kind, data) = data
            .split_once(',')
            .ok_or_else(|| anyhow!("data URI không hợp lệ"))?;
        ensure!(
            kind.ends_with(";base64") && data.len() as u64 <= (limit.div_ceil(3) * 4),
            "data URI nằm ngoài phạm vi hỗ trợ"
        );
        let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
        ensure!(bytes.len() as u64 <= limit, "Tệp phụ vượt giới hạn đọc");
        return Ok(bytes);
    }
    let decoded = percent_encoding::percent_decode_str(uri).decode_utf8()?;
    ensure!(
        !uri.contains(['?', '#']) && !decoded.contains(['\\', ':', '\0']),
        "URI tệp phụ không hỗ trợ: {uri}"
    );
    let relative = Path::new(decoded.as_ref());
    ensure!(
        relative
            .components()
            .all(|c| matches!(c, Component::Normal(_))),
        "Đường dẫn tệp phụ không an toàn"
    );
    match &asset.origin {
        Origin::UnityObject(_) => Err(anyhow!("Đối tượng Unity chưa hỗ trợ tệp phụ glTF")),
        Origin::Mpk(_) => Err(anyhow!("Gói MPK chưa hỗ trợ tệp phụ glTF")),
        Origin::StoredArchive(_) => Err(anyhow!("Gói này chưa hỗ trợ tệp phụ glTF. Hãy dùng GLB tự chứa hoặc xuất các tệp phụ cùng mô hình.")),
        Origin::Pck(_) => source::pck_dependency(asset, decoded.as_ref(), limit),
        Origin::Unity(_) => source::unity_dependency(asset, decoded.as_ref(), limit),
        Origin::File(file) => {
            let parent = file
                .parent()
                .ok_or_else(|| anyhow!("Thiếu thư mục mô hình"))?
                .canonicalize()?;
            let full_path = parent
                .join(relative)
                .canonicalize()
                .with_context(|| format!("Thiếu tệp phụ {uri}"))?;
            ensure!(
                full_path.starts_with(&parent) && full_path.is_file(),
                "Tệp phụ nằm ngoài thư mục mô hình"
            );
            let file = fs::File::open(full_path)?;
            ensure!(file.metadata()?.len() <= limit, "Tệp phụ vượt giới hạn đọc");
            let mut bytes = Vec::new();
            file.take(limit + 1).read_to_end(&mut bytes)?;
            ensure!(bytes.len() as u64 <= limit, "Tệp phụ vượt giới hạn đọc");
            Ok(bytes)
        }
        Origin::Zip { archive, name, .. } => {
            let path = name.replace('\\', "/");
            let prefix = path.rsplit_once('/').map_or("", |(prefix, _)| prefix);
            let filename = if prefix.is_empty() {
                decoded.into_owned()
            } else {
                format!("{prefix}/{decoded}")
            };
            let mut zip = ZipArchive::new(fs::File::open(archive)?)?;
            let index = zip
                .index_for_name(&filename)
                .ok_or_else(|| anyhow!("Thiếu tệp phụ {uri} trong ZIP"))?;
            let entry = zip.by_index(index)?;
            let dependency = Asset {
                name: filename.clone(),
                origin: Origin::Zip {
                    archive: archive.clone(),
                    index,
                    name: filename,
                    crc: entry.crc32(),
                },
                size: entry.size(),
                ..asset.clone()
            };
            source::bytes(&dependency, limit)
        }
    }
}
