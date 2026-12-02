use crate::{
    catalog::{Asset, Origin},
    source,
};
use anyhow::{anyhow, ensure, Context, Result};
use base64::Engine as _;
use gltf::{buffer, mesh::Mode};
use serde_json::{json, Value};
use std::fs;
use std::path::{Component, Path};
use zip::ZipArchive;

const ASSET_LIMIT: u64 = 128 * 1024 * 1024;
const BUFFER_LIMIT: u64 = 192 * 1024 * 1024;
const SEGMENT_LIMIT: usize = 40_000;

pub struct Model {
    pub information: Value,
    pub lines: Vec<[[f32; 3]; 2]>,
    pub notice: Option<String>,
}

pub fn preview(asset: &Asset) -> Result<Model> {
    let input = source::bytes(asset, ASSET_LIMIT)?;
    let gltf = gltf::Gltf::from_slice(&input).context("glTF không hợp lệ")?;
    let info = information(&gltf.document);
    let (lines, notice) = match geometry(asset, &gltf) {
        Ok((lines, limited)) => (
            lines,
            limited.then(|| format!("Xem trước tối đa {SEGMENT_LIMIT} cạnh")),
        ),
        Err(error) => (
            Vec::new(),
            Some(format!("Không dựng được lưới 3D: {error:#}")),
        ),
    };
    Ok(Model {
        information: info,
        lines,
        notice,
    })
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

fn geometry(asset: &Asset, gltf: &gltf::Gltf) -> Result<(Vec<[[f32; 3]; 2]>, bool)> {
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
    let scene = gltf
        .default_scene()
        .or_else(|| gltf.scenes().next())
        .ok_or_else(|| anyhow!("Không có scene"))?;
    let mut lines = Vec::new();
    let mut pending: Vec<_> = scene
        .nodes()
        .map(|node| (node, node_transform_identity(), 0_usize))
        .collect();
    while let Some((node, parent, depth)) = pending.pop() {
        ensure!(depth < 256, "Cây mô hình lồng quá sâu");
        let world = compose(parent, node.transform().matrix());
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                if primitive.mode() != Mode::Triangles {
                    continue;
                }
                let reader = primitive.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
                let Some(positions) = reader.read_positions() else {
                    continue;
                };
                let positions: Vec<_> = positions.map(|p| apply(world, p)).collect();
                let mut indices: Box<dyn Iterator<Item = u32>> = match reader.read_indices() {
                    Some(values) => Box::new(values.into_u32()),
                    None => Box::new(0..positions.len() as u32),
                };
                while let (Some(a), Some(b), Some(c)) =
                    (indices.next(), indices.next(), indices.next())
                {
                    if lines.len() + 3 > SEGMENT_LIMIT {
                        return Ok((normalize(lines), true));
                    }
                    let vertices = [a, b, c].map(|i| positions.get(i as usize).copied());
                    if let [Some(a), Some(b), Some(c)] = vertices {
                        if a.into_iter().chain(b).chain(c).all(f32::is_finite) {
                            lines.extend([[a, b], [b, c], [c, a]]);
                        }
                    }
                }
            }
        }
        pending.extend(node.children().map(|child| (child, world, depth + 1)));
    }
    Ok((normalize(lines), false))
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

fn node_transform_identity() -> [[f32; 4]; 4] {
    std::array::from_fn(|column| std::array::from_fn(|row| if column == row { 1.0 } else { 0.0 }))
}

fn compose(left: [[f32; 4]; 4], right: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    std::array::from_fn(|column| {
        std::array::from_fn(|row| (0..4).map(|i| left[i][row] * right[column][i]).sum())
    })
}

fn apply(matrix: [[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| matrix[3][row] + (0..3).map(|i| matrix[i][row] * p[i]).sum::<f32>())
}

fn normalize(mut lines: Vec<[[f32; 3]; 2]>) -> Vec<[[f32; 3]; 2]> {
    if lines.is_empty() {
        return lines;
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for p in lines.iter().flatten() {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    let extent = (0..3)
        .map(|i| f64::from(max[i]) - f64::from(min[i]))
        .fold(1.0e-9, f64::max);
    for p in lines.iter_mut().flatten() {
        for i in 0..3 {
            let center = (f64::from(max[i]) + f64::from(min[i])) * 0.5;
            p[i] = ((f64::from(p[i]) - center) / extent) as f32;
        }
    }
    lines
}
