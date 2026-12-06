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
        9 | 16 => {
            let channels = if word(12) == 9 { 1 } else { 2 };
            ensure!(
                pixels.len() == width as usize * height as usize * channels,
                "Kích thước pixel KTX2 không hợp lệ"
            );
            for (p, out) in pixels.chunks_exact(channels).zip(image.pixels_mut()) {
                *out = Rgba([p[0], *p.get(1).unwrap_or(&0), 0, 255]);
            }
        }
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
                131..=134 => BlockFormat::Bc1,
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
            if matches!(codec, 131 | 132) {
                for pixel in image.pixels_mut() {
                    pixel[3] = 255;
                }
            }
        }
    }
    let metadata_start = word(56) as usize;
    let metadata_size = word(60) as usize;
    if metadata_size != 0 {
        let metadata_end = metadata_start
            .checked_add(metadata_size)
            .context("Metadata KTX2 vượt giới hạn")?;
        ensure!(
            metadata_start >= index_end && metadata_end <= start,
            "Vị trí metadata KTX2 không hợp lệ"
        );
        apply_orientation(&mut image, &data[metadata_start..metadata_end])?;
    }
    Ok(image)
}

fn apply_orientation(image: &mut RgbaImage, mut data: &[u8]) -> Result<()> {
    let mut found = false;
    while !data.is_empty() {
        let length =
            u32::from_le_bytes(data.get(..4).context("Thiếu metadata KTX2")?.try_into()?) as usize;
        data = &data[4..];
        let entry = data.get(..length).context("Metadata KTX2 bị cắt")?;
        let split = entry
            .iter()
            .position(|&b| b == 0)
            .context("Thiếu tên metadata KTX2")?;
        if &entry[..split] == b"KTXorientation" {
            ensure!(!found, "Metadata hướng KTX2 trùng lặp");
            found = true;
            let value = &entry[split + 1..];
            let value = value.strip_suffix(&[0]).unwrap_or(value);
            ensure!(
                matches!(value, b"rd" | b"ru" | b"ld" | b"lu"),
                "Hướng texture KTX2 không hợp lệ"
            );
            if value[0] == b'l' {
                image::imageops::flip_horizontal_in_place(image);
            }
            if value[1] == b'u' {
                image::imageops::flip_vertical_in_place(image);
            }
        }
        let padded = length
            .checked_add(3)
            .context("Metadata KTX2 vượt giới hạn")?
            & !3;
        data = data.get(padded..).context("Thiếu đệm metadata KTX2")?;
    }
    Ok(())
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
    fn ktx2_orientation_and_channels() -> Result<()> {
        let mut bytes = fixture(16, &[1, 2, 3, 4]);
        let entry = b"KTXorientation\0ld\0";
        let mut metadata = (entry.len() as u32).to_le_bytes().to_vec();
        metadata.extend(entry);
        metadata.resize(metadata.len().next_multiple_of(4), 0);
        let start = 104 + metadata.len();
        bytes[56..60].copy_from_slice(&104u32.to_le_bytes());
        bytes[60..64].copy_from_slice(&(metadata.len() as u32).to_le_bytes());
        bytes[80..88].copy_from_slice(&(start as u64).to_le_bytes());
        bytes.splice(104..104, metadata);
        assert_eq!(decode(&bytes)?.into_raw(), [3, 4, 0, 255, 1, 2, 0, 255]);
        assert_eq!(
            decode(&fixture(9, &[7, 8]))?.into_raw(),
            [7, 0, 0, 255, 8, 0, 0, 255]
        );
        bytes[60] = 255;
        assert!(decode(&bytes).is_err());
        Ok(())
    }

    #[test]
    fn ktx2_bc1_rgb_is_opaque() -> Result<()> {
        // BC1 with color0 <= color1 and selector 3 for every pixel.
        let block = [0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
        for codec in [131, 132] {
            assert_eq!(
                decode(&fixture(codec, &block))?.into_raw(),
                [0, 0, 0, 255, 0, 0, 0, 255]
            );
        }
        assert_eq!(
            decode(&fixture(133, &block))?.into_raw(),
            [0, 0, 0, 0, 0, 0, 0, 0]
        );
        Ok(())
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
