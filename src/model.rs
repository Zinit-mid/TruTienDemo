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
use std::path::{Component, PathBuf};
use std::sync::Arc;

const ASSET_LIMIT: u64 = 128 * 1024 * 1024;
const BUFFER_LIMIT: u64 = 192 * 1024 * 1024;
const JSON_LIMIT: u64 = 64 * 1024 * 1024;
/// Giới hạn cho một tệp phụ khi xuất glTF.
pub const DEPENDENCY_LIMIT: u64 = BUFFER_LIMIT;
mod appearance;
mod motion;
pub use appearance::{AlphaMode, Appearance, MagFilter, MinFilter, Texture, WrappingMode};
pub use motion::{Clip, Pose, Surface, SurfaceVertex};

pub struct Model {
    pub information: Value,
    pub lines: Vec<[[f32; 3]; 2]>,
    pub notice: Option<String>,
    pub appearance: Arc<Appearance>,
    scene: Option<Box<motion::Scene>>,
}

pub fn preview(asset: &Asset) -> Result<Model> {
    let mut archives = source::Archives::default();
    let input = source::bytes_with(asset, ASSET_LIMIT, &mut archives)?;
    let gltf = gltf::Gltf::from_slice(&input).context("glTF không hợp lệ")?;
    let info = information(&gltf.document);
    let result = (|| -> Result<_> {
        let buffers = read_buffers(asset, &gltf, &mut archives)?;
        let mut scene = motion::Scene::read(&gltf.document, &buffers)?;
        let (appearance, warnings) = Appearance::read(
            asset,
            &gltf.document,
            &buffers,
            &scene.material_indices(),
            &mut archives,
        );
        scene.add_warnings(warnings);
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

/// Đọc metadata từ phần JSON. Với GLB chỉ đọc header và chunk JSON, không đọc khối BIN.
pub fn inspect(asset: &Asset) -> Result<Value> {
    inspect_with(asset, &mut source::Archives::default())
}

pub fn inspect_with(asset: &Asset, archives: &mut source::Archives) -> Result<Value> {
    let mut json = Vec::new();
    source::read_with(asset, archives, |input| {
        let mut header = [0_u8; 20];
        let mut filled = 0;
        while filled < header.len() {
            let n = input.read(&mut header[filled..])?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        if filled >= 12 && header.starts_with(b"glTF") {
            ensure!(filled == 20, "GLB thiếu chunk JSON");
            let length = u32::from_le_bytes(header[12..16].try_into()?);
            ensure!(
                &header[16..20] == b"JSON",
                "Chunk đầu của GLB không phải JSON"
            );
            ensure!(u64::from(length) <= JSON_LIMIT, "JSON của GLB quá lớn");
            input.take(u64::from(length)).read_to_end(&mut json)?;
            ensure!(json.len() == length as usize, "GLB bị cắt ngắn");
        } else {
            json.extend_from_slice(&header[..filled]);
            input.take(JSON_LIMIT + 1).read_to_end(&mut json)?;
            ensure!(json.len() as u64 <= JSON_LIMIT, "Tệp glTF quá lớn");
        }
        Ok(())
    })?;
    let gltf = gltf::Gltf::from_slice(&json).context("glTF không hợp lệ")?;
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

fn read_buffers(
    asset: &Asset,
    gltf: &gltf::Gltf,
    archives: &mut source::Archives,
) -> Result<Vec<Vec<u8>>> {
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
            buffer::Source::Uri(uri) => read_buffer(asset, uri, buffer.length(), archives)?,
        };
        ensure!(bytes.len() >= buffer.length(), "Bộ đệm glTF thiếu dữ liệu");
        bytes.truncate(buffer.length());
        buffers.push(bytes);
    }
    Ok(buffers)
}

fn read_buffer(
    asset: &Asset,
    uri: &str,
    expected: usize,
    archives: &mut source::Archives,
) -> Result<Vec<u8>> {
    let data = read_dependency(asset, uri, expected as u64, archives)?;
    ensure!(data.len() == expected, "Kích thước tệp phụ không khớp");
    Ok(data)
}

/// Đường dẫn tương đối đã giải mã và kiểm tra an toàn của một URI tệp phụ.
pub fn dependency_path(uri: &str) -> Result<PathBuf> {
    let decoded = percent_encoding::percent_decode_str(uri).decode_utf8()?;
    ensure!(
        !uri.starts_with("data:")
            && !uri.contains(['?', '#'])
            && !decoded.contains(['\\', ':', '\0']),
        "URI tệp phụ không hỗ trợ: {uri}"
    );
    let relative = PathBuf::from(decoded.as_ref());
    ensure!(
        relative.components().count() > 0
            && relative
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
        "Đường dẫn tệp phụ không an toàn"
    );
    Ok(relative)
}

pub fn read_dependency(
    asset: &Asset,
    uri: &str,
    limit: u64,
    archives: &mut source::Archives,
) -> Result<Vec<u8>> {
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
    let relative = dependency_path(uri)?;
    // Dạng "a/b.png" cho tra cứu trong gói (ZIP, PCK).
    let decoded = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    match &asset.origin {
        Origin::Pck(_) => source::pck_dependency(asset, &decoded, limit),
        Origin::File(file) => {
            let parent = dunce::canonicalize(
                file.parent()
                    .ok_or_else(|| anyhow!("Thiếu thư mục mô hình"))?,
            )?;
            let full_path = dunce::canonicalize(parent.join(&relative))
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
                decoded
            } else {
                format!("{prefix}/{decoded}")
            };
            let zip = archives.get(archive)?;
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
            drop(entry);
            source::bytes_with(&dependency, limit, archives)
        }
    }
}
