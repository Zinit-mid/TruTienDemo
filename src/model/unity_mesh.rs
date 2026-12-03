use crate::{catalog::Asset, source};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::{json, Map, Value};
use std::{borrow::Cow, collections::HashMap};

mod materials;
mod skin;

const MAX_VERTICES: usize = 1_000_000;
const MAX_INDICES: usize = 3_000_000;
const MAX_EXTRA_UV_BYTES: usize = 64 * 1024 * 1024;
const UV0: &str = "TEXCOORD_0";

struct Part {
    slot: usize,
    first_byte: usize,
    count: usize,
    base_vertex: u32,
}

#[derive(Clone, Copy)]
struct Channel {
    stream: usize,
    offset: usize,
    format: u8,
    dimension: usize,
}

impl Channel {
    fn component_size(self) -> Result<usize> {
        Ok(match self.format {
            0 | 10 | 11 => 4,
            1 | 4 | 5 | 8 | 9 => 2,
            2 | 3 | 6 | 7 => 1,
            other => bail!("VertexFormat Unity #{other} chưa hỗ trợ"),
        })
    }

    fn float_components(self, stream: Stream, vertices: &[u8], vertex: usize) -> [f32; 3] {
        let size = if self.format == 0 { 4 } else { 2 };
        let offset = stream.offset + vertex * stream.stride + self.offset;
        let mut values = [0.; 3];
        for (component, value) in values[..self.dimension].iter_mut().enumerate() {
            let at = offset + component * size;
            *value = if size == 4 {
                f32::from_le_bytes(vertices[at..at + 4].try_into().unwrap())
            } else {
                half(u16::from_le_bytes(vertices[at..at + 2].try_into().unwrap()))
            };
        }
        values
    }
}

#[derive(Clone, Copy, Default)]
struct Stream {
    offset: usize,
    stride: usize,
}

