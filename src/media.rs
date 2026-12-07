use crate::{
    catalog::{Asset, Group, Origin},
    source,
};
use anyhow::{bail, ensure, Context, Result};
use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::{BufWriter, Cursor, Seek, Write};
use std::ops::Range;

pub(crate) mod atlas;
pub mod audio;
pub(crate) use audio::{godot_audio_format, is_ogg_opus};
mod bc;
mod ctex;
pub(crate) mod image_edit;
pub use image_edit::{ColorKey, ImageEdit};
mod ktx;
mod ktx2;
mod messiah_texture;
mod pcx;
mod qoi;
mod spr;
pub(crate) use pcx::is_pcx;
pub(crate) use spr::summary as spr_summary;
mod unity_texture;
mod vtf;

pub(crate) const MAX_IMAGE_AREA: u64 = 32 * 1024 * 1024;
pub(crate) const MAX_IMAGE_SIDE: u32 = 8192;
pub(crate) const READ_LIMIT: u64 = 128 * 1024 * 1024;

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
    } else if asset.format == "PCX" || is_pcx(&data) {
        pcx::decode(&data)
    } else if data.starts_with(ktx::MAGIC) {
        ktx::decode(&data)
    } else if data.starts_with(ktx2::MAGIC) {
        ktx2::decode(&data)
    } else if data.starts_with(b"qoif") {
        qoi::decode(&data)
    } else if data.starts_with(b"SPR\0") {
        spr::decode(&data)
    } else if data.starts_with(b"VTF\0") {
        vtf::decode(&data)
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

pub(crate) fn check_size(width: u32, height: u32) -> Result<()> {
    ensure!(
        (1..=MAX_IMAGE_SIDE).contains(&width) && (1..=MAX_IMAGE_SIDE).contains(&height),
        "Kích thước ảnh phải từ 1 đến 8192 pixel mỗi chiều"
    );
    ensure!(
        u64::from(width) * u64::from(height) <= MAX_IMAGE_AREA,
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
    Wav,
}

impl Format {
    pub const ALL: [Self; 8] = [
        Self::Original,
        Self::Auto,
        Self::Png,
        Self::Webp,
        Self::Jpeg,
        Self::Tga,
        Self::Glb,
        Self::Wav,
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
            Self::Wav => "WAV",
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
            Self::Wav => Some("wav"),
        }
    }

    pub fn encode(self, pixels: RgbaImage, output: impl Write + Seek) -> Result<()> {
        let format = match self {
            Self::Original | Self::Auto | Self::Glb | Self::Wav => {
                bail!("Cần chọn định dạng ảnh đầu ra")
            }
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
    pub order: SpriteOrder,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpriteOrder {
    #[default]
    Forward,
    Reverse,
    PingPong,
}

pub struct SpriteSequence {
    range: Range<u32>,
    order: SpriteOrder,
    count: u32,
}

impl SpriteSequence {
    pub fn frame_count(&self) -> u32 {
        self.count
    }

    fn source_index(&self, step: u32) -> u32 {
        match self.order {
            SpriteOrder::Forward => self.range.start + step,
            SpriteOrder::Reverse => self.range.end - 1 - step,
            SpriteOrder::PingPong => {
                let last = self.range.end - self.range.start - 1;
                self.range.start
                    + if step <= last {
                        step
                    } else {
                        last - (step - last)
                    }
            }
        }
    }

    pub fn indices(&self) -> impl ExactSizeIterator<Item = u32> + '_ {
        (0..self.count).map(|step| self.source_index(step))
    }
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

    pub fn sequence(&self, count: u32) -> Result<SpriteSequence> {
        let range = self.frame_range(count)?;
        let length = range.end - range.start;
        let count = if self.order == SpriteOrder::PingPong && length > 1 {
            let return_frames = length - if self.play_once { 1 } else { 2 };
            length
                .checked_add(return_frames)
                .context("Đoạn khung quá dài")?
        } else {
            length
        };
        Ok(SpriteSequence {
            range,
            order: self.order,
            count,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NamedSpriteClip {
    pub clip: SpriteClip,
    pub fps: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpriteSetup {
    pub grid: Grid,
    pub padding: GridPadding,
    pub clip: SpriteClip,
    pub animations: Vec<NamedSpriteClip>,
}

pub struct SpriteClipEdit {
    index: usize,
    previous: NamedSpriteClip,
}

impl SpriteClipEdit {
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn cancel(self, setup: &mut SpriteSetup) {
        setup.clip = self.previous.clip;
        setup.grid.fps = self.previous.fps;
    }
}

impl SpriteSetup {
    pub fn start_animation_edit(&mut self, index: usize) -> Option<SpriteClipEdit> {
        let saved = self.animations.get(index)?;
        let previous = NamedSpriteClip {
            clip: std::mem::replace(&mut self.clip, saved.clip.clone()),
            fps: std::mem::replace(&mut self.grid.fps, saved.fps),
        };
        Some(SpriteClipEdit { index, previous })
    }

    pub fn checked_animation_name(&self, editing: Option<&SpriteClipEdit>) -> Result<&str> {
        let name = self.clip.name.trim();
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "Nhập tên chuyển động hợp lệ"
        );
        ensure!(
            !self.animations.iter().enumerate().any(|(index, saved)| {
                editing.is_none_or(|edit| edit.index != index) && saved.clip.name.trim() == name
            }),
            "Tên chuyển động đã có trong bộ"
        );
        Ok(name)
    }

    pub fn save_animation(&mut self, editing: Option<&SpriteClipEdit>) -> Result<()> {
        let name = self.checked_animation_name(editing)?.to_owned();
        let mut clip = self.clip.clone();
        clip.name = name;
        let saved = NamedSpriteClip {
            clip,
            fps: self.grid.fps,
        };
        if let Some(edit) = editing {
            let previous = self
                .animations
                .get_mut(edit.index)
                .context("Không tìm thấy chuyển động cần sửa")?;
            *previous = saved;
        } else {
            self.animations.push(saved);
            self.clip.name.clear();
        }
        Ok(())
    }

    pub(crate) fn validate(&self, [width, height]: [u32; 2]) -> Result<()> {
        let count = self.grid.layout(width, height, self.padding)?.frame_count();
        self.clip.frame_range(count)?;
        for saved in &self.animations {
            saved
                .clip
                .frame_range(count)
                .with_context(|| format!("Đoạn khung của chuyển động {}", saved.clip.name))?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Frame {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Margins outside the grid and gaps between adjacent cells, in source pixels.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridPadding {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
    pub gap_x: u32,
    pub gap_y: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GridLayout {
    columns: u32,
    count: u32,
    cell_width: u32,
    cell_height: u32,
    padding: GridPadding,
}

impl GridLayout {
    pub fn frame_count(self) -> u32 {
        self.count
    }

    pub fn frame(self, index: u32) -> Option<Frame> {
        (index < self.count).then(|| self.rect(index))
    }

    /// Returns the row-major frame index for a pixel inside a cell, excluding padding.
    pub fn frame_at(self, x: u32, y: u32) -> Option<u32> {
        let column = sprite_axis_index(
            x,
            self.padding.left,
            self.cell_width,
            self.padding.gap_x,
            self.columns,
        )?;
        let row = sprite_axis_index(
            y,
            self.padding.top,
            self.cell_height,
            self.padding.gap_y,
            self.count / self.columns,
        )?;
        Some(row * self.columns + column)
    }

    fn rect(self, index: u32) -> Frame {
        let column = index % self.columns;
        let row = index / self.columns;
        Frame {
            x: self.padding.left + column * self.cell_width + column * self.padding.gap_x,
            y: self.padding.top + row * self.cell_height + row * self.padding.gap_y,
            width: self.cell_width,
            height: self.cell_height,
        }
    }
}

fn sprite_axis_index(pixel: u32, start: u32, cell: u32, gap: u32, count: u32) -> Option<u32> {
    let relative = u64::from(pixel.checked_sub(start)?);
    let stride = u64::from(cell) + u64::from(gap);
    let index = relative / stride;
    (index < u64::from(count) && relative % stride < u64::from(cell)).then_some(index as u32)
}

impl Grid {
    pub fn frames(self, width: u32, height: u32) -> Result<Vec<Frame>> {
        self.frames_with_padding(width, height, GridPadding::default())
    }

    pub fn frames_with_padding(
        self,
        width: u32,
        height: u32,
        padding: GridPadding,
    ) -> Result<Vec<Frame>> {
        let layout = self.layout(width, height, padding)?;
        Ok((0..layout.frame_count())
            .map(|index| layout.rect(index))
            .collect())
    }

    pub fn frame_count(self, width: u32, height: u32) -> Result<u32> {
        Ok(self
            .layout(width, height, GridPadding::default())?
            .frame_count())
    }

    pub fn layout(self, width: u32, height: u32, padding: GridPadding) -> Result<GridLayout> {
        ensure!(
            self.columns > 0 && self.rows > 0 && (1..=120).contains(&self.fps),
            "Số hàng, cột hoặc FPS không hợp lệ"
        );
        let count = u64::from(self.columns) * u64::from(self.rows);
        ensure!(count <= 65_536, "Một sheet được hỗ trợ tối đa 65.536 khung");
        let cell_width = sprite_cell_size(
            width,
            self.columns,
            padding.left,
            padding.right,
            padding.gap_x,
        )
        .context("Chiều ngang của lưới sprite")?;
        let cell_height = sprite_cell_size(
            height,
            self.rows,
            padding.top,
            padding.bottom,
            padding.gap_y,
        )
        .context("Chiều dọc của lưới sprite")?;
        Ok(GridLayout {
            columns: self.columns,
            count: count as u32,
            cell_width,
            cell_height,
            padding,
        })
    }
}

fn sprite_cell_size(length: u32, cells: u32, before: u32, after: u32, gap: u32) -> Result<u32> {
    let skipped = u64::from(before) + u64::from(after) + u64::from(cells - 1) * u64::from(gap);
    let remaining = u64::from(length)
        .checked_sub(skipped)
        .context("Viền và khoảng cách vượt kích thước ảnh")? as u32;
    ensure!(
        remaining >= cells && remaining.is_multiple_of(cells),
        "Phần ảnh sau khi trừ viền và khoảng cách phải chia đều cho lưới"
    );
    Ok(remaining / cells)
}

pub fn frame_image(source: &RgbaImage, frame: Frame) -> RgbaImage {
    image::imageops::crop_imm(source, frame.x, frame.y, frame.width, frame.height).to_image()
}
