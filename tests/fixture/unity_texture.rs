pub struct Texture<'a> {
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub mips: u32,
    pub wrap_uv: [u32; 2],
    pub pixels: &'a [u8],
    pub stream: Option<(&'a str, u64, u32)>,
}

pub fn pack(modern: bool, texture: Texture<'_>) -> Vec<u8> {
    let mut dst = Vec::new();
    field(&mut dst, b"BangMau");
    number(&mut dst, 4);
    dst.extend([0; 4]);
    for value in [
        texture.width,
        texture.height,
        texture
            .stream
            .map_or(texture.pixels.len() as u32, |stream| stream.2),
        0,
        texture.format,
        texture.mips,
    ] {
        number(&mut dst, value);
    }
    dst.extend([1, 0, 0, 0]);
    if modern {
        field(&mut dst, b"FixtureGroup");
        dst.extend([0; 4]);
    }
    let [u, v] = texture.wrap_uv;
    for value in [0, 1, 2, 1, 1, 0, u, v, 1, 0, 1] {
        number(&mut dst, value);
    }
    field(&mut dst, b"");
    field(&mut dst, texture.pixels);
    let (name, offset, size) = texture.stream.unwrap_or(("", 0, 0));
    dst.extend(offset.to_le_bytes());
    number(&mut dst, size);
    field(&mut dst, name.as_bytes());
    dst
}

fn number(dst: &mut Vec<u8>, value: u32) {
    dst.extend(value.to_le_bytes());
}

fn field(dst: &mut Vec<u8>, bytes: &[u8]) {
    number(dst, bytes.len() as u32);
    dst.extend(bytes);
    dst.resize(dst.len().next_multiple_of(4), 0);
}
