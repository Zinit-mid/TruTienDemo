pub fn index(records: &[(u64, u32, u32, u32)], padded: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(3u32.to_le_bytes());
    bytes.extend((records.len() as u32).to_le_bytes());
    if padded {
        bytes.extend([0; 16]);
    }
    for &(id, offset, size, flags) in records {
        if padded {
            bytes.extend(flags.to_le_bytes());
        }
        bytes.extend(id.to_le_bytes());
        bytes.extend(offset.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        if !padded {
            bytes.extend(flags.to_le_bytes());
        }
    }
    bytes
}
