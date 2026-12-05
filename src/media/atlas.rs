use super::{
    check_size, decode_raster, Grid, NamedSpriteClip, SpriteClip, SpriteOrder, SpriteSetup,
    MAX_IMAGE_AREA, READ_LIMIT,
};
use crate::source;
use anyhow::{ensure, Context, Result};
use image::{imageops, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::Path;

mod polygon;

const JSON_LIMIT: u64 = 8 * 1024 * 1024;
const GODOT_JSON_LIMIT: u64 = 64 * 1024 * 1024;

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
    #[serde(flatten)]
    polygon: polygon::Fields,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_index: Option<u32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    polygon: bool,
}

pub(crate) struct Normalized {
    pub image: RgbaImage,
    pub setup: SpriteSetup,
    pub frames: Vec<FrameRecord>,
}

impl Tile {
    fn rectangles(&self, page: Size) -> Result<(Rect, Rect, Size)> {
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
    progress: impl FnMut(u32, u32, &str),
) -> Result<Normalized> {
    check()?;
    let json_asset = source::inspect(metadata)?;
    let json = source::bytes(&json_asset, GODOT_JSON_LIMIT)?;
    #[derive(Deserialize)]
    struct Header {
        godot: Option<serde::de::IgnoredAny>,
    }
    let header: Header = serde_json::from_slice(&json).context("JSON atlas không hợp lệ")?;
    if header.godot.is_some() {
        return normalize_godot(metadata, &json, check, progress);
    }
    normalize_texturepacker(metadata, &json, check, progress)
}

fn texturepacker_document(bytes: &[u8]) -> Result<Document> {
    ensure!(
        bytes.len() as u64 <= JSON_LIMIT,
        "JSON TexturePacker vượt giới hạn 8 MiB"
    );
    serde_json::from_slice(bytes).context("Cần atlas TexturePacker JSON Hash hoặc JSON Array")
}

struct TextureFrame {
    name: String,
    packed: Rect,
    rotated: bool,
    original: Size,
    trimmed: Rect,
    polygon: Option<polygon::Mesh>,
}

struct TexturePage {
    name: String,
    size: Option<Size>,
    frames: Vec<TextureFrame>,
}

fn normalize_texturepacker(
    metadata: &Path,
    json: &[u8],
    check: impl Fn() -> Result<()>,
    mut progress: impl FnMut(u32, u32, &str),
) -> Result<Normalized> {
    let root = metadata
        .file_name()
        .context("Tên JSON atlas không hợp lệ")?;
    let mut visited = HashSet::from([root.to_string_lossy().to_ascii_lowercase()]);
    let mut documents = VecDeque::from([texturepacker_document(json)?]);
    let mut page_names = HashSet::new();
    let mut frame_names = HashSet::new();
    let mut total_json = json.len() as u64;
    let mut pages = Vec::new();
    let mut count = 0;
    let mut cell = Size { w: 0, h: 0 };
    while let Some(document) = documents.pop_front() {
        check()?;
        let meta = document.meta;
        ensure!(
            page_names.insert(meta.image.to_ascii_lowercase()),
            "Tên ảnh atlas bị trùng: {}",
            meta.image
        );
        let bounds = meta.size.unwrap_or(Size {
            w: super::MAX_IMAGE_SIDE,
            h: super::MAX_IMAGE_SIDE,
        });
        let tiles: Vec<_> = match document.frames {
            Tiles::Array(entries) => entries
                .into_iter()
                .map(|entry| (entry.filename, entry.tile))
                .collect(),
            Tiles::Hash(entries) => entries.into_iter().collect(),
        };
        count += tiles.len() as u32;
        ensure!(count <= 65_536, "Atlas vượt giới hạn 65.536 khung");
        let mut frames = Vec::with_capacity(tiles.len());
        for (name, tile) in tiles {
            check()?;
            ensure!(
                !name.trim().is_empty() && !name.chars().any(char::is_control),
                "Tên khung atlas không hợp lệ"
            );
            ensure!(
                frame_names.insert(name.clone()),
                "Tên khung atlas bị trùng: {name}"
            );
            let rotated = tile.rotated;
            let (packed, trimmed, original) = tile
                .rectangles(bounds)
                .with_context(|| format!("Khung {name}"))?;
            let polygon = tile
                .polygon
                .into_mesh(original)
                .with_context(|| format!("Khung {name}"))?;
            cell.w = cell.w.max(original.w);
            cell.h = cell.h.max(original.h);
            frames.push(TextureFrame {
                name,
                packed,
                rotated,
                original,
                trimmed,
                polygon,
            });
        }
        pages.push(TexturePage {
            name: meta.image,
            size: meta.size,
            frames,
        });
        for name in meta.related_multi_packs {
            check()?;
            let path = sibling(metadata, &name, "json")?;
            if visited.insert(name.to_ascii_lowercase()) {
                ensure!(
                    visited.len() <= 256,
                    "TexturePacker vượt giới hạn 256 trang"
                );
                let file = source::inspect(&path)
                    .with_context(|| format!("Không mở được JSON trang {name}"))?;
                let bytes = source::bytes(&file, JSON_LIMIT)?;
                total_json += bytes.len() as u64;
                ensure!(
                    total_json <= GODOT_JSON_LIMIT,
                    "Tổng dung lượng JSON atlas vượt 64 MiB"
                );
                documents.push_back(
                    texturepacker_document(&bytes).with_context(|| format!("Đọc trang {name}"))?,
                );
            }
        }
    }

    ensure!(count > 0, "Atlas cần có ít nhất một khung");
    let grid = restored_grid(count, cell)?;
    let mut image = RgbaImage::new(grid.columns * cell.w, grid.rows * cell.h);
    let mut records = Vec::with_capacity(count as usize);
    let multi_page = pages.len() > 1;
    let mut total_area = 0;
    let mut polygon_budget = MAX_IMAGE_AREA * 8;
    for page in pages {
        check()?;
        let input = read_png(metadata, &page.name, None)?;
        let size = Size {
            w: input.width(),
            h: input.height(),
        };
        ensure!(
            page.size.is_none_or(|expected| expected == size),
            "Kích thước ảnh {} không khớp meta.size",
            page.name
        );
        total_area += u64::from(size.w) * u64::from(size.h);
        ensure!(
            total_area <= MAX_IMAGE_AREA * 2,
            "Tổng diện tích các trang atlas vượt giới hạn"
        );
        for frame in page.frames {
            check()?;
            let TextureFrame {
                name,
                packed,
                rotated,
                original,
                trimmed,
                polygon,
            } = frame;
            ensure!(
                packed.fits(size),
                "Khung {name} nằm ngoài ảnh {}",
                page.name
            );
            let index = records.len() as u32;
            let output = Rect {
                x: index % grid.columns * cell.w,
                y: index / grid.columns * cell.h,
                size: cell,
            };
            let x = output.x + (cell.w - original.w) / 2;
            let y = output.y + cell.h - original.h;
            if let Some(polygon) = &polygon {
                polygon
                    .paint(&input, &mut image, [x, y], &mut polygon_budget, &check)
                    .with_context(|| format!("Khung {name}"))?;
            } else {
                let pixels =
                    imageops::crop_imm(&input, packed.x, packed.y, packed.size.w, packed.size.h)
                        .to_image();
                let pixels = if rotated {
                    imageops::rotate270(&pixels)
                } else {
                    pixels
                };
                imageops::replace(
                    &mut image,
                    &pixels,
                    i64::from(x + trimmed.x),
                    i64::from(y + trimmed.y),
                );
            }
            progress(index + 1, count, &name);
            records.push(FrameRecord {
                index,
                name,
                packed,
                rotated,
                original,
                trimmed,
                output,
                page: multi_page.then(|| page.name.clone()),
                source_index: None,
                polygon: polygon.is_some(),
            });
        }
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

fn sibling(metadata: &Path, name: &str, extension: &str) -> Result<std::path::PathBuf> {
    ensure!(
        !name.contains(['/', '\\', ':'])
            && Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(extension)),
        "Trang atlas phải là tệp {extension} ở cùng thư mục với JSON"
    );
    Ok(metadata.with_file_name(name))
}

fn read_png(metadata: &Path, name: &str, sha256: Option<&str>) -> Result<RgbaImage> {
    let asset = source::inspect(&sibling(metadata, name, "png")?)
        .with_context(|| format!("Không mở được trang atlas {name}"))?;
    let bytes = source::bytes(&asset, READ_LIMIT)?;
    ensure!(
        bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "Trang {name} phải là PNG"
    );
    if let Some(sha256) = sha256 {
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(sha256),
            "Ảnh {name} không khớp SHA-256 trong manifest"
        );
    }
    decode_raster(&bytes, Some(ImageFormat::Png)).with_context(|| format!("Giải mã trang {name}"))
}

fn restored_grid(count: u32, cell: Size) -> Result<Grid> {
    check_size(cell.w, cell.h)?;
    (1..=count.min(256))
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
        .context("Sheet đã phục hồi vượt giới hạn 8192 pixel mỗi chiều hoặc 32 megapixel")
}

#[derive(Deserialize)]
struct GodotManifest {
    schema_version: u32,
    atlas: Option<GodotPage>,
    #[serde(default)]
    atlases: Vec<GodotPage>,
    frames: Vec<GodotFrame>,
    clips: Vec<GodotClip>,
}

#[derive(Deserialize)]
struct GodotPage {
    path: String,
    width: u32,
    height: u32,
    sha256: String,
}

#[derive(Deserialize)]
struct GodotFrame {
    path: String,
    source_index: u32,
    atlas_rect: [u32; 4],
}

#[derive(Deserialize)]
struct GodotClip {
    name: String,
    fps: u32,
    #[serde(rename = "loop")]
    looped: bool,
    source_indices: Vec<u32>,
}

fn restore_clips(
    clips: Vec<GodotClip>,
    indices: &BTreeMap<u32, u32>,
) -> Result<Vec<NamedSpriteClip>> {
    let mut names = HashSet::new();
    ensure!(!clips.is_empty(), "Manifest không chứa động tác");
    clips
        .into_iter()
        .map(|entry| {
            let name = entry.name.trim();
            ensure!(
                !name.is_empty()
                    && !name.chars().any(char::is_control)
                    && names.insert(name.to_owned()),
                "Tên động tác trống, lỗi hoặc trùng"
            );
            ensure!(
                (1..=120).contains(&entry.fps),
                "FPS không hợp lệ cho {name}"
            );
            let sequence: Vec<u32> = entry
                .source_indices
                .iter()
                .map(|index| {
                    indices
                        .get(index)
                        .copied()
                        .with_context(|| format!("Thiếu khung {index} của {name}"))
                })
                .collect::<Result<_>>()?;
            let first = sequence.iter().min().context("Động tác không có khung")? + 1;
            let last = sequence.iter().max().context("Động tác không có khung")? + 1;
            let mut clip = SpriteClip {
                name: name.to_owned(),
                frames: Some([first, last]),
                play_once: !entry.looped,
                godot: true,
                ..Default::default()
            };
            for order in [
                SpriteOrder::Forward,
                SpriteOrder::Reverse,
                SpriteOrder::PingPong,
            ] {
                clip.order = order;
                if clip
                    .sequence(indices.len() as u32)?
                    .indices()
                    .eq(sequence.iter().copied())
                {
                    return Ok(NamedSpriteClip {
                        clip,
                        fps: entry.fps,
                    });
                }
            }
            anyhow::bail!(
                "Động tác {name} không có thứ tự khung của một bộ atlas Game Asset Studio"
            )
        })
        .collect()
}

fn normalize_godot(
    metadata: &Path,
    json: &[u8],
    check: impl Fn() -> Result<()>,
    mut progress: impl FnMut(u32, u32, &str),
) -> Result<Normalized> {
    let mut manifest: GodotManifest =
        serde_json::from_slice(json).context("Manifest atlas Godot không hợp lệ")?;
    let pages = match (manifest.schema_version, manifest.atlas) {
        (3, Some(page)) if manifest.atlases.is_empty() => vec![page],
        (4, None) if manifest.atlases.len() >= 2 => manifest.atlases,
        _ => anyhow::bail!("Cần manifest atlas do Game Asset Studio xuất ở schema 3 hoặc 4"),
    };
    ensure!(
        (1..=65_536).contains(&manifest.frames.len()) && pages.len() <= manifest.frames.len(),
        "Số khung hoặc số trang atlas không hợp lệ"
    );
    manifest
        .frames
        .sort_unstable_by_key(|frame| frame.source_index);
    let count = manifest.frames.len() as u32;
    let [_, _, w, h] = manifest.frames[0].atlas_rect;
    let cell = Size { w, h };
    let mut grid = restored_grid(count, cell)?;
    let mut indices = BTreeMap::new();
    let mut by_page: BTreeMap<String, Vec<(u32, GodotFrame)>> = BTreeMap::new();
    for (slot, frame) in (0u32..).zip(manifest.frames) {
        check()?;
        ensure!(
            frame.source_index < 65_536,
            "Chỉ số khung atlas vượt giới hạn"
        );
        ensure!(
            indices.insert(frame.source_index, slot).is_none(),
            "Chỉ số khung atlas bị trùng"
        );
        ensure!(
            frame.atlas_rect[2..] == [w, h],
            "Khung atlas có kích thước khác nhau"
        );
        by_page
            .entry(frame.path.clone())
            .or_default()
            .push((slot, frame));
    }
    let animations = restore_clips(manifest.clips, &indices)?;
    grid.fps = animations[0].fps;
    let mut total_area = 0;
    for page in &pages {
        check_size(page.width, page.height)?;
        total_area += u64::from(page.width) * u64::from(page.height);
        ensure!(
            total_area <= MAX_IMAGE_AREA * 2,
            "Tổng diện tích các trang atlas vượt giới hạn"
        );
    }
    let mut image = RgbaImage::new(grid.columns * w, grid.rows * h);
    let mut records = Vec::with_capacity(count as usize);
    for page in pages {
        check()?;
        let entries = by_page
            .remove(&page.path)
            .with_context(|| format!("Trang {} bị trùng hoặc không có khung", page.path))?;
        let png = read_png(metadata, &page.path, Some(&page.sha256))?;
        ensure!(
            (png.width(), png.height()) == (page.width, page.height),
            "Kích thước trang {} không khớp manifest",
            page.path
        );
        let page_size = Size {
            w: page.width,
            h: page.height,
        };
        for (index, entry) in entries {
            check()?;
            let [x, y, _, _] = entry.atlas_rect;
            let packed = Rect { x, y, size: cell };
            ensure!(
                packed.fits(page_size),
                "Khung {} nằm ngoài ảnh {}",
                entry.source_index,
                page.path
            );
            let output = Rect {
                x: index % grid.columns * w,
                y: index / grid.columns * h,
                size: cell,
            };
            let pixels = imageops::crop_imm(&png, x, y, w, h).to_image();
            imageops::replace(
                &mut image,
                &pixels,
                i64::from(output.x),
                i64::from(output.y),
            );
            let name = format!("{} · khung {}", page.path, entry.source_index + 1);
            progress(records.len() as u32 + 1, count, &name);
            records.push(FrameRecord {
                index,
                name,
                packed,
                rotated: false,
                original: cell,
                trimmed: Rect {
                    x: 0,
                    y: 0,
                    size: cell,
                },
                output,
                page: Some(page.path.clone()),
                source_index: Some(entry.source_index),
                polygon: false,
            });
        }
    }
    ensure!(
        by_page.is_empty(),
        "Khung trỏ tới trang không có trong manifest"
    );
    records.sort_unstable_by_key(|frame| frame.index);
    let setup = SpriteSetup {
        grid,
        clip: animations[0].clip.clone(),
        animations,
        ..Default::default()
    };
    Ok(Normalized {
        image,
        setup,
        frames: records,
    })
}
