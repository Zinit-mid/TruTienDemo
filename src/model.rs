use crate::{
    catalog::{Asset, Origin},
    source,
};
use anyhow::{anyhow, ensure, Context, Result};
use base64::Engine as _;
use gltf::buffer;
use serde_json::{json, Value};
use std::fs;
use std::path::{Component, Path};
use zip::ZipArchive;

const ASSET_LIMIT: u64 = 128 * 1024 * 1024;
const BUFFER_LIMIT: u64 = 192 * 1024 * 1024;
mod motion;
pub use motion::{Clip, Pose};

pub struct Model {
    pub information: Value,
    pub lines: Vec<[[f32; 3]; 2]>,
    pub notice: Option<String>,
    scene: Option<Box<motion::Scene>>,
}

pub fn preview(asset: &Asset) -> Result<Model> {
    let input = source::bytes(asset, ASSET_LIMIT)?;
    let gltf = gltf::Gltf::from_slice(&input).context("glTF không hợp lệ")?;
    let info = information(&gltf.document);
    let (scene, lines, notice) = match read_buffers(asset, &gltf)
        .and_then(|buffers| motion::Scene::read(&gltf.document, &buffers))
    {
        Ok(scene) => {
            let lines = scene.pose(None, 0.0, false).lines;
            let notice = scene.notice();
            (Some(Box::new(scene)), lines, notice)
        }
        Err(error) => (
            None,
            Vec::new(),
            Some(format!("Không dựng được lưới 3D: {error:#}")),
        ),
    };
    Ok(Model {
        information: info,
        lines,
        notice,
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
        self.scene
            .as_ref()
            .map_or_else(Pose::default, |scene| scene.pose(clip, seconds, bones))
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
        let bytes = match buffer.source() {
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
        buffers.push(bytes);
    }
    Ok(buffers)
}

fn read_buffer(asset: &Asset, uri: &str, expected: usize) -> Result<Vec<u8>> {
    if let Some(data) = uri.strip_prefix("data:") {
        let (kind, data) = data
            .split_once(',')
            .ok_or_else(|| anyhow!("data URI không hợp lệ"))?;
        ensure!(
            kind.ends_with(";base64") && data.len() <= expected.saturating_add(3).saturating_mul(2),
            "data URI nằm ngoài phạm vi hỗ trợ"
        );
        return Ok(base64::engine::general_purpose::STANDARD.decode(data)?);
    }
    ensure!(
        !uri.contains(['\\', ':', '%', '?', '#', '\0']),
        "URI tệp phụ không hỗ trợ: {uri}"
    );
    let relative = Path::new(uri);
    ensure!(
        relative
            .components()
            .all(|c| matches!(c, Component::Normal(_))),
        "Đường dẫn tệp phụ không an toàn"
    );
    match &asset.origin {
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
            ensure!(
                fs::metadata(&full_path)?.len() == expected as u64,
                "Kích thước tệp phụ không khớp"
            );
            Ok(fs::read(full_path)?)
        }
        Origin::Zip { archive, name, .. } => {
            let path = name.replace('\\', "/");
            let prefix = path.rsplit_once('/').map_or("", |(prefix, _)| prefix);
            let filename = if prefix.is_empty() {
                uri.to_owned()
            } else {
                format!("{prefix}/{uri}")
            };
            let mut zip = ZipArchive::new(fs::File::open(archive)?)?;
            let index = zip
                .index_for_name(&filename)
                .ok_or_else(|| anyhow!("Thiếu tệp phụ {uri} trong ZIP"))?;
            let entry = zip.by_index(index)?;
            ensure!(
                entry.size() == expected as u64,
                "Kích thước tệp phụ không khớp"
            );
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
            source::bytes(&dependency, expected as u64)
        }
    }
}
