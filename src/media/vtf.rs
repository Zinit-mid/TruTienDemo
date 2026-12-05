use super::{bc::BlockFormat, check_size};
use anyhow::{bail, ensure, Context, Result};
use image::{Rgba, RgbaImage};

#[derive(Clone, Copy)]
enum Encoding {
    Rgba,
    Bgra,
    Rgb,
    Bgr,
    Abgr,
    Argb,
    Bgrx,
    Intensity,
    IntensityAlpha,
    Alpha,
    Blocks(BlockFormat),
}

impl Encoding {
    fn length(self, width: u32, height: u32) -> usize {
        match self {
            Self::Blocks(block) => block.length(width, height),
            Self::Rgb | Self::Bgr => (width * height * 3) as usize,
            Self::Rgba | Self::Bgra | Self::Abgr | Self::Argb | Self::Bgrx => {
                (width * height * 4) as usize
            }
            Self::Intensity | Self::Alpha => (width * height) as usize,
            Self::IntensityAlpha => (width * height * 2) as usize,
        }
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    ensure!(
        bytes.len() >= 64 && bytes.starts_with(b"VTF\0"),
        "Header VTF không hợp lệ"
    );
    let major = u32_at(bytes, 4);
    let version = u32_at(bytes, 8);
    ensure!(
        major == 7 && version <= 5,
        "VTF {major}.{version} chưa được hỗ trợ"
    );
    let header = u32_at(bytes, 12) as usize;
    let minimum = match version {
        0 | 1 => 64,
        2 => 65,
        _ => 80,
    };
    ensure!(
        (minimum..=bytes.len()).contains(&header),
        "Kích thước header VTF không hợp lệ"
    );
    let width = u32::from(u16_at(bytes, 16));
    let height = u32::from(u16_at(bytes, 18));
    check_size(width, height)?;
    let flags = u32_at(bytes, 20);
    let frames = usize::from(u16_at(bytes, 24));
    let depth = if version >= 2 { u16_at(bytes, 63) } else { 1 };
    ensure!(
        flags & 0x4000 == 0 && depth == 1,
        "Chưa hỗ trợ cubemap hoặc texture khối VTF"
    );
    ensure!(frames > 0, "VTF thiếu khung hình");
    let encoding = match u32_at(bytes, 52) {
        0 => Encoding::Rgba,
        1 => Encoding::Abgr,
        2 => Encoding::Rgb,
        3 => Encoding::Bgr,
        5 => Encoding::Intensity,
        6 => Encoding::IntensityAlpha,
        8 => Encoding::Alpha,
        11 => Encoding::Argb,
        12 => Encoding::Bgra,
        16 => Encoding::Bgrx,
        13 | 20 => Encoding::Blocks(BlockFormat::Bc1),
        14 => Encoding::Blocks(BlockFormat::Bc2),
        15 => Encoding::Blocks(BlockFormat::Bc3),
        number => bail!("Kiểu pixel VTF {number} chưa được hỗ trợ"),
    };
    let levels = u32::from(bytes[56]);
    ensure!(
        (1..=width.max(height).ilog2() + 1).contains(&levels),
        "Số mipmap VTF không hợp lệ"
    );
    let section = if version < 3 {
        let low_width = u32::from(bytes[61]);
        let low_height = u32::from(bytes[62]);
        let thumbnail = if low_width != 0 || low_height != 0 {
            ensure!(
                low_width != 0 && low_height != 0 && u32_at(bytes, 57) == 13,
                "Ảnh thu nhỏ VTF không hợp lệ"
            );
            BlockFormat::Bc1.length(low_width, low_height)
        } else {
            0
        };
        bytes
            .get(header + thumbnail..)
            .context("VTF thiếu ảnh lớn")?
    } else {
        high_resolution(bytes, header)?
    };
    let mip_skip = (1..levels).try_fold(0usize, |sum, shift| {
        let size = encoding.length((width >> shift).max(1), (height >> shift).max(1));
        size.checked_mul(frames)
            .and_then(|size| sum.checked_add(size))
            .context("Dữ liệu VTF vượt giới hạn")
    })?;
    let length = encoding.length(width, height);
    let required = length
        .checked_mul(frames)
        .and_then(|length| mip_skip.checked_add(length))
        .context("Dữ liệu VTF vượt giới hạn")?;
    ensure!(required <= section.len(), "Dữ liệu ảnh VTF kết thúc sớm");
    let data = &section[mip_skip..mip_skip + length];
    let mut image = RgbaImage::new(width, height);
    match encoding {
        Encoding::Blocks(block) => block.decode(data, &mut image),
        encoding => {
            let channels = encoding.length(1, 1);
            for (pixel, source) in image.pixels_mut().zip(data.chunks_exact(channels)) {
                *pixel = Rgba(match encoding {
                    Encoding::Rgba => [source[0], source[1], source[2], source[3]],
                    Encoding::Bgra => [source[2], source[1], source[0], source[3]],
                    Encoding::Abgr => [source[3], source[2], source[1], source[0]],
                    Encoding::Argb => [source[1], source[2], source[3], source[0]],
                    Encoding::Bgrx | Encoding::Bgr => [source[2], source[1], source[0], 255],
                    Encoding::Rgb => [source[0], source[1], source[2], 255],
                    Encoding::Intensity => [source[0], source[0], source[0], 255],
                    Encoding::IntensityAlpha => [source[0], source[0], source[0], source[1]],
                    Encoding::Alpha => [255, 255, 255, source[0]],
                    Encoding::Blocks(_) => unreachable!(),
                });
            }
        }
    }
    Ok(image)
}

fn high_resolution(bytes: &[u8], header: usize) -> Result<&[u8]> {
    let count = u32_at(bytes, 68) as usize;
    ensure!(
        (1..=32).contains(&count) && 80 + count * 8 <= header,
        "Bảng tài nguyên VTF không hợp lệ"
    );
    let resources = &bytes[80..80 + count * 8];
    let mut image = None;
    let mut offsets = Vec::new();
    for entry in resources.as_chunks::<8>().0 {
        if entry[3] & 2 != 0 {
            continue;
        }
        let offset = u32_at(entry, 4) as usize;
        ensure!(
            (header..=bytes.len()).contains(&offset),
            "Tài nguyên VTF nằm ngoài tệp"
        );
        offsets.push(offset);
        if entry[..3] == [0x30, 0, 0] {
            ensure!(image.replace(offset).is_none(), "VTF có nhiều vùng ảnh lớn");
        }
    }
    let start = image.context("VTF thiếu tài nguyên ảnh lớn")?;
    let end = offsets
        .into_iter()
        .filter(|&offset| offset > start)
        .min()
        .unwrap_or(bytes.len());
    Ok(&bytes[start..end])
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