pub(super) fn convert(asset: &Asset, bytes: &[u8]) -> Result<Vec<u8>> {
    let revision = source::unity_desktop_revision(asset)?;
    let mut fields = revision.split('.');
    let version = fields
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .zip(fields.next().and_then(|s| s.parse::<u32>().ok()));
    let (year, minor) = version
        .filter(|v| ((2020, 3)..=(2022, 3)).contains(v))
        .with_context(|| format!("Mesh Unity {revision} chưa hỗ trợ"))?;

    let mut reader = Reader { bytes, offset: 0 };
    let name = std::str::from_utf8(reader.array(4096, 1)?)?;
    reader.align()?;
    let count = reader.count(4096)?;
    ensure!(count > 0, "Mesh Unity không có submesh");
    let mut parts = Vec::with_capacity(count);
    let mut total_indices = 0;
    for slot in 0..count {
        let first_byte = reader.u32()? as usize;
        let count = reader.count(MAX_INDICES - total_indices)?;
        let topology = reader.u32()?;
        let base_vertex = reader.u32()?;
        reader.take(32)?; // Vertex range and local AABB
        ensure!(
            topology == 0 && count % 3 == 0,
            "Chỉ hỗ trợ submesh Unity dạng tam giác"
        );
        if count != 0 {
            parts.push(Part {
                slot,
                first_byte,
                count,
                base_vertex,
            });
            total_indices += count;
        }
    }
    ensure!(!parts.is_empty(), "Mesh Unity không có tam giác");

    let skin = skin::Skin::read(&mut reader)?;
    ensure!(reader.take(4)?[0] == 0, "Mesh Unity nén chưa hỗ trợ");
    let index_size = match reader.u32()? {
        0 => 2,
        1 => 4,
        _ => bail!("IndexFormat Unity không hợp lệ"),
    };
    let index_bytes = reader.array(MAX_INDICES * 4, 1)?;
    reader.align()?;
    let vertex_count = reader.count(MAX_VERTICES)?;
    ensure!(vertex_count > 0, "Mesh Unity không có đỉnh");
    let channels = reader
        .array(14, 4)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| Channel {
            stream: usize::from(c[0]),
            offset: usize::from(c[1]),
            format: c[2],
            dimension: usize::from(c[3] & 15),
        })
        .collect::<Vec<_>>();
    let inline_vertices = reader.array(bytes.len(), 1)?;
    let external_vertices;
    let vertices = if inline_vertices.is_empty() {
        external_vertices = read_streamed_vertices(asset, &mut reader, year)?;
        external_vertices.as_slice()
    } else {
        inline_vertices
    };

    let mut streams = [Stream::default(); 14];
    for channel in channels.iter().filter(|c| c.dimension > 0) {
        ensure!(
            channel.dimension <= 4 && channel.stream < streams.len(),
            "Kênh đỉnh Unity không hợp lệ"
        );
        streams[channel.stream].stride += channel.component_size()? * channel.dimension;
    }
    let mut offset = 0;
    for stream in &mut streams {
        stream.offset = offset;
        offset = (offset + stream.stride * vertex_count).next_multiple_of(16);
    }
    for channel in channels.iter().filter(|c| c.dimension > 0) {
        let stream = streams[channel.stream];
        let end = channel.offset + channel.dimension * channel.component_size()?;
        ensure!(end <= stream.stride, "Kênh đỉnh Unity vượt stride");
        let required = stream.offset + (vertex_count - 1) * stream.stride + end;
        ensure!(required <= vertices.len(), "Dữ liệu đỉnh Unity bị cắt ngắn");
    }

    let mut glb = MeshGlb::default();
    let mut attributes = Map::new();
    for (index, label, dimension) in [(0, "POSITION", 3), (1, "NORMAL", 3), (4, UV0, 2)] {
        let Some(channel) = channels.get(index).filter(|c| c.dimension > 0) else {
            ensure!(index != 0, "Mesh Unity thiếu kênh POSITION");
            continue;
        };
        ensure!(
            channel.dimension == dimension && matches!(channel.format, 0 | 1),
            "Kênh {label} cần Float32 hoặc Float16 với {dimension} thành phần"
        );
        let stream = streams[channel.stream];
        let start = glb.bin.len();
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for vertex in 0..vertex_count {
            let mut values = channel.float_components(stream, vertices, vertex);
            if index == 4 {
                values[1] = 1.0 - values[1]; // Unity UV origin is bottom left.
            } else {
                values[0] = -values[0]; // Reflect X from Unity to glTF.
            }
            ensure!(
                values.iter().all(|v| v.is_finite()),
                "Kênh {label} chứa giá trị không hữu hạn"
            );
            if index == 1 {
                let normal = glam::Vec3::from_array(values);
                ensure!(
                    normal.length_squared().is_finite(),
                    "Pháp tuyến Unity ngoài phạm vi"
                );
                values = normal.try_normalize().unwrap_or(glam::Vec3::Z).to_array();
            }
            for (component, &value) in values[..dimension].iter().enumerate() {
                min[component] = min[component].min(value);
                max[component] = max[component].max(value);
                glb.bin.extend(value.to_le_bytes());
            }
        }
        let kind = if dimension == 3 { "VEC3" } else { "VEC2" };
        let mut accessor = json!({"componentType":5126,"count":vertex_count,"type":kind});
        if index == 0 {
            accessor["min"] = json!(min);
            accessor["max"] = json!(max);
        }
        let index = glb.accessor(start, Some(34962), accessor);
        attributes.insert(label.into(), json!(index));
    }

    skin.attributes(
        &mut glb,
        &mut attributes,
        vertex_count,
        &channels,
        &streams,
        vertices,
    )?;

    let materials = if (year, minor) == (2022, 3) {
        materials::SurfaceMaterials::collect(asset, count, attributes.contains_key(UV0), &mut glb)
    } else {
        materials::SurfaceMaterials::default()
    };
    let mut primitives = Vec::with_capacity(parts.len());
    let mut uv_accessors = HashMap::new();
    for part in parts {
        let length = part.count * index_size;
        ensure!(
            part.first_byte % index_size == 0,
            "Offset chỉ mục Unity lệch căn lề"
        );
        let data = index_bytes
            .get(part.first_byte..)
            .and_then(|tail| tail.get(..length))
            .context("Submesh Unity vượt index buffer")?;
        let start = glb.bin.len();
        for triangle in data.chunks_exact(index_size * 3) {
            for i in [0, 2, 1] {
                let index = &triangle[i * index_size..(i + 1) * index_size];
                let value = if index_size == 2 {
                    u32::from(u16::from_le_bytes(index.try_into()?))
                } else {
                    u32::from_le_bytes(index.try_into()?)
                };
                let value = value
                    .checked_add(part.base_vertex)
                    .filter(|&v| (v as usize) < vertex_count)
                    .context("Chỉ mục Unity vượt số đỉnh")?;
                glb.bin.extend(value.to_le_bytes());
            }
        }
        let indices = glb.accessor(
            start,
            Some(34963),
            json!({"componentType":5125,"count":part.count,"type":"SCALAR"}),
        );
        let mut primitive = json!({"attributes":attributes,"indices":indices,"mode":4});
        if let Some(material) = materials.slot(part.slot) {
            primitive["material"] = json!(material.index);
            if let Some(uv) = material.uv.filter(|uv| *uv != [1., 1., 0., 0.]) {
                let key = uv.map(f32::to_bits);
                let bytes_with_new_uv = (uv_accessors.len() + 1) * vertex_count * 8;
                let accessor = match uv_accessors.entry(key) {
                    std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        ensure!(
                            bytes_with_new_uv <= MAX_EXTRA_UV_BYTES,
                            "Dữ liệu UV vật liệu Unity vượt giới hạn 64 MiB"
                        );
                        let channel = channels[4];
                        *entry.insert(transformed_uv(&mut glb, vertex_count, uv, |vertex| {
                            channel.float_components(streams[channel.stream], vertices, vertex)
                        })?)
                    }
                };
                primitive["attributes"][UV0] = json!(accessor);
            }
        }
        primitives.push(primitive);
    }
    glb.finish(
        asset,
        if name.is_empty() { &asset.name } else { name },
        primitives,
        skin,
        materials,
    )
}

