use super::{glb::MeshGlb, half_to_f32};
use anyhow::{bail, ensure, Context, Result};
use glam::Vec3;
use serde_json::{json, Map};

const TYPE8_HEADER: &[u8; 12] = b".MESSIAH\x08\0\0\0";
const MAX_VERTICES: usize = 65_536;
const MAX_INDICES: usize = 3_000_000;
const SUBGRID_RANGE_BYTES: usize = 16;
const MAX_SUBGRID_BYTES: usize = 128;
const TRAILER_BYTES: usize = 52;
const TANGENT_BYTES: usize = 16;

pub(super) fn recognizes(bytes: &[u8]) -> bool {
    bytes.starts_with(TYPE8_HEADER)
}

#[derive(Default)]
struct Layout {
    stride: usize,
    normal: Option<usize>,
    color: Option<usize>,
    uv: Vec<usize>,
}

impl Layout {
    fn parse(descriptor: &str) -> Result<Self> {
        let mut tokens = descriptor.split('_');
        ensure!(tokens.next() == Some("P3F"), "Cần vị trí đỉnh P3F");
        let mut layout = Self {
            stride: 12,
            ..Self::default()
        };
        for token in tokens {
            match token {
                "N4B" if layout.normal.is_none() => layout.normal = Some(layout.stride),
                "C4B" if layout.color.is_none() => layout.color = Some(layout.stride),
                "T2F" if layout.uv.len() < 2 => layout.uv.push(layout.stride),
                _ => bail!("Thuộc tính đỉnh Messiah chưa hỗ trợ: {token}"),
            }
            layout.stride += if token == "T2F" { 8 } else { 4 };
        }
        Ok(layout)
    }
}

struct Geometry<'a> {
    layout: Layout,
    parts: Vec<std::ops::Range<usize>>,
    vertices: &'a [u8],
    tangent_stream: Option<&'a [u8]>,
    indices: &'a [u8],
    min: Vec3,
    max: Vec3,
}

pub(super) fn convert(name: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    ensure!(recognizes(bytes), "Cần đối tượng Messiah subtype 8");
    let geometry = geometry(&bytes[TYPE8_HEADER.len()..])?;
    geometry.glb(name)
}

fn geometry(mut bytes: &[u8]) -> Result<Geometry<'_>> {
    let header = take(&mut bytes, 12)?;
    ensure!(
        matches!(short(header, 0), 0 | 2),
        "Mã khối mesh Messiah chưa hỗ trợ"
    );
    let subgrids = usize::from(short(header, 2));
    let vertex_count = word(header, 4);
    let index_count = word(header, 8);
    ensure!(
        (3..=MAX_VERTICES).contains(&vertex_count),
        "Số đỉnh Messiah không hợp lệ"
    );
    ensure!(
        (3..=MAX_INDICES).contains(&index_count) && index_count.is_multiple_of(3),
        "Số chỉ mục tam giác Messiah không hợp lệ"
    );
    ensure!(
        subgrids <= index_count / 3,
        "Số subgrid Messiah không hợp lệ"
    );
    let mut descriptors = ["None"; 4];
    for descriptor in &mut descriptors {
        let length = usize::from(short(take(&mut bytes, 2)?, 0));
        ensure!(
            (1..=64).contains(&length),
            "Độ dài mô tả đỉnh Messiah không hợp lệ"
        );
        *descriptor = std::str::from_utf8(take(&mut bytes, length)?)?;
    }
    let layout = Layout::parse(descriptors[0])?;
    let tangent_stride = match &descriptors[1..] {
        ["None", "None", "None"] => 0,
        ["T4H_B4H", "None", "None"] => TANGENT_BYTES,
        _ => bail!("Luồng đỉnh phụ của mesh Messiah chưa hỗ trợ"),
    };
    let bounds = take(&mut bytes, 24)?;
    let lower = point(bounds, 0);
    let upper = point(bounds, 12);
    ensure!(
        lower.is_finite()
            && upper.is_finite()
            && lower.cmple(upper).all()
            && lower.abs().max(upper.abs()).max_element() <= 100_000.0,
        "Hộp bao Messiah không hợp lệ"
    );
    let index_length = index_count * 2;
    let stream_length = vertex_count * (layout.stride + tangent_stride);
    let table_length = bytes
        .len()
        .checked_sub(index_length + stream_length + TRAILER_BYTES)
        .context("Mesh Messiah thiếu bộ đệm hình học hoặc trailer")?;
    let record_size = subgrid_record_size(table_length, subgrids)?;
    let subgrid_data = take(&mut bytes, table_length)?;
    let pairs = [
        (
            &bytes[index_length..index_length + stream_length],
            &bytes[..index_length],
        ),
        (
            &bytes[..stream_length],
            &bytes[stream_length..stream_length + index_length],
        ),
    ];
    let mut selected = None;
    for (streams, indices) in pairs {
        let vertices = &streams[..vertex_count * layout.stride];
        let Some((min, max)) = vertex_bounds(vertices, &layout, lower, upper) else {
            continue;
        };
        let Ok(parts) = index_ranges(indices, subgrid_data, record_size, vertex_count) else {
            continue;
        };
        ensure!(selected.is_none(), "Thứ tự bộ đệm mesh Messiah không rõ");
        let tangent_stream = (tangent_stride != 0).then_some(&streams[vertices.len()..]);
        selected = Some((vertices, tangent_stream, indices, min, max, parts));
    }
    let (vertices, tangent_stream, indices, min, max, parts) =
        selected.context("Không xác minh được đỉnh, chỉ mục và subgrid của Messiah")?;
    Ok(Geometry {
        layout,
        parts,
        vertices,
        tangent_stream,
        indices,
        min,
        max,
    })
}

