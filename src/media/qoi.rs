use super::check_size;
use anyhow::{ensure, Context, Result};
use image::{Rgba, RgbaImage};

const END: &[u8; 8] = b"\0\0\0\0\0\0\0\x01";

fn hash(pixel: [u8; 4]) -> usize {
    let [r, g, b, a] = pixel.map(usize::from);
    (r * 3 + g * 5 + b * 7 + a * 11) % 64
}

pub(super) fn decode(data: &[u8]) -> Result<RgbaImage> {
    ensure!(
        data.len() >= 22 && data.starts_with(b"qoif") && data.ends_with(END),
        "Đầu hoặc đuôi QOI không hợp lệ"
    );
    let width = u32::from_be_bytes(data[4..8].try_into()?);
    let height = u32::from_be_bytes(data[8..12].try_into()?);
    check_size(width, height)?;
    ensure!(
        matches!(data[12], 3 | 4) && data[13] <= 1,
        "Thông số kênh màu QOI không hợp lệ"
    );
    let mut chunks = data[14..data.len() - 8].iter().copied();
    let mut index = [[0u8; 4]; 64];
    let mut pixel = [0, 0, 0, 255];
    let mut run = 0;
    let mut image = RgbaImage::new(width, height);
    for out in image.pixels_mut() {
        if run > 0 {
            run -= 1;
        } else {
            let tag = chunks.next().context("Thiếu dữ liệu điểm ảnh QOI")?;
            match tag {
                0xfe => {
                    for channel in &mut pixel[..3] {
                        *channel = chunks.next().context("Thiếu RGB QOI")?;
                    }
                }
                0xff => {
                    for channel in &mut pixel {
                        *channel = chunks.next().context("Thiếu RGBA QOI")?;
                    }
                }
                _ => match tag >> 6 {
                    0 => pixel = index[usize::from(tag & 63)],
                    1 => {
                        pixel[0] = pixel[0].wrapping_add(((tag >> 4) & 3).wrapping_sub(2));
                        pixel[1] = pixel[1].wrapping_add(((tag >> 2) & 3).wrapping_sub(2));
                        pixel[2] = pixel[2].wrapping_add((tag & 3).wrapping_sub(2));
                    }
                    2 => {
                        let delta = chunks.next().context("Thiếu LUMA QOI")?;
                        let dg = (tag & 63).wrapping_sub(32);
                        pixel[0] =
                            pixel[0].wrapping_add(dg.wrapping_add((delta >> 4).wrapping_sub(8)));
                        pixel[1] = pixel[1].wrapping_add(dg);
                        pixel[2] =
                            pixel[2].wrapping_add(dg.wrapping_add((delta & 15).wrapping_sub(8)));
                    }
                    _ => run = tag & 63,
                },
            }
        }
        index[hash(pixel)] = pixel;
        *out = Rgba(pixel);
    }
    ensure!(
        run == 0 && chunks.next().is_none(),
        "Dữ liệu QOI vượt số điểm ảnh khai báo"
    );
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(width: u32, chunks: &[u8]) -> Vec<u8> {
        let mut data = b"qoif".to_vec();
        data.extend(width.to_be_bytes());
        data.extend(1u32.to_be_bytes());
        data.extend([4, 0]);
        data.extend(chunks);
        data.extend(END);
        data
    }

    #[test]
    fn decodes_all_qoi_chunk_types_and_preserves_alpha() -> Result<()> {
        let pixel = [10, 20, 30, 128];
        let chunks = [
            0xff,
            10,
            20,
            30,
            128,
            0xc1,
            0xfe,
            1,
            2,
            3,
            0x79,
            0xa1,
            0x79,
            hash(pixel) as u8,
        ];
        let image = decode(&fixture(7, &chunks))?;
        assert_eq!(
            image.into_raw(),
            [
                pixel,
                pixel,
                pixel,
                [1, 2, 3, 128],
                [2, 2, 2, 128],
                [2, 3, 4, 128],
                pixel,
            ]
            .concat()
        );
        assert!(decode(&fixture(1, &[0xc1])).is_err());
        assert!(decode(&fixture(1, &[0xff, 1, 2])).is_err());
        assert!(decode(&fixture(9000, &[0xc0])).is_err());
        assert!(decode(&fixture(1, &[0xc0, 0xc0])).is_err());
        Ok(())
    }
}
