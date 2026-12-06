use super::{bc::BlockFormat, check_size};
use anyhow::{bail, ensure, Context, Result};
use image::{Rgba, RgbaImage};

pub(super) const MAGIC: &[u8] = b"\xabKTX 11\xbb\r\n\x1a\n";

pub(super) fn decode(data: &[u8]) -> Result<RgbaImage> {
    ensure!(
        data.len() >= 68 && data.starts_with(MAGIC),
        "Header KTX không hợp lệ"
    );
    let word = |offset: usize| -> u32 {
        u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
    };
    ensure!(word(12) == 0x04030201, "Chưa hỗ trợ KTX big-endian");
    let (width, height) = (word(36), word(40));
    check_size(width, height)?;
    ensure!(
        word(44) == 0 && word(48) == 0 && word(52) == 1,
        "Chỉ hỗ trợ texture KTX 2D đơn"
    );
    let offset = 64usize
        .checked_add(word(60) as usize)
        .context("Offset KTX vượt giới hạn")?;
    let start = offset.checked_add(4).context("Offset KTX vượt giới hạn")?;
    let size = u32::from_le_bytes(
        data.get(offset..start)
            .context("Thiếu kích thước mipmap KTX")?
            .try_into()?,
    ) as usize;
    let end = start.checked_add(size).context("Mip KTX vượt giới hạn")?;
    let pixels = data.get(start..end).context("Thiếu dữ liệu mipmap KTX")?;
    let mut image = RgbaImage::new(width, height);
    match (word(16), word(20), word(24), word(28)) {
        (0x1401, 1, format @ (0x1907 | 0x1908), _) => {
            let channels = if format == 0x1907 { 3 } else { 4 };
            let stride = (width as usize * channels).next_multiple_of(4);
            ensure!(
                pixels.len() == stride * height as usize,
                "Kích thước RGB/RGBA KTX không hợp lệ"
            );
            for (row, output) in pixels.chunks_exact(stride).zip(image.rows_mut()) {
                for (p, out) in row.chunks_exact(channels).zip(output) {
                    *out = Rgba([p[0], p[1], p[2], *p.get(3).unwrap_or(&255)]);
                }
            }
        }
        (0, 1, 0, internal) => {
            let format = match internal {
                0x83f1 | 0x8c4d => BlockFormat::Bc1,
                0x83f2 | 0x8c4e => BlockFormat::Bc2,
                0x83f3 | 0x8c4f => BlockFormat::Bc3,
                0x8dbb => BlockFormat::Bc4,
                0x8dbd => BlockFormat::Bc5,
                0x8e8c | 0x8e8d => BlockFormat::Bc7,
                _ => bail!("Chưa hỗ trợ codec KTX {internal:#x}"),
            };
            ensure!(
                pixels.len() == format.length(width, height),
                "Kích thước khối KTX không hợp lệ"
            );
            format.decode(pixels, &mut image);
        }
        _ => bail!("Chưa hỗ trợ kiểu pixel KTX"),
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(format: u32, kind: u32, internal: u32, data: &[u8]) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        for value in [
            0x04030201, kind, 1, format, internal, 0x1908, 2, 1, 0, 0, 1, 1, 0,
        ] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes
    }

    #[test]
    fn ktx_reads_rgba_rgb_padding_and_bc1() -> Result<()> {
        let rgba = fixture(0x1908, 0x1401, 0x8058, &[1, 2, 3, 128, 4, 5, 6, 255]);
        assert_eq!(decode(&rgba)?.into_raw(), [1, 2, 3, 128, 4, 5, 6, 255]);
        let rgb = fixture(0x1907, 0x1401, 0x8051, &[1, 2, 3, 4, 5, 6, 0, 0]);
        assert_eq!(decode(&rgb)?.into_raw(), [1, 2, 3, 255, 4, 5, 6, 255]);
        let bc = fixture(0, 0, 0x83f1, &[0, 0xf8, 0, 0, 0, 0, 0, 0]);
        assert_eq!(decode(&bc)?.into_raw(), [255, 0, 0, 255, 255, 0, 0, 255]);
        assert!(decode(&rgba[..rgba.len() - 1]).is_err());
        let mut bad = rgba;
        bad[44] = 1;
        assert!(decode(&bad).is_err());
        Ok(())
    }
}