fn vertex_bounds(bytes: &[u8], layout: &Layout, lower: Vec3, upper: Vec3) -> Option<(Vec3, Vec3)> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let span = (upper - lower).length();
    let tolerance = 0.002 + 0.02 * span;
    for vertex in bytes.chunks_exact(layout.stride) {
        let p = point(vertex, 0);
        if !p.is_finite() || !p.cmpge(lower - tolerance).all() || !p.cmple(upper + tolerance).all()
        {
            return None;
        }
        if layout
            .uv
            .iter()
            .any(|&at| !(float(vertex, at).is_finite() && float(vertex, at + 4).is_finite()))
        {
            return None;
        }
        min = min.min(p);
        max = max.max(p);
    }
    ((max - min).length() >= (0.5 * span - tolerance).max(f32::EPSILON)).then_some((min, max))
}

fn subgrid_record_size(table_length: usize, subgrid_count: usize) -> Result<usize> {
    if subgrid_count == 0 {
        ensure!(
            table_length == 0,
            "Có dữ liệu subgrid ngoài số lượng khai báo"
        );
        return Ok(SUBGRID_RANGE_BYTES);
    }
    let size = table_length / subgrid_count;
    ensure!(
        (SUBGRID_RANGE_BYTES..=MAX_SUBGRID_BYTES).contains(&size)
            && size.is_multiple_of(4)
            && size * subgrid_count == table_length,
        "Kích thước bảng subgrid Messiah không hợp lệ"
    );
    Ok(size)
}

fn index_ranges(
    indices: &[u8],
    subgrids: &[u8],
    record_size: usize,
    vertex_count: usize,
) -> Result<Vec<std::ops::Range<usize>>> {
    if subgrids.is_empty() {
        validate_indices(indices, 0..vertex_count)?;
        return Ok(std::iter::once(0..indices.len()).collect());
    }
    let mut ranges = Vec::new();
    let mut end = 0;
    for record in subgrids.chunks_exact(record_size) {
        let fields = &record[record_size - SUBGRID_RANGE_BYTES..];
        let start = word(fields, 0);
        let count = word(fields, 4);
        let vertex_start = word(fields, 8);
        let vertex_end = vertex_start
            .checked_add(word(fields, 12))
            .context("Phạm vi đỉnh subgrid Messiah vượt giới hạn")?;
        ensure!(
            start == end / 2
                && count <= indices.len() / 2 - start
                && count > 0
                && count.is_multiple_of(3)
                && vertex_start < vertex_end
                && vertex_end <= vertex_count,
            "Phạm vi subgrid Messiah không hợp lệ"
        );
        let range = end..(start + count) * 2;
        let data = indices
            .get(range.clone())
            .context("Subgrid vượt bộ đệm chỉ mục")?;
        validate_indices(data, vertex_start..vertex_end)?;
        end = range.end;
        ranges.push(range);
    }
    ensure!(
        end == indices.len(),
        "Subgrid Messiah không phủ hết chỉ mục"
    );
    Ok(ranges)
}

fn validate_indices(indices: &[u8], bounds: std::ops::Range<usize>) -> Result<()> {
    let mut useful = false;
    for triangle in indices.as_chunks::<6>().0 {
        let [a, b, c] = [0, 2, 4].map(|i| usize::from(short(triangle, i)));
        ensure!(
            bounds.contains(&a) && bounds.contains(&b) && bounds.contains(&c),
            "Chỉ mục Messiah vượt phạm vi đỉnh của subgrid"
        );
        useful |= a != b && b != c && c != a;
    }
    ensure!(
        useful,
        "Subgrid Messiah thiếu tam giác có ba đỉnh khác nhau"
    );
    Ok(())
}

