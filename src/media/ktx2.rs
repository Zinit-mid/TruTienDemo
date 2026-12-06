use super::{bc::BlockFormat, check_size};
use anyhow::{bail, ensure, Context, Result};
use image::{Rgba, RgbaImage};

pub(super) const MAGIC: &[u8] = b"\xabKTX 20\xbb\r\n\x1a\n";

pub(super) fn decode(data: &[u8]) -> Result<RgbaImage> {
    ensure!(
        data.len() >= 104 && data.starts_with(MAGIC),
        "Header KTX2 không hợp lệ"
    );
    let word =
        |offset: usize| -> u32 { u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) };
    let wide =
        |offset: usize| -> u64 { u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap()) };
    let (width, height) = (word(20), word(24));
    check_size(width, height)?;
    ensure!(
        word(28) == 0 && word(32) == 0 && word(36) == 1,
        "Chỉ hỗ trợ texture KTX2 2D đơn"
    );
    let compression = word(44);
    ensure!(
        matches!(compression, 0 | 2),
        "Chưa hỗ trợ supercompression KTX2"
    );
    let levels = word(40).max(1) as usize;
    let index_end = levels
        .checked_mul(24)
        .and_then(|n| n.checked_add(80))
        .context("Chỉ mục KTX2 vượt giới hạn")?;
    let start = usize::try_from(wide(80))?;
    let size = usize::try_from(wide(88))?;
    ensure!(
        start >= index_end && (compression != 0 || wide(88) == wide(96)),
        "Chỉ mục mipmap KTX2 không hợp lệ"
    );
    let end = start.checked_add(size).context("Mip KTX2 vượt giới hạn")?;
    let stored = data.get(start..end).context("Thiếu dữ liệu mipmap KTX2")?;
    let expected = usize::try_from(wide(96))?;
    ensure!(expected <= 128 * 1024 * 1024, "Mip KTX2 vượt giới hạn");
    let mut decoded = Vec::new();
    let pixels = if compression == 2 {
        crate::zstd_frame::decode_with(stored, expected, 128 * 1024 * 1024, |chunk| {
            decoded.extend_from_slice(chunk);
        })?;
        decoded.as_slice()
    } else {
        stored
    };
    let mut image = RgbaImage::new(width, height);
    match word(12) {
        format @ (23 | 29 | 30 | 36 | 37 | 43 | 44 | 50) => {
            let channels = if format <= 36 { 3 } else { 4 };
            let bgr = matches!(format, 30 | 36 | 44 | 50);
            ensure!(
                pixels.len() == width as usize * height as usize * channels,
                "Kích thước pixel KTX2 không hợp lệ"
            );
            for (p, out) in pixels.chunks_exact(channels).zip(image.pixels_mut()) {
                let (r, b) = if bgr { (p[2], p[0]) } else { (p[0], p[2]) };
                *out = Rgba([r, p[1], b, *p.get(3).unwrap_or(&255)]);
            }
        }
        codec => {
            let format = match codec {
                133 | 134 => BlockFormat::Bc1,
                135 | 136 => BlockFormat::Bc2,
                137 | 138 => BlockFormat::Bc3,
                139 => BlockFormat::Bc4,
                141 => BlockFormat::Bc5,
                145 | 146 => BlockFormat::Bc7,
                _ => bail!("Chưa hỗ trợ codec KTX2 {codec}"),
            };
            ensure!(
                pixels.len() == format.length(width, height),
                "Kích thước khối KTX2 không hợp lệ"
            );
            format.decode(pixels, &mut image);
        }
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(format: u32, pixels: &[u8]) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        for value in [format, 1, 2, 1, 0, 0, 1, 1, 0, 0, 0, 0, 0] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend([0; 16]);
        for value in [104, pixels.len() as u64, pixels.len() as u64] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(pixels);
        bytes
    }

    #[test]
    fn ktx2_zstd_mip() -> Result<()> {
        let rgba = [1, 2, 3, 128, 4, 5, 6, 255];
        let mut frame = vec![0x28, 0xb5, 0x2f, 0xfd, 0x20, 8, 0x41, 0, 0];
        frame.extend(rgba);
        let mut bytes = fixture(37, &frame);
        bytes[44] = 2;
        bytes[96..104].copy_from_slice(&8u64.to_le_bytes());
        assert_eq!(decode(&bytes)?.into_raw(), rgba);
        bytes[96] = 9;
        assert!(decode(&bytes).is_err());
        Ok(())
    }

    #[test]
    fn ktx2_reads_pixels_and_checks_index() -> Result<()> {
        let rgba = fixture(37, &[1, 2, 3, 128, 4, 5, 6, 255]);
        assert_eq!(decode(&rgba)?.into_raw(), [1, 2, 3, 128, 4, 5, 6, 255]);
        let bgr = fixture(30, &[3, 2, 1, 6, 5, 4]);
        assert_eq!(decode(&bgr)?.into_raw(), [1, 2, 3, 255, 4, 5, 6, 255]);
        let bc = fixture(133, &[0, 0xf8, 0, 0, 0, 0, 0, 0]);
        assert_eq!(decode(&bc)?.into_raw(), [255, 0, 0, 255, 255, 0, 0, 255]);
        assert!(decode(&rgba[..rgba.len() - 1]).is_err());
        let mut bad = rgba;
        bad[44] = 1;
        assert!(decode(&bad).is_err());
        bad[44] = 0;
        bad[80] = 80;
        assert!(decode(&bad).is_err());
        Ok(())
    }
}