fn transformed_uv(
    glb: &mut MeshGlb,
    vertex_count: usize,
    transform: [f32; 4],
    coordinates: impl Fn(usize) -> [f32; 3],
) -> Result<usize> {
    let [scale_u, scale_v, offset_u, offset_v] = transform.map(f64::from);
    let start = glb.bin.len();
    for vertex in 0..vertex_count {
        let [u, v, _] = coordinates(vertex).map(f64::from);
        let u = (u * scale_u + offset_u) as f32;
        // Apply the transform in Unity space, then flip V for glTF.
        let v = (1. - (v * scale_v + offset_v)) as f32;
        ensure!(
            u.is_finite() && v.is_finite(),
            "UV vật liệu Unity ngoài phạm vi"
        );
        glb.bin.extend(u.to_le_bytes());
        glb.bin.extend(v.to_le_bytes());
    }
    Ok(glb.accessor(
        start,
        Some(34962),
        json!({"componentType":5126,"count":vertex_count,"type":"VEC2"}),
    ))
}

fn read_streamed_vertices(asset: &Asset, reader: &mut Reader<'_>, year: u32) -> Result<Vec<u8>> {
    reader.align()?;
    // CompressedMesh stores ten packed vectors. The float variants add range and start.
    for float_vector in [
        true, true, true, true, false, false, false, true, false, false,
    ] {
        ensure!(reader.u32()? == 0, "Dữ liệu Mesh Unity nén chưa hỗ trợ");
        if float_vector {
            reader.take(8)?;
        }
        ensure!(reader.u32()? == 0, "Dữ liệu Mesh Unity nén chưa hỗ trợ");
        reader.take(1)?; // Packed bit size
        reader.align()?;
    }
    reader.take(32)?; // UVInfo, local AABB and mesh usage flags
    if year >= 2022 {
        reader.take(4)?; // Cooking options
    }
    for _ in 0..2 {
        reader.array(reader.bytes.len(), 1)?; // Baked collision data
        reader.align()?;
    }
    reader.take(8)?; // Mesh metrics
    let offset = u64::from_le_bytes(reader.take(8)?.try_into()?);
    let size = u64::from(reader.u32()?);
    let path = std::str::from_utf8(reader.array(4096, 1)?)?;
    ensure!(
        !path.is_empty() && size > 0,
        "Mesh Unity thiếu dữ liệu đỉnh và tệp đi kèm"
    );
    source::unity_resource_stream(asset, path, offset, size, super::ASSET_LIMIT)
        .context("Không đọc được dữ liệu đỉnh Mesh Unity")
}

#[derive(Default)]
struct MeshGlb {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl MeshGlb {
    fn accessor(&mut self, start: usize, target: Option<u32>, mut value: Value) -> usize {
        value["bufferView"] = json!(self.views.len());
        let mut view = json!({"buffer":0,"byteOffset":start,"byteLength":self.bin.len()-start});
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.views.push(view);
        let index = self.accessors.len();
        self.accessors.push(value);
        index
    }

    fn finish(
        mut self,
        asset: &Asset,
        name: &str,
        primitives: Vec<Value>,
        skin: skin::Skin,
        materials: materials::SurfaceMaterials,
    ) -> Result<Vec<u8>> {
        let mut data = json!({
            "asset":{"version":"2.0","generator":"Game Asset Studio"},
            "meshes":[{"name":name,"primitives":primitives}],
            "nodes":[{"name":name,"mesh":0}],"scenes":[{"nodes":[0]}],"scene":0
        });
        skin.add_to_document(asset, &mut self, &mut data);
        materials.add_to_document(&mut data);
        data["buffers"] = json!([{"byteLength":self.bin.len()}]);
        data["bufferViews"] = json!(self.views);
        data["accessors"] = json!(self.accessors);
        let glb = gltf::binary::Glb {
            header: gltf::binary::Header {
                magic: *b"glTF",
                version: 2,
                length: 0,
            },
            json: Cow::Owned(serde_json::to_vec(&data)?),
            bin: Some(Cow::Owned(self.bin)),
        };
        let mut bytes = Vec::new();
        glb.to_writer(&mut bytes)?;
        Ok(bytes)
    }
}

fn half(bits: u16) -> f32 {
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

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let data = self
            .bytes
            .get(self.offset..)
            .and_then(|tail| tail.get(..length))
            .ok_or_else(|| anyhow!("Cấu trúc Mesh Unity bị cắt ngắn"))?;
        self.offset += length;
        Ok(data)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn count(&mut self, limit: usize) -> Result<usize> {
        let count = self.u32()? as usize;
        ensure!(count <= limit, "Số mục Mesh Unity vượt giới hạn");
        Ok(count)
    }

    fn array(&mut self, limit: usize, stride: usize) -> Result<&'a [u8]> {
        let count = self.count(limit)?;
        self.take(count * stride)
    }

    fn align(&mut self) -> Result<()> {
        self.take((4 - self.offset % 4) % 4)?;
        Ok(())
    }
}
