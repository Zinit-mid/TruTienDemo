pub const POSITIONS: [[f32; 3]; 6] = [
    [-2.0, 0.0, 0.0],
    [0.0, 1.5, 0.0],
    [-0.5, 0.0, 1.0],
    [0.0, 0.0, 1.0],
    [1.0, 1.5, 0.0],
    [2.0, 0.0, 0.0],
];

pub fn pack(wide: bool, topology: u32, second_base: u32) -> Vec<u8> {
    pack_mesh(wide, topology, second_base, 2022, None, None)
}

pub fn pack_stream(year: u32, path: &str, offset: u64, length: u32) -> Vec<u8> {
    pack_mesh(false, 0, 3, year, Some((path, offset, length)), None)
}

#[derive(Clone, Copy)]
pub struct SkinFixture {
    pub quantized: bool,
    pub joint: u8,
    pub singular: bool,
}

pub fn pack_skin(skin: SkinFixture, stream: Option<(&str, u64, u32)>) -> Vec<u8> {
    pack_mesh(false, 0, 3, 2022, stream, Some(skin))
}

fn pack_mesh(
    wide: bool,
    topology: u32,
    second_base: u32,
    year: u32,
    stream: Option<(&str, u64, u32)>,
    skin: Option<SkinFixture>,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    array(&mut bytes, b"Mesh Mau");
    word(&mut bytes, 2);
    for (first, base) in [(0, 0), (if wide { 12 } else { 6 }, second_base)] {
        for value in [first, 3, topology, base, base, 3] {
            word(&mut bytes, value);
        }
        bytes.extend([0; 24]);
    }

    bytes.extend([0; 16]); // Blend shape
    if let Some(skin) = skin {
        word(&mut bytes, 2);
        for translation in [[0.0f32, 0.0, 0.0, 0.0], [-1.0, -1.5, 0.0, 0.0]] {
            for (row, value) in translation.into_iter().enumerate() {
                for col in 0..4 {
                    let element = if skin.singular {
                        0.0
                    } else if row == col {
                        1.0
                    } else if col == 3 {
                        value
                    } else {
                        0.0
                    };
                    bytes.extend(element.to_le_bytes());
                }
            }
        }
        word(&mut bytes, 2);
        word(&mut bytes, 0x11223344);
        word(&mut bytes, 0x55667788);
        word(&mut bytes, 0x11223344);
        word(&mut bytes, 2); // Bone bounds
        bytes.extend([0; 48]);
        word(&mut bytes, 0); // Variable weights
    } else {
        bytes.extend([0; 20]);
    }
    bytes.extend([0, 1, 1, 1]); // No compression; readable
    word(&mut bytes, u32::from(wide));
    let mut indices = Vec::new();
    for i in [0u32, 1, 2, 0, 1, 2] {
        if wide {
            indices.extend(i.to_le_bytes());
        } else {
            indices.extend((i as u16).to_le_bytes());
        }
    }
    array(&mut bytes, &indices);
    word(&mut bytes, POSITIONS.len() as u32);
    word(&mut bytes, if skin.is_some() { 14 } else { 5 });
    bytes.extend([0, 0, 0, 3]); // POSITION float32
    bytes.extend([0, 12, 0, 3]); // NORMAL float32
    bytes.extend([0; 8]); // Tangents and colors absent
    bytes.extend([1, 0, 1, 2]); // UV0 float16 in a second stream
    if let Some(skin) = skin {
        bytes.extend([0; 7 * 4]); // UV1–UV7 absent
        let (format, offset) = if skin.quantized { (2, 4) } else { (0, 16) };
        bytes.extend([2, 0, format, 4]); // BlendWeight
        bytes.extend([2, offset, 6, 4]); // BlendIndices
    }
    let inline = if stream.is_none() {
        skin.map_or_else(vertex_data, skin_vertex_data)
    } else {
        Vec::new()
    };
    array(&mut bytes, &inline);
    // CompressedMesh, local bounds and usage flags.
    bytes.extend([0; 5 * 20 + 5 * 12 + 4 + 24 + 4]);
    if year >= 2022 {
        word(&mut bytes, 0); // Cooking options
    }
    array(&mut bytes, &[1, 2, 3]); // Convex collision data with alignment
    array(&mut bytes, &[4, 5, 6, 7, 8]); // Triangle collision data
    bytes.extend([0; 8]); // Metrics
    let (name, offset, length) = stream.unwrap_or(("", 0, 0));
    bytes.extend(offset.to_le_bytes());
    word(&mut bytes, length);
    array(&mut bytes, name.as_bytes());
    bytes
}

pub fn vertex_data() -> Vec<u8> {
    let mut vertices = Vec::new();
    for position in POSITIONS {
        for value in position.into_iter().chain([0.0, 0.0, 1.0]) {
            vertices.extend(value.to_le_bytes());
        }
    }
    vertices.resize(vertices.len().next_multiple_of(16), 0);
    for [u, v] in [
        [0u16, 0],
        [0x3800, 0x3c00],
        [0x3c00, 0],
        [0, 0],
        [0x3800, 0x3c00],
        [0x3c00, 0],
    ] {
        vertices.extend(u.to_le_bytes());
        vertices.extend(v.to_le_bytes());
    }
    vertices
}

pub fn skin_vertex_data(skin: SkinFixture) -> Vec<u8> {
    let mut vertices = vertex_data();
    vertices.resize(vertices.len().next_multiple_of(16), 0);
    for index in 0..POSITIONS.len() {
        if skin.quantized {
            vertices.extend(if index == 0 {
                [170, 85, 0, 0]
            } else {
                [0, 255, 0, 0]
            });
        } else {
            let weights: [f32; 4] = if index == 0 {
                [0.5, 0.25, 0.25, 0.0]
            } else {
                [0.0, 1.0, 0.0, 0.0]
            };
            for weight in weights {
                vertices.extend(weight.to_le_bytes());
            }
        }
        vertices.extend([0, skin.joint, 0, 255]);
    }
    vertices
}

fn word(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend(value.to_le_bytes());
}

fn array(bytes: &mut Vec<u8>, value: &[u8]) {
    word(bytes, value.len() as u32);
    bytes.extend(value);
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}
