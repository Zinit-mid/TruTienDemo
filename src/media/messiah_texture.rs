use super::{bc::BlockFormat, check_size};
use anyhow::{bail, ensure, Context, Result};
use image::RgbaImage;

const HEADER_SIZE: usize = 40;
const MIP_HEADER_SIZE: usize = 16;
const BLOCK_HEADER_SIZE: usize = 8;
const TRAILER_SIZE: usize = 16;

enum Pixels {
    Rgba,
    Luminance,
    Alpha,
    Blocks(BlockFormat),
}

impl Pixels {
    fn from_id(id: u8) -> Result<Self> {
        Ok(match id {
            3 => Self::Rgba,
            11 => Self::Luminance,
            13 => Self::Alpha,
            18 => Self::Blocks(BlockFormat::Bc1),
            19 => Self::Blocks(BlockFormat::Bc2),
            20 => Self::Blocks(BlockFormat::Bc3),
            21 => Self::Blocks(BlockFormat::Bc4),
            22 => Self::Blocks(BlockFormat::Bc5),
            25 => Self::Blocks(BlockFormat::Bc7),
            _ => bail!("Định dạng pixel Messiah #{id} chưa hỗ trợ"),
        })
    }

    fn length(&self, width: u32, height: u32) -> usize {
        let pixels = width as usize * height as usize;
        match self {
            Self::Rgba => pixels * 4,
            Self::Luminance | Self::Alpha => pixels,
            Self::Blocks(format) => format.length(width, height),
        }
    }

    fn image(self, bytes: Vec<u8>, width: u32, height: u32) -> Result<RgbaImage> {
        if matches!(self, Self::Rgba) {
            return RgbaImage::from_raw(width, height, bytes)
                .context("Dữ liệu RGBA của Messiah không đủ");
        }
        let mut image = RgbaImage::new(width, height);
        match self {
            Self::Luminance => {
                for (pixel, level) in image.pixels_mut().zip(bytes) {
                    pixel.0 = [level, level, level, 255];
                }
            }
            Self::Alpha => {
                for (pixel, alpha) in image.pixels_mut().zip(bytes) {
                    pixel.0 = [0, 0, 0, alpha];
                }
            }
            Self::Blocks(format) => format.decode(&bytes, &mut image),
            Self::Rgba => unreachable!(),
        }
        Ok(image)
    }
}

pub(super) fn decode(data: &[u8]) -> Result<RgbaImage> {
    ensure!(
        super::is_messiah_texture(data) && data.len() >= HEADER_SIZE + TRAILER_SIZE,
        "Đầu tệp texture Messiah thiếu hoặc không hợp lệ"
    );
    let format = Pixels::from_id(data[5])?;
    let width = u16_at(data, 12);
    let height = u16_at(data, 14);
    check_size(width, height)?;
    let mip_count = u32::from(data[6]);
    ensure!(
        (1..=width.max(height).ilog2() + 1).contains(&mip_count),
        "Số cấp mipmap Messiah không hợp lệ"
    );

    let mut body = &data[HEADER_SIZE..data.len() - TRAILER_SIZE];
    let mut largest = None;
    let mut previous = 0;
    let mut saw_encrypted = false;
    for _ in 0..mip_count {
        if body.is_empty() {
            break;
        }
        ensure!(
            body.len() >= MIP_HEADER_SIZE,
            "Đầu mipmap Messiah bị cắt ngắn"
        );
        let length = u32_at(body, 0) as usize;
        ensure!(
            length >= MIP_HEADER_SIZE + BLOCK_HEADER_SIZE && length <= body.len(),
            "Độ dài mipmap Messiah không hợp lệ"
        );
        let (w, h) = (u16_at(body, 4), u16_at(body, 6));
        let area = w * h;
        ensure!(
            w > 0 && h > 0 && w <= width && h <= height && area > previous,
            "Kích thước hoặc thứ tự mipmap Messiah không hợp lệ"
        );
        ensure!(
            u16_at(body, 8) == 1,
            "Chỉ hỗ trợ texture Messiah 2D một lớp"
        );
        previous = area;
        let raw_size = u32_at(body, 12) as usize;
        let block = &body[MIP_HEADER_SIZE..length];
        body = &body[length..];
        if raw_size == 0 {
            continue;
        }
        ensure!(
            raw_size == format.length(w, h),
            "Độ dài dữ liệu pixel của mipmap Messiah không khớp"
        );
        match &block[..4] {
            b"ZSTD" => largest = Some((w, h, raw_size, block)),
            b"EZST" => saw_encrypted = true,
            _ => bail!("Kiểu dữ liệu mipmap Messiah chưa hỗ trợ"),
        }
    }
    ensure!(
        body.is_empty(),
        "Danh sách mipmap Messiah vượt số cấp khai báo"
    );
    let (w, h, size, block) = largest.context(if saw_encrypted {
        "Texture Messiah cần giải mã EZST. Có thể xuất nguyên bản"
    } else {
        "Texture Messiah thiếu pixel cục bộ. Có thể xuất nguyên bản"
    })?;
    format.image(crate::messiah_zstd::decode(block, size)?, w, h)
}

fn u16_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from(u16::from_le_bytes(
        bytes[offset..offset + 2].try_into().unwrap(),
    ))
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
