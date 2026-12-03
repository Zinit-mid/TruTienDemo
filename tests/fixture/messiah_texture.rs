pub struct Mip<'a> {
    pub width: u16,
    pub height: u16,
    pub pixels: &'a [u8],
    pub encrypted: bool,
}

pub fn pack(format: u8, width: u16, height: u16, mips: &[Mip<'_>]) -> Vec<u8> {
    let mut bytes = vec![0; 40];
    bytes[..4].copy_from_slice(b"\x02\x02\x02\x01");
    bytes[5] = format;
    bytes[6] = mips.len() as u8;
    bytes[12..14].copy_from_slice(&width.to_le_bytes());
    bytes[14..16].copy_from_slice(&height.to_le_bytes());
    for mip in mips {
        assert!(mip.pixels.len() <= 255);
        let raw_size = mip.pixels.len() as u32;
        let zstd_size = 9 + raw_size;
        bytes.extend((24 + zstd_size).to_le_bytes());
        for value in [mip.width, mip.height, 1, 0] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(raw_size.to_le_bytes());
        bytes.extend(if mip.encrypted { b"EZST" } else { b"ZSTD" });
        bytes.extend(raw_size.to_le_bytes());
        bytes.extend([0x28, 0xb5, 0x2f, 0xfd, 0x20, raw_size as u8]);
        bytes.extend(&((raw_size << 3) | 1).to_le_bytes()[..3]);
        bytes.extend(mip.pixels);
    }
    bytes.extend([0; 16]);
    bytes
}

/// Two BC1 blocks for the 5×3 sample. The blocks are red and green.
pub const BC1_BLOCKS: [u8; 16] = [0, 0xf8, 0, 0, 0, 0, 0, 0, 0xe0, 7, 0, 0, 0, 0, 0, 0];
