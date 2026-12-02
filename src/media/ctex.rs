use super::{check_size, decode_raster};
use anyhow::{anyhow, bail, ensure, Result};
use image::{ImageFormat, RgbaImage};

const HEADER_SIZE: usize = 52;

pub(super) fn decode(data: &[u8]) -> Result<RgbaImage> {
    ensure!(
        data.starts_with(b"GST2") && data.len() >= HEADER_SIZE,
        "Header CTEX bị thiếu hoặc không hợp lệ"
    );
    let get_u32 = |offset| u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap());
    let version = get_u32(4);
    ensure!(version <= 1, "CTEX phiên bản {version} chưa hỗ trợ");

    // Godot stores the display size in the container and the actual pixel grid in the image header.
    let width = u32::from(u16::from_le_bytes([data[40], data[41]]));
    let height = u32::from(u16::from_le_bytes([data[42], data[43]]));
    check_size(width, height)?;
    let mipmaps = get_u32(44);
    ensure!(
        mipmaps <= width.max(height).ilog2(),
        "Số cấp mipmap CTEX không hợp lệ"
    );

    let payload = &data[HEADER_SIZE..];
    match get_u32(36) {
        0 => decode_pixels(payload, width, height, mipmaps, get_u32(48)),
        1 => decode_encoded(payload, width, height, mipmaps, ImageFormat::Png),
        2 => decode_encoded(payload, width, height, mipmaps, ImageFormat::WebP),
        3 => bail!("CTEX dùng Basis Universal. Có thể xuất nguyên tệp"),
        other => bail!("Cách lưu CTEX #{other} chưa hỗ trợ. Có thể xuất nguyên tệp"),
    }
}

fn decode_encoded(
    mut data: &[u8],
    width: u32,
    height: u32,
    mipmaps: u32,
    format: ImageFormat,
) -> Result<RgbaImage> {
    let mut first = &[][..];
    for level in 0..=mipmaps {
        let length = u32::from_le_bytes(
            data.get(..4)
                .ok_or_else(|| anyhow!("Thiếu độ dài mipmap CTEX"))?
                .try_into()?,
        ) as usize;
        let bytes = data
            .get(4..)
            .and_then(|rest| rest.get(..length))
            .filter(|bytes| !bytes.is_empty())
            .ok_or_else(|| anyhow!("Ảnh hoặc mipmap CTEX bị cắt ngắn"))?;
        if level == 0 {
            first = bytes;
        }
        data = &data[4 + length..];
    }
    // Godot adds a four-byte marker to its embedded PNG before the PNG signature.
    let first = if format == ImageFormat::Png {
        first.strip_prefix(b"PNG ").unwrap_or(first)
    } else {
        first
    };
    let image = decode_raster(first, Some(format))?;
    ensure!(
        image.dimensions() == (width, height),
        "Kích thước ảnh nhúng khác header CTEX"
    );
    Ok(image)
}

#[derive(Clone, Copy)]
enum Pixels {
    Raw(usize),
    Bc(usize),
}

impl Pixels {
    fn from_format(format: u32) -> Result<Self> {
        Ok(match format {
            0 | 2 => Self::Raw(1),
            1 | 3 => Self::Raw(2),
            4 => Self::Raw(3),
            5 => Self::Raw(4),
            17 | 20 => Self::Bc(8),
            18 | 19 | 21 | 22 => Self::Bc(16),
            other => bail!("CTEX Image::Format #{other} chưa hỗ trợ. Có thể xuất nguyên tệp"),
        })
    }

    fn length(self, width: u32, height: u32) -> usize {
        match self {
            Self::Raw(bytes) => width as usize * height as usize * bytes,
            Self::Bc(bytes) => width.div_ceil(4) as usize * height.div_ceil(4) as usize * bytes,
        }
    }
}

fn decode_pixels(
    data: &[u8],
    width: u32,
    height: u32,
    mipmaps: u32,
    format: u32,
) -> Result<RgbaImage> {
    let layout = Pixels::from_format(format)?;
    let required: usize = (0..=mipmaps)
        .map(|level| layout.length((width >> level).max(1), (height >> level).max(1)))
        .sum();
    ensure!(
        data.len() >= required,
        "Dữ liệu điểm ảnh hoặc mipmap CTEX bị cắt ngắn"
    );

    let base = &data[..layout.length(width, height)];
    if format == 5 {
        return RgbaImage::from_vec(width, height, base.to_vec())
            .ok_or_else(|| anyhow!("Sai độ dài RGBA8 trong CTEX"));
    }
    let mut image = RgbaImage::new(width, height);
    match layout {
        Pixels::Raw(bytes) => {
            for (source, pixel) in base.chunks_exact(bytes).zip(image.pixels_mut()) {
                pixel.0 = match source {
                    [l] if format == 0 => [*l, *l, *l, 255],
                    [l, a] if format == 1 => [*l, *l, *l, *a],
                    [r] => [*r, 0, 0, 255],
                    [r, g] => [*r, *g, 0, 255],
                    [r, g, b] => [*r, *g, *b, 255],
                    _ => unreachable!("raw pixel size already validated"),
                };
            }
        }
        Pixels::Bc(bytes) => decode_blocks(base, bytes, format, &mut image),
    }
    Ok(image)
}

fn decode_blocks(data: &[u8], bytes: usize, format: u32, image: &mut RgbaImage) {
    let (width, height) = image.dimensions();
    let blocks_per_row = width.div_ceil(4) as usize;
    let mut block = [0; 64];
    for (index, encoded) in data.chunks_exact(bytes).enumerate() {
        let channels = match format {
            17 => {
                bcdec_rs::bc1(encoded, &mut block, 16);
                4
            }
            18 => {
                bcdec_rs::bc2(encoded, &mut block, 16);
                4
            }
            19 => {
                bcdec_rs::bc3(encoded, &mut block, 16);
                4
            }
            20 => {
                bcdec_rs::bc4(encoded, &mut block, 4, false);
                1
            }
            21 => {
                bcdec_rs::bc5(encoded, &mut block, 8, false);
                2
            }
            22 => {
                bcdec_rs::bc7(encoded, &mut block, 16);
                4
            }
            _ => unreachable!("block format already validated"),
        };
        let x = (index % blocks_per_row) as u32 * 4;
        let y = (index / blocks_per_row) as u32 * 4;
        for row in 0..(height - y).min(4) {
            for col in 0..(width - x).min(4) {
                let p = (row * 4 + col) as usize * channels;
                let color = match channels {
                    1 => [block[p], 0, 0, 255],
                    2 => [block[p], block[p + 1], 0, 255],
                    _ => [block[p], block[p + 1], block[p + 2], block[p + 3]],
                };
                image.put_pixel(x + col, y + row, image::Rgba(color));
            }
        }
    }
}
