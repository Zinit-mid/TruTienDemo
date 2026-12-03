use super::{bc::BlockFormat, check_size, READ_LIMIT};
use crate::{catalog::Asset, source};
use anyhow::{anyhow, bail, ensure, Context, Result};
use image::RgbaImage;

#[derive(Clone, Copy)]
enum Pixels {
    Alpha,
    Red,
    Rgb,
    Rgba,
    Argb,
    Bgra,
    Rgb565,
    Block(BlockFormat),
}

impl Pixels {
    fn parse(format: u32) -> Result<Self> {
        Ok(match format {
            1 => Self::Alpha,
            3 => Self::Rgb,
            4 => Self::Rgba,
            5 => Self::Argb,
            7 => Self::Rgb565,
            10 => Self::Block(BlockFormat::Bc1),
            12 => Self::Block(BlockFormat::Bc3),
            14 => Self::Bgra,
            25 => Self::Block(BlockFormat::Bc7),
            26 => Self::Block(BlockFormat::Bc4),
            27 => Self::Block(BlockFormat::Bc5),
            63 => Self::Red,
            other => bail!("TextureFormat Unity #{other} chưa hỗ trợ. Có thể xuất nguyên bản"),
        })
    }

    fn stride(self) -> usize {
        match self {
            Self::Alpha | Self::Red => 1,
            Self::Rgb565 => 2,
            Self::Rgb => 3,
            Self::Rgba | Self::Argb | Self::Bgra => 4,
            Self::Block(_) => unreachable!("block sizes are handled separately"),
        }
    }

    fn length(self, width: u32, height: u32) -> usize {
        match self {
            Self::Block(format) => format.length(width, height),
            _ => width as usize * height as usize * self.stride(),
        }
    }

    fn decode(self, bytes: &[u8], width: u32, height: u32) -> RgbaImage {
        let mut image = RgbaImage::new(width, height);
        if let Self::Block(format) = self {
            format.decode(bytes, &mut image);
        } else {
            for (raw, pixel) in bytes.chunks_exact(self.stride()).zip(image.pixels_mut()) {
                pixel.0 = match self {
                    Self::Alpha => [0, 0, 0, raw[0]],
                    Self::Red => [raw[0], 0, 0, 255],
                    Self::Rgb => [raw[0], raw[1], raw[2], 255],
                    Self::Rgba => [raw[0], raw[1], raw[2], raw[3]],
                    Self::Argb => [raw[1], raw[2], raw[3], raw[0]],
                    Self::Bgra => [raw[2], raw[1], raw[0], raw[3]],
                    Self::Rgb565 => {
                        let packed = u16::from_le_bytes([raw[0], raw[1]]);
                        let r = (packed >> 11) as u8;
                        let g = ((packed >> 5) & 63) as u8;
                        let b = (packed & 31) as u8;
                        [
                            (r << 3) | (r >> 2),
                            (g << 2) | (g >> 4),
                            (b << 3) | (b >> 2),
                            255,
                        ]
                    }
                    Self::Block(_) => unreachable!("block formats are handled separately"),
                };
            }
        }
        image::imageops::flip_vertical_in_place(&mut image);
        image
    }
}

pub(super) fn decode(asset: &Asset, bytes: &[u8]) -> Result<(RgbaImage, [u32; 2])> {
    let revision = source::unity_desktop_revision(asset)?;
    let mut parts = revision.split('.');
    let year = parts.next().and_then(|field| field.parse::<u32>().ok());
    let minor = parts.next().and_then(|field| field.parse::<u32>().ok());
    let version = year
        .zip(minor)
        .filter(|version| (2020, 3) <= *version && *version <= (2022, 3))
        .with_context(|| {
            format!("Texture2D Unity {revision} chưa hỗ trợ. Có thể xuất nguyên bản")
        })?;

    let mut reader = Reader { bytes, offset: 0 };
    reader.field(4096)?; // m_Name
    reader.take(8)?; // Fallback format and aligned flags
    let width = reader.u32()?;
    let height = reader.u32()?;
    check_size(width, height)?;
    let _complete_size = reader.u32()?;
    ensure!(
        reader.u32()? == 0,
        "Texture2D đã loại mipmap cấp cao, chưa hỗ trợ"
    );
    let format = Pixels::parse(reader.u32()?)?;
    let mip_count = reader.u32()?;
    ensure!(
        (1..=width.max(height).ilog2() + 1).contains(&mip_count),
        "Số mipmap Texture2D không hợp lệ"
    );
    reader.take(4)?; // Readability, preprocessing and mip flags
    if version >= (2022, 2) {
        reader.field(4096)?; // m_MipmapLimitGroupName
        reader.take(4)?; // Aligned m_StreamingMipmaps
    }
    reader.take(4)?; // m_StreamingMipmapsPriority
    ensure!(
        reader.u32()? == 1 && reader.u32()? == 2,
        "Chỉ hỗ trợ Texture2D một ảnh"
    );
    reader.take(12)?; // Filter mode, anisotropy and mip bias
    let wrap_uv = [reader.u32()?, reader.u32()?];
    reader.take(12)?; // Wrap W, lightmap format and color space
    ensure!(
        reader.field(64 * 1024)?.is_empty(),
        "Texture2D có platform blob chưa hỗ trợ"
    );

    let inline = reader.field(READ_LIMIT as usize)?;
    let streamed;
    let payload = if inline.is_empty() {
        let offset = u64::from_le_bytes(reader.take(8)?.try_into()?);
        let size = u64::from(reader.u32()?);
        let path = std::str::from_utf8(reader.field(4096)?)?;
        ensure!(!path.is_empty() && size != 0, "Texture2D thiếu dữ liệu ảnh");
        streamed = source::unity_resource_stream(asset, path, offset, size, READ_LIMIT)?;
        streamed.as_slice()
    } else {
        inline
    };
    let required: usize = (0..mip_count)
        .map(|level| format.length((width >> level).max(1), (height >> level).max(1)))
        .sum();
    ensure!(
        payload.len() >= required,
        "Dữ liệu ảnh hoặc mipmap Texture2D bị cắt ngắn"
    );
    let pixels = format.decode(&payload[..format.length(width, height)], width, height);
    Ok((pixels, wrap_uv))
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let data = self
            .bytes
            .get(self.offset..)
            .and_then(|rest| rest.get(..length))
            .ok_or_else(|| anyhow!("Cấu trúc Texture2D bị cắt ngắn"))?;
        self.offset += length;
        Ok(data)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn field(&mut self, limit: usize) -> Result<&'a [u8]> {
        let length = self.u32()? as usize;
        ensure!(length <= limit, "Trường Texture2D vượt giới hạn đọc");
        let value = self.take(length)?;
        self.take((4 - self.offset % 4) % 4)?;
        Ok(value)
    }
}
