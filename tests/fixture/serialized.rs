pub fn pack(version: u32, big: bool, tree: bool, objects: &[(i32, i64, &[u8])]) -> Vec<u8> {
    pack_with_revision(version, "2022.3.20f1", big, tree, objects)
}

pub fn pack_with_revision(
    version: u32,
    revision: &str,
    big: bool,
    tree: bool,
    objects: &[(i32, i64, &[u8])],
) -> Vec<u8> {
    let mut metadata = revision.as_bytes().to_vec();
    metadata.push(0);
    field(&mut metadata, 19i32.to_le_bytes(), big);
    metadata.push(u8::from(tree));
    field(&mut metadata, (objects.len() as i32).to_le_bytes(), big);
    for &(class_id, _, _) in objects {
        field(&mut metadata, class_id.to_le_bytes(), big);
        metadata.push(0);
        field(&mut metadata, (-1i16).to_le_bytes(), big);
        if class_id == 114 {
            metadata.extend([0; 16]);
        }
        metadata.extend([0; 16]);
        if tree {
            let strings = b"Object\0Base\0";
            field(&mut metadata, 1u32.to_le_bytes(), big);
            field(&mut metadata, (strings.len() as u32).to_le_bytes(), big);
            field(&mut metadata, 1u16.to_le_bytes(), big);
            metadata.extend([0; 2]);
            for value in [0, 7, u32::MAX, 0, 0] {
                field(&mut metadata, value.to_le_bytes(), big);
            }
            if version >= 19 {
                metadata.extend([0; 8]);
            }
            metadata.extend(strings);
            if version >= 21 {
                field(&mut metadata, 1u32.to_le_bytes(), big);
                field(&mut metadata, 0u32.to_le_bytes(), big);
            }
        }
    }

    field(&mut metadata, (objects.len() as i32).to_le_bytes(), big);
    let mut payload = Vec::new();
    for (index, &(_, path_id, bytes)) in objects.iter().enumerate() {
        metadata.resize(metadata.len().next_multiple_of(4), 0);
        field(&mut metadata, path_id.to_le_bytes(), big);
        if version >= 22 {
            field(&mut metadata, (payload.len() as i64).to_le_bytes(), big);
        } else {
            field(&mut metadata, (payload.len() as u32).to_le_bytes(), big);
        }
        field(&mut metadata, (bytes.len() as u32).to_le_bytes(), big);
        field(&mut metadata, (index as i32).to_le_bytes(), big);
        payload.extend(bytes);
        payload.resize(payload.len().next_multiple_of(8), 0);
    }
    metadata.resize(metadata.len() + if version >= 20 { 13 } else { 9 }, 0);

    let header_size: usize = if version >= 22 { 48 } else { 20 };
    let data_at = (header_size + metadata.len()).next_multiple_of(16);
    let file_size = data_at + payload.len();
    let mut result = Vec::new();
    let sizes = if version >= 22 {
        [0, 0, version, 0]
    } else {
        [
            metadata.len() as u32,
            file_size as u32,
            version,
            data_at as u32,
        ]
    };
    for value in sizes {
        result.extend(value.to_be_bytes());
    }
    result.extend([u8::from(big), 0, 0, 0]);
    if version >= 22 {
        result.extend((metadata.len() as u32).to_be_bytes());
        result.extend((file_size as u64).to_be_bytes());
        result.extend((data_at as u64).to_be_bytes());
        result.extend([0; 8]);
    }
    result.extend(metadata);
    result.resize(data_at, 0);
    result.extend(payload);
    result
}

fn field<const N: usize>(target: &mut Vec<u8>, mut bytes: [u8; N], big: bool) {
    if big {
        bytes.reverse();
    }
    target.extend(bytes);
}