impl Geometry<'_> {
    fn tangents(&self) -> Option<Vec<[f32; 4]>> {
        let normal_offset = self.layout.normal?;
        let frames = self.tangent_stream?.as_chunks::<TANGENT_BYTES>().0;
        let mut tangents = Vec::with_capacity(frames.len());
        for (vertex, frame) in self.vertices.chunks_exact(self.layout.stride).zip(frames) {
            let normal = normal_at(vertex, normal_offset);
            let tangent = half_vector(frame, 0);
            let bitangent = half_vector(frame, 8).try_normalize()?;
            let tangent = (tangent - normal * normal.dot(tangent)).try_normalize()?;
            let agreement = normal.cross(tangent).dot(bitangent);
            if agreement.abs() < 1e-4 {
                return None;
            }
            tangents.push([tangent.x, tangent.y, tangent.z, agreement.signum()]);
        }
        for triangle in self.indices.as_chunks::<6>().0 {
            let signs = [0, 2, 4].map(|at| tangents[usize::from(short(triangle, at))][3]);
            if signs[0] != signs[1] || signs[1] != signs[2] {
                return None;
            }
        }
        Some(tangents)
    }

    fn glb(self, name: &str) -> Result<Vec<u8>> {
        let mut glb = MeshGlb::default();
        let count = self.vertices.len() / self.layout.stride;
        let mut attributes = Map::new();
        for vertex in self.vertices.chunks_exact(self.layout.stride) {
            glb.bin.extend_from_slice(&vertex[..12]);
        }
        attributes.insert(
            "POSITION".into(),
            json!(glb.accessor(
                0,
                Some(34962),
                json!({"componentType":5126,"count":count,"type":"VEC3",
                "min":self.min.to_array(),"max":self.max.to_array()})
            )),
        );
        if let Some(offset) = self.layout.normal {
            let start = glb.bin.len();
            for vertex in self.vertices.chunks_exact(self.layout.stride) {
                for component in normal_at(vertex, offset).to_array() {
                    glb.bin.extend(component.to_le_bytes());
                }
            }
            attributes.insert(
                "NORMAL".into(),
                json!(glb.accessor(
                    start,
                    Some(34962),
                    json!({"componentType":5126,"count":count,"type":"VEC3"})
                )),
            );
        }
        if let Some(tangents) = self.tangents() {
            let start = glb.bin.len();
            for tangent in tangents {
                for component in tangent {
                    glb.bin.extend(component.to_le_bytes());
                }
            }
            attributes.insert(
                "TANGENT".into(),
                json!(glb.accessor(
                    start,
                    Some(34962),
                    json!({"componentType":5126,"count":count,"type":"VEC4"}),
                )),
            );
        }
        if let Some(offset) = self.layout.color {
            let start = glb.bin.len();
            for vertex in self.vertices.chunks_exact(self.layout.stride) {
                glb.bin.extend_from_slice(&vertex[offset..offset + 4]);
            }
            attributes.insert(
                "COLOR_0".into(),
                json!(glb.accessor(
                    start,
                    Some(34962),
                    json!({"componentType":5121,"normalized":true,"count":count,"type":"VEC4"})
                )),
            );
        }
        for (set, offset) in self.layout.uv.into_iter().enumerate() {
            let start = glb.bin.len();
            for vertex in self.vertices.chunks_exact(self.layout.stride) {
                glb.bin.extend_from_slice(&vertex[offset..offset + 8]);
            }
            attributes.insert(
                format!("TEXCOORD_{set}"),
                json!(glb.accessor(
                    start,
                    Some(34962),
                    json!({"componentType":5126,"count":count,"type":"VEC2"})
                )),
            );
        }
        let mut primitives = Vec::with_capacity(self.parts.len());
        for part in self.parts {
            let count = part.len() / 2;
            let start = glb.bin.len();
            for index in self.indices[part].as_chunks::<2>().0 {
                glb.bin
                    .extend(u32::from(u16::from_le_bytes(*index)).to_le_bytes());
            }
            let indices = glb.accessor(
                start,
                Some(34963),
                json!({"componentType":5125,"count":count,"type":"SCALAR"}),
            );
            primitives.push(json!({"attributes":attributes,"indices":indices,"mode":4}));
        }
        glb.finish(MeshGlb::document(name, primitives))
    }
}

fn normal_at(vertex: &[u8], offset: usize) -> Vec3 {
    let normal = Vec3::from_array([0, 1, 2].map(|i| f32::from(vertex[offset + i])));
    (normal / 127.5 - Vec3::ONE).normalize_or_zero()
}

fn half_vector(frame: &[u8], offset: usize) -> Vec3 {
    Vec3::from_array([0, 2, 4].map(|i| half_to_f32(short(frame, offset + i))))
}

fn take<'a>(bytes: &mut &'a [u8], length: usize) -> Result<&'a [u8]> {
    let (value, rest) = bytes
        .split_at_checked(length)
        .context("Mesh Messiah bị cắt ngắn")?;
    *bytes = rest;
    Ok(value)
}

fn short(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn word(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

fn float(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn point(bytes: &[u8], offset: usize) -> Vec3 {
    Vec3::new(
        float(bytes, offset),
        float(bytes, offset + 4),
        float(bytes, offset + 8),
    )
}
