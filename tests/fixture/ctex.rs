pub fn wrap(codec: u32, pixel_format: u32, width: u16, height: u16, levels: &[&[u8]]) -> Vec<u8> {
    let mut data = b"GST2".to_vec();
    let flags = if levels.len() > 1 { 1 << 23 } else { 0 };
    for value in [
        1,
        u32::from(width),
        u32::from(height),
        flags,
        u32::MAX,
        0,
        0,
        0,
        codec,
    ] {
        data.extend(value.to_le_bytes());
    }
    data.extend(width.to_le_bytes());
    data.extend(height.to_le_bytes());
    data.extend((levels.len() as u32 - 1).to_le_bytes());
    data.extend(pixel_format.to_le_bytes());
    for level in levels {
        if codec != 0 {
            let marker = if codec == 1 { b"PNG ".as_slice() } else { &[] };
            data.extend(((level.len() + marker.len()) as u32).to_le_bytes());
            data.extend_from_slice(marker);
        }
        data.extend_from_slice(level);
    }
    data
}
