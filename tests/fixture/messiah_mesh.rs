pub fn pack(indices_first: bool, indices: [u16; 6], subgrid_size: usize) -> Vec<u8> {
    let mut bytes = b".MESSIAH\x08\0\0\0".to_vec();
    bytes.extend(2u16.to_le_bytes()); // Identifier
    bytes.extend(2u16.to_le_bytes()); // Subgrid count
    bytes.extend(6u32.to_le_bytes()); // Vertex count
    bytes.extend(6u32.to_le_bytes()); // Index count
    for descriptor in ["P3F_C4B_N4B_T2F", "None", "None", "None"] {
        bytes.extend((descriptor.len() as u16).to_le_bytes());
        bytes.extend(descriptor.as_bytes());
    }
    for value in [-2.1f32, -1.1, -0.1, 2.1, 1.1, 0.1] {
        bytes.extend(value.to_le_bytes());
    }
    for start in [0u32, 3] {
        bytes.resize(bytes.len() + subgrid_size.saturating_sub(16), 0xa1);
        for value in [start, 3, start, 3] {
            bytes.extend(value.to_le_bytes());
        }
    }
    let mut vertices = Vec::new();
    for (position, uv) in [
        ([-2.0f32, -1.0, 0.0], [0.0f32, 1.0]),
        ([-0.2, -1.0, 0.0], [1.0, 1.0]),
        ([-1.0, 1.0, 0.0], [0.5, 0.0]),
        ([0.2, -1.0, 0.0], [0.0, 1.0]),
        ([2.0, -1.0, 0.0], [1.0, 1.0]),
        ([1.0, 1.0, 0.0], [0.5, 0.0]),
    ] {
        for value in position {
            vertices.extend(value.to_le_bytes());
        }
        vertices.extend(if position[0] < 0.0 {
            [230, 65, 45, 255]
        } else {
            [55, 170, 230, 255]
        });
        vertices.extend([128, 128, 255, 255]);
        for value in uv {
            vertices.extend(value.to_le_bytes());
        }
    }
    let indices: Vec<_> = indices.into_iter().flat_map(u16::to_le_bytes).collect();
    if indices_first {
        bytes.extend(&indices);
    }
    bytes.extend(vertices);
    if !indices_first {
        bytes.extend(&indices);
    }
    bytes.extend([0; 52]);
    bytes
}
