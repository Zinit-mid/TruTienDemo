use super::{check_size, decode_raster, Grid, SpriteClip, SpriteSetup, READ_LIMIT};
use crate::source;
use anyhow::{ensure, Context, Result};
use image::{imageops, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const JSON_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Size {
    w: u32,
    h: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Rect {
    x: u32,
    y: u32,
    #[serde(flatten)]
    size: Size,
}

impl Rect {
    fn fits(self, outer: Size) -> bool {
        self.size.w > 0
            && self.size.h > 0
            && self
                .x
                .checked_add(self.size.w)
                .is_some_and(|end| end <= outer.w)
            && self
                .y
                .checked_add(self.size.h)
                .is_some_and(|end| end <= outer.h)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tile {
    frame: Rect,
    #[serde(default)]
    rotated: bool,
    #[serde(default)]
    trimmed: bool,
    sprite_source_size: Option<Rect>,
    source_size: Option<Size>,
    vertices: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct NamedTile {
    filename: String,
    #[serde(flatten)]
    tile: Tile,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Tiles {
    Array(Vec<NamedTile>),
    Hash(BTreeMap<String, Tile>),
}

#[derive(Deserialize)]
struct Meta {
    image: String,
    size: Option<Size>,
    #[serde(default, alias = "relatedMultiPacks")]
    related_multi_packs: Vec<String>,
}

#[derive(Deserialize)]
struct Document {
    frames: Tiles,
    meta: Meta,
}

#[derive(Serialize)]
pub(crate) struct FrameRecord {
    index: u32,
    name: String,
    packed: Rect,
    rotated: bool,
    original: Size,
    trimmed: Rect,
    output: Rect,
}

pub(crate) struct Normalized {
    pub image: RgbaImage,
    pub setup: SpriteSetup,
    pub frames: Vec<FrameRecord>,
}

impl Tile {
    fn rectangles(self, page: Size) -> Result<(Rect, Rect, Size)> {
        ensure!(self.vertices.is_none(), "Chưa hỗ trợ khung atlas đa giác");
        ensure!(
            !self.trimmed || (self.sprite_source_size.is_some() && self.source_size.is_some()),
            "Khung đã cắt viền cần spriteSourceSize và sourceSize"
        );
        let mut packed = self.frame;
        let logical = self
            .sprite_source_size
            .map(|rect| rect.size)
            .or(self.source_size);
        // Some exporters record logical dimensions for rotated cells.
        if self.rotated && logical == Some(packed.size) {
            std::mem::swap(&mut packed.size.w, &mut packed.size.h);
        }
        ensure!(packed.fits(page), "Khung nằm ngoài ảnh atlas");
        let mut visible = packed.size;
        if self.rotated {
            std::mem::swap(&mut visible.w, &mut visible.h);
        }
        let original = self.source_size.unwrap_or(visible);
        let trimmed = self.sprite_source_size.unwrap_or(Rect {
            x: 0,
            y: 0,
            size: visible,
        });
        ensure!(
            trimmed.size == visible && trimmed.fits(original),
            "Kích thước hoặc vị trí cắt viền không khớp"
        );
        Ok((packed, trimmed, original))
    }
}

pub(crate) fn normalize(
    metadata: &Path,
    check: impl Fn() -> Result<()>,
    mut progress: impl FnMut(u32, u32, &str),
) -> Result<Normalized> {
    check()?;
    let json_asset = source::inspect(metadata)?;
    let json = source::bytes(&json_asset, JSON_LIMIT)?;
    let document: Document = serde_json::from_slice(&json)
        .context("Cần atlas TexturePacker JSON Hash hoặc JSON Array có một ảnh PNG")?;
    let name = &document.meta.image;
    ensure!(
        !name.contains(['/', '\\', ':'])
            && Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png")),
        "meta.image phải là tên ảnh PNG ở cùng thư mục"
    );
    ensure!(
        document.meta.related_multi_packs.is_empty(),
        "Chưa hỗ trợ atlas nhiều trang"
    );
    let image_asset = source::inspect(&metadata.with_file_name(name))?;
    let png = source::bytes(&image_asset, READ_LIMIT)?;
    ensure!(
        png.starts_with(b"\x89PNG\r\n\x1a\n"),
        "Ảnh atlas phải là PNG"
    );
    let input = decode_raster(&png, Some(ImageFormat::Png))?;
    drop(png);
    let page = Size {
        w: input.width(),
        h: input.height(),
    };
    ensure!(
        document.meta.size.is_none_or(|size| size == page),
        "Kích thước ảnh không khớp meta.size"
    );

    let tiles: Vec<_> = match document.frames {
        Tiles::Array(entries) => entries
            .into_iter()
            .map(|entry| (entry.filename, entry.tile))
            .collect(),
        Tiles::Hash(entries) => entries.into_iter().collect(),
    };
    ensure!(
        (1..=65_536).contains(&tiles.len()),
        "Atlas cần có từ 1 đến 65.536 khung"
    );
    let count = tiles.len() as u32;
    let mut names = HashSet::new();
    let mut cell = Size { w: 0, h: 0 };
    let mut frames = Vec::with_capacity(tiles.len());
    for (index, (name, tile)) in tiles.into_iter().enumerate() {
        check()?;
        ensure!(
            !name.trim().is_empty() && !name.chars().any(char::is_control),
            "Tên khung atlas không hợp lệ"
        );
        ensure!(
            names.insert(name.clone()),
            "Tên khung atlas bị trùng: {name}"
        );
        let rotated = tile.rotated;
        let (packed, trimmed, original) = tile
            .rectangles(page)
            .with_context(|| format!("Khung {name}"))?;
        cell.w = cell.w.max(original.w);
        cell.h = cell.h.max(original.h);
        frames.push((index as u32, name, packed, rotated, original, trimmed));
    }
    check_size(cell.w, cell.h)?;
    let grid = (1..=count.min(256))
        .map(|columns| Grid {
            columns,
            rows: count.div_ceil(columns),
            ..Grid::default()
        })
        .filter(|grid| {
            grid.rows <= 256 && check_size(grid.columns * cell.w, grid.rows * cell.h).is_ok()
        })
        .min_by_key(|grid| {
            (
                grid.columns * grid.rows,
                (grid.columns * cell.w).abs_diff(grid.rows * cell.h),
            )
        })
        .context("Sheet đã phục hồi vượt giới hạn 8192 pixel mỗi chiều hoặc 32 megapixel")?;
    let mut image = RgbaImage::new(grid.columns * cell.w, grid.rows * cell.h);
    let mut records = Vec::with_capacity(frames.len());
    for (index, name, packed, rotated, original, trimmed) in frames {
        check()?;
        let output = Rect {
            x: index % grid.columns * cell.w,
            y: index / grid.columns * cell.h,
            size: cell,
        };
        let pixels =
            imageops::crop_imm(&input, packed.x, packed.y, packed.size.w, packed.size.h).to_image();
        let pixels = if rotated {
            imageops::rotate270(&pixels)
        } else {
            pixels
        };
        let x = output.x + (cell.w - original.w) / 2 + trimmed.x;
        let y = output.y + cell.h - original.h + trimmed.y;
        imageops::replace(&mut image, &pixels, i64::from(x), i64::from(y));
        progress(index + 1, count, &name);
        records.push(FrameRecord {
            index,
            name,
            packed,
            rotated,
            original,
            trimmed,
            output,
        });
    }
    let setup = SpriteSetup {
        grid,
        clip: SpriteClip {
            frames: Some([1, count]),
            ..Default::default()
        },
        ..Default::default()
    };
    Ok(Normalized {
        image,
        setup,
        frames: records,
    })
}
