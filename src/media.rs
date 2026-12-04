use crate::{
    catalog::{Asset, Group, Origin},
    source,
};
use anyhow::{bail, ensure, Context, Result};
use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::{BufWriter, Cursor, Seek, Write};
use std::ops::Range;

mod bc;
mod ctex;
mod messiah_texture;
mod unity_texture;

const READ_LIMIT: u64 = 128 * 1024 * 1024;

pub fn is_previewable_image(asset: &Asset) -> bool {
    asset.group == Group::Image
        && match &asset.origin {
            Origin::UnityObject(object) => object.class_id == 28,
            _ => true,
        }
}

pub(crate) fn is_messiah_texture(head: &[u8]) -> bool {
    head.len() >= 40 && head.starts_with(b"\x02\x02\x02\x01")
}

pub fn decode(asset: &Asset) -> Result<RgbaImage> {
    if matches!(&asset.origin, Origin::UnityObject(_)) {
        return decode_unity_texture(asset).map(|(pixels, _)| pixels);
    }
    let data = source::bytes(asset, READ_LIMIT)?;
    if asset.format == "CTEX" || data.starts_with(b"GST2") {
        ctex::decode(&data)
    } else if is_messiah_texture(&data) {
        messiah_texture::decode(&data)
    } else {
        decode_raster(&data, (asset.format == "TGA").then_some(ImageFormat::Tga))
    }
}

pub(crate) fn decode_unity_texture(asset: &Asset) -> Result<(RgbaImage, [u32; 2])> {
    ensure!(
        matches!(&asset.origin, Origin::UnityObject(object) if object.class_id == 28),
        "Chưa hỗ trợ xem ảnh từ loại đối tượng Unity này"
    );
    let data = source::bytes(asset, READ_LIMIT)?;
    unity_texture::decode(asset, &data)
        .context("Không giải mã được Texture2D Unity. Có thể xuất nguyên bản")
}

fn decode_raster(data: &[u8], format: Option<ImageFormat>) -> Result<RgbaImage> {
    let reader = || -> Result<_> {
        let cursor = Cursor::new(data);
        let mut reader = if let Some(format) = format {
            ImageReader::with_format(cursor, format)
        } else {
            ImageReader::new(cursor).with_guessed_format()?
        };
        let mut limits = Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(192 * 1024 * 1024);
        reader.limits(limits);
        Ok(reader)
    };
    let (width, height) = reader()?.into_dimensions()?;
    check_size(width, height)?;
    Ok(reader()?
        .decode()
        .context("Không đọc được ảnh")?
        .into_rgba8())
}

fn check_size(width: u32, height: u32) -> Result<()> {
    ensure!(
        (1..=8192).contains(&width) && (1..=8192).contains(&height),
        "Kích thước ảnh phải từ 1 đến 8192 pixel mỗi chiều"
    );
    ensure!(
        u64::from(width) * u64::from(height) <= 32 * 1024 * 1024,
        "Ảnh vượt giới hạn 32 megapixel"
    );
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Format {
    Original,
    Auto,
    Png,
    Webp,
    Jpeg,
    Tga,
    Glb,
}

impl Format {
    pub const ALL: [Self; 7] = [
        Self::Original,
        Self::Auto,
        Self::Png,
        Self::Webp,
        Self::Jpeg,
        Self::Tga,
        Self::Glb,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Nguyên bản",
            Self::Auto => "Tự động",
            Self::Png => "PNG",
            Self::Webp => "WEBP",
            Self::Jpeg => "JPEG",
            Self::Tga => "TGA",
            Self::Glb => "GLB",
        }
    }

    pub fn extension(self) -> Option<&'static str> {
        match self {
            Self::Original | Self::Auto => None,
            Self::Png => Some("png"),
            Self::Webp => Some("webp"),
            Self::Jpeg => Some("jpg"),
            Self::Tga => Some("tga"),
            Self::Glb => Some("glb"),
        }
    }

    pub fn encode(self, pixels: RgbaImage, output: impl Write + Seek) -> Result<()> {
        let format = match self {
            Self::Original | Self::Auto | Self::Glb => bail!("Cần chọn định dạng ảnh đầu ra"),
            Self::Png => ImageFormat::Png,
            Self::Webp => ImageFormat::WebP,
            Self::Jpeg => ImageFormat::Jpeg,
            Self::Tga => ImageFormat::Tga,
        };
        let image = if self == Self::Jpeg {
            let mut rgb = image::RgbImage::new(pixels.width(), pixels.height());
            for (dest, source) in rgb.pixels_mut().zip(pixels.pixels()) {
                let alpha = u16::from(source[3]);
                for channel in 0..3 {
                    dest[channel] =
                        ((u16::from(source[channel]) * alpha + 255 * (255 - alpha) + 127) / 255)
                            as u8;
                }
            }
            DynamicImage::ImageRgb8(rgb)
        } else {
            DynamicImage::ImageRgba8(pixels)
        };
        let mut output = BufWriter::new(output);
        image.write_to(&mut output, format)?;
        output.flush()?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Grid {
    pub columns: u32,
    pub rows: u32,
    pub fps: u32,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            columns: 4,
            rows: 1,
            fps: 10,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpriteClip {
    pub name: String,
    /// Optional inclusive frame numbers starting at 1, in row-major order.
    pub frames: Option<[u32; 2]>,
    pub play_once: bool,
    pub godot: bool,
}

impl SpriteClip {
    pub fn frame_range(&self, count: u32) -> Result<Range<u32>> {
        let [first, last] = self.frames.unwrap_or([1, count]);
        ensure!(
            first > 0 && first <= last && last <= count,
            "Chọn đoạn khung hợp lệ từ 1 đến {count}"
        );
        Ok(first - 1..last)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NamedSpriteClip {
    pub clip: SpriteClip,
    pub fps: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Frame {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Grid {
    pub fn frames(self, width: u32, height: u32) -> Result<Vec<Frame>> {
        let count = self.frame_count(width, height)?;
        let cell_w = width / self.columns;
        let cell_h = height / self.rows;
        let mut frames = Vec::with_capacity(count as usize);
        for y in 0..self.rows {
            for x in 0..self.columns {
                frames.push(Frame {
                    x: x * cell_w,
                    y: y * cell_h,
                    width: cell_w,
                    height: cell_h,
                });
            }
        }
        Ok(frames)
    }

    pub fn frame_count(self, width: u32, height: u32) -> Result<u32> {
        ensure!(
            self.columns > 0 && self.rows > 0 && (1..=120).contains(&self.fps),
            "Số hàng, cột hoặc FPS không hợp lệ"
        );
        ensure!(
            self.columns <= width
                && self.rows <= height
                && width.is_multiple_of(self.columns)
                && height.is_multiple_of(self.rows),
            "Kích thước ảnh phải chia hết cho số hàng và cột"
        );
        let count = u64::from(self.columns) * u64::from(self.rows);
        ensure!(count <= 65_536, "Một sheet được hỗ trợ tối đa 65.536 khung");
        Ok(count as u32)
    }
}

pub fn frame_image(source: &RgbaImage, frame: Frame) -> RgbaImage {
    image::imageops::crop_imm(source, frame.x, frame.y, frame.width, frame.height).to_image()
}
