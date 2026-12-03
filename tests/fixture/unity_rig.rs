pub fn renderer(mesh: i64, bones: &[(i32, i64)]) -> Vec<u8> {
    renderer_with_materials(mesh, bones, &[(0, 0)])
}

pub fn renderer_with_materials(
    mesh: i64,
    bones: &[(i32, i64)],
    materials: &[(i32, i64)],
) -> Vec<u8> {
    let mut bytes = Vec::new();
    pointer(&mut bytes, 0, 500); // GameObject
    bytes.extend([0; 56]); // Renderer prefix through lightmap offsets
    word(&mut bytes, materials.len() as u32);
    for &(file, id) in materials {
        pointer(&mut bytes, file, id);
    }
    bytes.extend([0; 56]); // Batching, probes, sorting and skin flags
    pointer(&mut bytes, 0, mesh);
    word(&mut bytes, bones.len() as u32);
    for &(file, id) in bones {
        pointer(&mut bytes, file, id);
    }
    word(&mut bytes, 0); // Blend shape weights
    pointer(&mut bytes, 0, 601); // Root Bone
    bytes.extend([0; 28]); // AABB and dirty flag
    bytes
}

pub fn transform(object: i64, parent: i64, children: &[i64]) -> Vec<u8> {
    positioned(object, parent, children, [0.; 3])
}

pub fn positioned(object: i64, parent: i64, children: &[i64], position: [f32; 3]) -> Vec<u8> {
    let mut bytes = Vec::new();
    pointer(&mut bytes, 0, object);
    for value in [0f32, 0., 0., 1.]
        .into_iter()
        .chain(position)
        .chain([1.; 3])
    {
        bytes.extend(value.to_le_bytes());
    }
    word(&mut bytes, children.len() as u32);
    for &child in children {
        pointer(&mut bytes, 0, child);
    }
    pointer(&mut bytes, 0, parent);
    bytes
}

pub fn game_object(name: &str, transform: i64) -> Vec<u8> {
    let mut bytes = Vec::new();
    word(&mut bytes, 1);
    pointer(&mut bytes, 0, transform);
    word(&mut bytes, 0); // Layer
    word(&mut bytes, name.len() as u32);
    bytes.extend(name.as_bytes());
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes.extend([0, 0, 1]); // Tag and active
    bytes
}

fn word(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend(value.to_le_bytes());
}

fn pointer(bytes: &mut Vec<u8>, file: i32, id: i64) {
    bytes.extend(file.to_le_bytes());
    bytes.extend(id.to_le_bytes());
}

pub fn material(
    name: &str,
    slot: &str,
    texture: (i32, i64),
    tint: [f32; 4],
    uv: [f32; 4],
) -> Vec<u8> {
    let mut bytes = Vec::new();
    let string = |bytes: &mut Vec<u8>, value: &str| {
        word(bytes, value.len() as u32);
        bytes.extend(value.as_bytes());
        bytes.resize(bytes.len().next_multiple_of(4), 0);
    };
    string(&mut bytes, name);
    pointer(&mut bytes, 0, 0);
    word(&mut bytes, 1);
    string(&mut bytes, "FIXTURE_COLOR");
    bytes.extend([0; 24]); // Invalid keywords, lightmap, flags, queue, tags and passes
    word(&mut bytes, 1);
    string(&mut bytes, slot);
    pointer(&mut bytes, texture.0, texture.1);
    for value in uv {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([0; 8]); // Ints and floats
    word(&mut bytes, 1);
    string(
        &mut bytes,
        if slot == "_BaseMap" {
            "_BaseColor"
        } else {
            "_Color"
        },
    );
    for value in tint {
        bytes.extend(value.to_le_bytes());
    }
    word(&mut bytes, 0); // Texture stacks
    bytes
}
