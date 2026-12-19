use super::{bc::BlockFormat, check_size};
use anyhow::{bail, ensure, Context, Result};
use image::{Rgba, RgbaImage};

pub(super) const MAGIC: &[u8] = b"\xabKTX 11\xbb\r\n\x1a\n";

pub(super) fn decode(data: &[u8]) -> Result<RgbaImage> {
    ensure!(
        data.len() >= 68 && data.starts_with(MAGIC),
        "Header KTX không hợp lệ"
    );
    let word =
        |offset: usize| -> u32 { u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) };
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
    if word(60) != 0 {
        apply_orientation(&mut image, &data[64..offset])?;
    }
    Ok(image)
}

fn apply_orientation(image: &mut RgbaImage, mut data: &[u8]) -> Result<()> {
    let mut found = false;
    while !data.is_empty() {
        let length =
            u32::from_le_bytes(data.get(..4).context("Thiếu metadata KTX")?.try_into()?) as usize;
        data = &data[4..];
        let entry = data.get(..length).context("Metadata KTX bị cắt")?;
        let split = entry
            .iter()
            .position(|&b| b == 0)
            .context("Thiếu tên metadata KTX")?;
        if &entry[..split] == b"KTXorientation" {
            ensure!(!found, "Metadata hướng KTX trùng lặp");
            found = true;
            let value = &entry[split + 1..];
            let value = value.strip_suffix(&[0]).unwrap_or(value);
            let text = std::str::from_utf8(value).context("Hướng texture KTX không hợp lệ")?;
            let mut flip_x = None;
            let mut flip_y = None;
            for part in text.split(',') {
                match part {
                    "S=r" => flip_x = Some(false),
                    "S=l" => flip_x = Some(true),
                    "T=d" => flip_y = Some(false),
                    "T=u" => flip_y = Some(true),
                    "R=i" | "R=o" => {}
                    _ => bail!("Hướng texture KTX không hợp lệ"),
                }
            }
            ensure!(
                flip_x.is_some() && flip_y.is_some(),
                "Hướng texture KTX không hợp lệ"
            );
            if flip_x == Some(true) {
                image::imageops::flip_horizontal_in_place(image);
            }
            if flip_y == Some(true) {
                image::imageops::flip_vertical_in_place(image);
            }
        }
        let padded = length
            .checked_next_multiple_of(4)
            .context("Metadata KTX vượt giới hạn")?;
        data = data.get(padded..).context("Đệm metadata KTX bị cắt")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(format: u32, kind: u32, internal: u32, data: &[u8]) -> Vec<u8> {
        fixture_sized(2, 1, format, kind, internal, &[], data)
    }

    fn fixture_sized(
        width: u32,
        height: u32,
        format: u32,
        kind: u32,
        internal: u32,
        metadata: &[u8],
        data: &[u8],
    ) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        for value in [
            0x04030201,
            kind,
            1,
            format,
            internal,
            0x1908,
            width,
            height,
            0,
            0,
            1,
            1,
            metadata.len() as u32,
        ] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(metadata);
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes
    }

    fn kv_entry(key: &[u8], value: &[u8]) -> Vec<u8> {
        let mut entry = Vec::new();
        entry.extend_from_slice(key);
        entry.push(0);
        entry.extend_from_slice(value);
        entry.push(0);
        let mut out = (entry.len() as u32).to_le_bytes().to_vec();
        out.extend(entry);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        out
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

    #[test]
    fn ktx_applies_orientation_metadata() -> Result<()> {
        // 2x2 RGBA: top row [1, 2], bottom row [3, 4]
        let pixels = [
            1, 0, 0, 255, 2, 0, 0, 255, // row 0
            3, 0, 0, 255, 4, 0, 0, 255, // row 1
        ];
        let meta = kv_entry(b"KTXorientation", b"S=l,T=u");
        let ktx = fixture_sized(2, 2, 0x1908, 0x1401, 0x8058, &meta, &pixels);
        let decoded = decode(&ktx)?;
        assert_eq!(decoded.get_pixel(0, 0).0[0], 4);
        assert_eq!(decoded.get_pixel(1, 0).0[0], 3);
        assert_eq!(decoded.get_pixel(0, 1).0[0], 2);
        assert_eq!(decoded.get_pixel(1, 1).0[0], 1);

        let bad_meta = kv_entry(b"KTXorientation", b"invalid");
        let bad = fixture_sized(2, 2, 0x1908, 0x1401, 0x8058, &bad_meta, &pixels);
        assert!(decode(&bad).is_err());
        Ok(())
    }
}
