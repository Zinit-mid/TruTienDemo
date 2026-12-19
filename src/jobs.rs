use crate::{
    catalog::{self, Asset, Group},
    media::{self, Format, Grid, GridPadding, ImageEdit, NamedSpriteClip, SpriteClip, SpriteSetup},
    model::{self, SpriteRenderClip, SpriteRenderOptions},
    source::{self, MpkScanReport, ScanItem},
};
use anyhow::{anyhow, ensure, Result};
use image::RgbaImage;
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

mod bevy_sprite;
mod godot_sprite;
pub mod queue;
mod rar;
mod xce;
pub use rar::can_extract as can_extract_rar;
pub use xce::{XceProfile, XceRequest, XCE_PROFILES, XCE_RIG_TIERS};

pub const PENDING: &str = "pending_job";
pub const LAST_RUN: &str = "last_run";
pub const LAST_MPK_SCAN: &str = "last_mpk_scan";
pub const GODOT_ATLAS_PAGE_SIZES: [u32; 5] = [512, 1024, 2048, 4096, media::MAX_IMAGE_SIDE];

#[derive(Debug, Serialize, Deserialize)]
pub enum Job {
    Scan {
        roots: Vec<PathBuf>,
    },
    ScanGame {
        roots: Vec<PathBuf>,
    },
    ImportAtlas {
        metadata: PathBuf,
        target: PathBuf,
    },
    RenderModelSprites {
        asset: Box<Asset>,
        target: PathBuf,
        options: SpriteRenderOptions,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        clips: Vec<SpriteRenderClip>,
    },
    Export {
        target: PathBuf,
        assets: Vec<Asset>,
        format: Format,
    },
    ExtractRar {
        asset: Box<Asset>,
        target: PathBuf,
    },
    EditImage {
        asset: Box<Asset>,
        target: PathBuf,
        edit: ImageEdit,
    },
    Sprites {
        target: PathBuf,
        asset: Box<Asset>,
        grid: Grid,
        #[serde(default)]
        padding: GridPadding,
        #[serde(default)]
        clip: SpriteClip,
    },
    GodotSpriteBatch {
        target: PathBuf,
        asset: Box<Asset>,
        grid: Grid,
        #[serde(default)]
        padding: GridPadding,
        clips: Vec<NamedSpriteClip>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        atlas: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        atlas_page_size: Option<u32>,
    },
    BevySpriteBatch {
        target: PathBuf,
        asset: Box<Asset>,
        grid: Grid,
        #[serde(default)]
        padding: GridPadding,
        clips: Vec<NamedSpriteClip>,
    },
    ProduceXce {
        target: PathBuf,
        request: XceRequest,
    },
    Hash {
        assets: Vec<Asset>,
    },
}

impl Job {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Scan { .. } => "Quét nguồn",
            Self::ScanGame { .. } => "Tự tìm dữ liệu game",
            Self::ImportAtlas { .. } => "Nhập atlas sprite",
            Self::RenderModelSprites { .. } => "Dựng sprite 3D nhiều hướng",
            Self::Export { .. } => "Xuất tài nguyên",
            Self::ExtractRar { .. } => "Trích xuất RAR",
            Self::EditImage { .. } => "Chỉnh ảnh 2D",
            Self::Sprites { .. } => "Tách khung sprite",
            Self::GodotSpriteBatch { .. } => "Xuất các chuyển động Godot",
            Self::BevySpriteBatch { .. } => "Xuất các chuyển động Bevy",
            Self::ProduceXce { .. } => "Tạo nhân vật 3D (XCE CLI)",
            Self::Hash { .. } => "Tính SHA-256",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u8)]
pub enum Mode {
    Running,
    Paused,
    Cancelled,
}

#[derive(Default)]
pub struct Control(AtomicU8);

impl Control {
    pub fn set(&self, mode: Mode) {
        self.0.store(mode as u8, Ordering::Release);
    }

    pub fn mode(&self) -> Mode {
        match self.0.load(Ordering::Acquire) {
            x if x == Mode::Paused as u8 => Mode::Paused,
            x if x == Mode::Cancelled as u8 => Mode::Cancelled,
            _ => Mode::Running,
        }
    }

    pub fn check(&self) -> Result<()> {
        loop {
            match self.mode() {
                Mode::Running => return Ok(()),
                Mode::Cancelled => return Err(anyhow!("Đã hủy tác vụ")),
                Mode::Paused => thread::sleep(Duration::from_millis(40)),
            }
        }
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Progress {
    pub done: usize,
    pub total: Option<usize>,
    pub warnings: usize,
    pub bytes: u64,
    pub elapsed_ms: u128,
    pub recent: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Summary {
    pub title: String,
    pub progress: Progress,
    pub output: Option<PathBuf>,
    pub log: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mpk_results: BTreeMap<usize, MpkScanReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_folder: Option<PathBuf>,
    pub cancelled: bool,
}

#[derive(Serialize)]
struct ManifestEntry {
    id: String,
    name: String,
    group: Group,
    format: String,
    source: String,
    path: Option<String>,
    sha256: Option<String>,
    bytes: Option<u64>,
    dependencies: Vec<String>,
    license: Option<String>,
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fallback: Option<String>,
}

struct Run<'a, F> {
    control: &'a Control,
    notify: F,
    started: Instant,
    last_update: Option<Instant>,
    progress: Progress,
    log: Vec<String>,
    mpk_results: BTreeMap<usize, MpkScanReport>,
    omitted: usize,
}

impl<F: FnMut(Progress)> Run<'_, F> {
    fn change(&mut self, recent: String) {
        self.progress.recent = recent;
        self.progress.elapsed_ms = self.started.elapsed().as_millis();
        if self
            .last_update
            .is_none_or(|last| last.elapsed() >= Duration::from_millis(90))
        {
            self.last_update = Some(Instant::now());
            (self.notify)(self.progress.clone());
        }
    }
    fn record(&mut self, message: String) -> Option<usize> {
        let index = if self.log.len() < 1000 {
            let index = self.log.len();
            self.log.push(message.clone());
            Some(index)
        } else {
            self.omitted += 1;
            None
        };
        self.change(message);
        index
    }

    fn warn(&mut self, message: String) {
        self.progress.warnings += 1;
        self.record(message);
    }
}

pub fn output_dir(parent: &Path) -> Result<PathBuf> {
    Ok(tempfile::Builder::new()
        .prefix("GameAssets-")
        .tempdir_in(parent)?
        .keep())
}

pub fn persist_summary(db: &Connection, summary: &Summary) -> Result<()> {
    let transaction = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    if summary.mpk_results.is_empty() {
        if let Some(previous) = catalog::get_state::<Summary>(&transaction, LAST_RUN)?
            .filter(|previous| !previous.mpk_results.is_empty())
        {
            catalog::set_state(&transaction, LAST_MPK_SCAN, &previous)?;
        }
    }
    catalog::set_state(&transaction, LAST_RUN, summary)?;
    queue::record_completed(&transaction, summary)?;
    catalog::remove_state(&transaction, PENDING)?;
    transaction.commit()?;
    Ok(())
}

pub fn execute(
    db: &Connection,
    job: &Job,
    control: &Control,
    notify: impl FnMut(Progress),
) -> Result<Summary> {
    let mut run = Run {
        control,
        notify,
        started: Instant::now(),
        last_update: None,
        progress: Progress::default(),
        log: Vec::new(),
        mpk_results: BTreeMap::new(),
        omitted: 0,
    };
    let mut imported_asset = None;
    let mut imported_folder = None;
    let (result, output) = match job {
        Job::Scan { roots } => (scan(db, roots, false, &mut run).map(drop), None),
        Job::ScanGame { roots } => (scan(db, roots, true, &mut run).map(drop), None),
        Job::ImportAtlas { metadata, target } => (
            import_atlas(db, metadata, target, &mut run).map(|id| imported_asset = Some(id)),
            Some(target.clone()),
        ),
        Job::RenderModelSprites {
            asset,
            target,
            options,
            clips,
        } => (
            render_model_sprites(db, asset, target, *options, clips, &mut run)
                .map(|id| imported_asset = Some(id)),
            Some(target.clone()),
        ),
        Job::Export {
            target,
            assets,
            format,
        } => (
            export(db, target, assets, *format, &mut run),
            Some(target.clone()),
        ),
        Job::ExtractRar { asset, target } => (
            rar::extract(db, asset, target, &mut run).map(|(folder, image)| {
                imported_folder = Some(folder);
                imported_asset = image;
            }),
            Some(target.clone()),
        ),
        Job::EditImage {
            asset,
            target,
            edit,
        } => (
            edit_image(db, asset, target, *edit, &mut run).map(|id| imported_asset = Some(id)),
            Some(target.clone()),
        ),
        Job::Sprites {
            target,
            asset,
            grid,
            padding,
            clip,
        } => (
            sprites(target, asset, *grid, *padding, clip, &mut run),
            Some(target.clone()),
        ),
        Job::GodotSpriteBatch {
            target,
            asset,
            grid,
            padding,
            clips,
            atlas,
            atlas_page_size,
        } => (
            godot_sprite_batch(
                target,
                asset,
                *grid,
                *padding,
                clips,
                atlas.then_some(atlas_page_size.unwrap_or(media::MAX_IMAGE_SIDE)),
                &mut run,
            ),
            Some(target.clone()),
        ),
        Job::BevySpriteBatch {
            target,
            asset,
            grid,
            padding,
            clips,
        } => (
            bevy_sprite::write(target, asset, *grid, *padding, clips, &mut run),
            Some(target.clone()),
        ),
        Job::ProduceXce { target, request } => (
            xce::produce(db, request, target, &mut run).map(|(folder, asset)| {
                imported_folder = Some(folder);
                imported_asset = asset;
            }),
            Some(target.clone()),
        ),
        Job::Hash { assets } => (hash(db, assets, &mut run), None),
    };
    let cancelled = control.mode() == Mode::Cancelled;
    if let Err(error) = result {
        if !cancelled {
            return Err(error);
        }
    }
    if run.omitted != 0 {
        run.log.push(format!(
            "Đã lược {} mục nhật ký trong giao diện",
            run.omitted
        ));
    }
    run.progress.elapsed_ms = run.started.elapsed().as_millis();
    Ok(Summary {
        title: job.label().to_owned(),
        progress: run.progress,
        output,
        log: run.log,
        mpk_results: run.mpk_results,
        imported_asset,
        imported_folder,
        cancelled,
    })
}

fn edit_image(
    db: &Connection,
    asset: &Asset,
    target: &Path,
    edit: ImageEdit,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<String> {
    let control = run.control;
    control.check()?;
    ensure!(
        media::is_previewable_image(asset),
        "Nguồn không phải ảnh có thể đọc"
    );
    ensure!(
        fs::symlink_metadata(target)?.is_dir(),
        "Thư mục xuất không hợp lệ"
    );
    let target = target.canonicalize()?;
    run.progress.total = Some(1);
    run.change(format!("Đang chỉnh {}", asset.name));
    let result = media::image_edit::apply(media::decode(asset)?, edit, || control.check())?;
    let dimensions = [result.pixels.width(), result.pixels.height()];
    let path = target.join("Anh-da-chinh.png");
    let (sha256, bytes) = write_png(&path, result.pixels, control)?;
    write_json(
        &target.join("image-edit.json"),
        &json!({
            "schema_version": 1, "source": asset.origin.display(), "source_id": asset.id,
            "source_size": result.source_size, "source_rect": result.source_rect,
            "size": dimensions, "edit": edit, "path": "Anh-da-chinh.png", "sha256": sha256,
        }),
        control,
    )?;
    let mut edited = source::inspect(&path)?;
    edited.detail = Some(format!("Ảnh 2D từ {}", asset.name));
    edited.sha256 = Some(sha256);
    control.check()?;
    catalog::put(db, &edited)?;
    run.progress.bytes = bytes;
    run.progress.done = 1;
    run.record(format!(
        "Đã tạo ảnh {} × {} px",
        dimensions[0], dimensions[1]
    ));
    Ok(edited.id)
}

fn import_atlas(
    db: &Connection,
    metadata: &Path,
    target: &Path,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<String> {
    ensure!(
        fs::symlink_metadata(target)?.is_dir(),
        "Thư mục xuất không hợp lệ"
    );
    let target = target.canonicalize()?;
    let control = run.control;
    let normalized = media::atlas::normalize(
        metadata,
        || control.check(),
        |index, total, name| {
            run.progress.done = index as usize;
            run.progress.total = Some(total as usize);
            run.change(name.to_owned());
        },
    )?;
    let dimensions = [normalized.image.width(), normalized.image.height()];
    let sheet = target.join("Sprite-Atlas.png");
    let (sha256, bytes) = write_png(&sheet, normalized.image, control)?;
    write_json(
        &target.join("atlas-frames.json"),
        &json!({
            "schema_version": 1, "source": metadata, "sheet": "Sprite-Atlas.png",
            "sha256": sha256, "grid": normalized.setup.grid, "frames": normalized.frames,
        }),
        control,
    )?;
    let detail = format!(
        "Atlas phục hồi · {} khung · {}",
        normalized.frames.len(),
        metadata.display()
    );
    let id = register_sprite_sheet(db, &sheet, dimensions, normalized.setup, detail, control)?;
    run.progress.bytes = bytes;
    run.record(format!(
        "Đã phục hồi {} khung vào Sprite-Atlas.png",
        normalized.frames.len()
    ));
    Ok(id)
}

fn render_model_sprites(
    db: &Connection,
    asset: &Asset,
    target: &Path,
    options: SpriteRenderOptions,
    clips: &[SpriteRenderClip],
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<String> {
    let control = run.control;
    control.check()?;
    ensure!(
        fs::symlink_metadata(target)?.is_dir(),
        "Thư mục xuất không hợp lệ"
    );
    ensure!(
        matches!(asset.format.as_str(), "GLB" | "GLTF"),
        "Dựng sprite hỗ trợ GLB và glTF"
    );
    let target = target.canonicalize()?;
    let model = model::preview(asset)?;
    if let Some(notice) = &model.notice {
        run.warn(notice.clone());
    }
    let rendered = model::render_sprites(
        &model,
        options,
        clips,
        || control.check(),
        |index, total, name| {
            run.progress.done = index as usize;
            run.progress.total = Some(total as usize);
            run.change(name.to_owned());
        },
    )?;
    let dimensions = [rendered.image.width(), rendered.image.height()];
    let sheet = target.join("Sprite-3D.png");
    let (sha256, bytes) = write_png(&sheet, rendered.image, control)?;
    let mut manifest = json!({
        "schema_version": if clips.is_empty() { 1 } else { 2 },
        "source": asset.origin.display(), "sheet": "Sprite-3D.png", "sha256": sha256,
        "grid": rendered.setup.grid, "cell_size": options.size, "pitch_degrees": options.pitch_degrees,
    });
    if let Some(index) = options.anchor_node {
        let name = model
            .sprite_anchor_nodes()
            .iter()
            .find(|node| node.index == index)
            .map(|node| &node.name);
        manifest["anchor_node"] = json!({"index":index, "name":name});
    }
    if clips.is_empty() {
        let clip = &rendered.clips[0];
        manifest["clip"] = json!(clip.name);
        manifest["loop"] = json!(clip.looped);
        manifest["sample_seconds"] = json!(clip.sample_seconds);
        manifest["directions"] = json!(clip.directions);
        if !clip.root_motion_xz.is_empty() {
            manifest["root_motion_xz"] = json!(clip.root_motion_xz);
        }
    } else {
        manifest["clips"] = json!(rendered.clips);
    }
    write_json(&target.join("sprite-3d.json"), &manifest, control)?;
    let detail = format!(
        "Sprite 3D · {} clip · {} hướng · {}",
        rendered.clips.len(),
        options.directions,
        asset.name
    );
    let id = register_sprite_sheet(db, &sheet, dimensions, rendered.setup, detail, control)?;
    run.progress.bytes = bytes;
    run.record(format!(
        "Đã dựng {} khung vào Sprite-3D.png",
        run.progress.done
    ));
    Ok(id)
}

fn write_png(path: &Path, image: RgbaImage, control: &Control) -> Result<(String, u64)> {
    atomic(path, control, None, |file| {
        Format::Png.encode(image, &mut *file)?;
        ensure!(
            file.metadata()?.len() <= media::READ_LIMIT,
            "PNG vượt giới hạn 128 MiB"
        );
        Ok(())
    })
}

fn register_sprite_sheet(
    db: &Connection,
    path: &Path,
    dimensions: [u32; 2],
    setup: SpriteSetup,
    detail: String,
    control: &Control,
) -> Result<String> {
    let mut asset = source::inspect(path)?;
    asset.detail = Some(detail);
    let tx = db.unchecked_transaction()?;
    catalog::put(&tx, &asset)?;
    if catalog::load_sprite_setup(&tx, &asset.id, dimensions)?.is_none() {
        catalog::save_sprite_setup(&tx, &asset.id, dimensions, setup)?;
    }
    control.check()?;
    tx.commit()?;
    Ok(asset.id)
}

fn scan(
    db: &Connection,
    roots: &[PathBuf],
    game: bool,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<Option<String>> {
    let control = run.control;
    let mut batch = Vec::with_capacity(64);
    let mut folders = BTreeSet::new();
    let mut first_image = None;
    let mut first_asset = None;
    let scan_inputs = if game {
        source::scan_game
    } else {
        source::scan
    };
    let result = scan_inputs(
        roots,
        |entry| {
            match entry {
                ScanItem::Asset(asset) => {
                    first_asset.get_or_insert_with(|| asset.id.clone());
                    if first_image.is_none() && media::is_previewable_image(&asset) {
                        first_image = Some(asset.id.clone());
                    }
                    run.progress.done += 1;
                    if matches!(asset.origin, catalog::Origin::File(_)) {
                        run.progress.bytes = run.progress.bytes.saturating_add(asset.size);
                    }
                    run.change(asset.name.clone());
                    batch.push(asset);
                    if batch.len() == 64 {
                        flush(db, &mut batch)?;
                    }
                }
                ScanItem::Warning(warning) => run.warn(warning),
                ScanItem::Info(message) => {
                    run.record(message);
                }
                ScanItem::MpkReport(report) => {
                    if let Some(index) = run.record(report.to_string()) {
                        run.mpk_results.insert(index, report);
                    }
                }
                ScanItem::SourceFolder(folder) => {
                    folders.insert(folder);
                }
            }
            Ok(())
        },
        || control.check(),
    );
    if result.is_ok() || control.mode() == Mode::Cancelled {
        flush(db, &mut batch)?;
        catalog::add_source_folders(db, folders)?;
    }
    result.map(|()| first_image.or(first_asset))
}

fn flush(db: &Connection, batch: &mut Vec<Asset>) -> Result<()> {
    if batch.is_empty() {
        return Ok(());
    }
    let transaction = db.unchecked_transaction()?;
    for asset in batch.iter() {
        catalog::put(&transaction, asset)?;
    }
    transaction.commit()?;
    batch.clear();
    Ok(())
}

fn hash(db: &Connection, assets: &[Asset], run: &mut Run<impl FnMut(Progress)>) -> Result<()> {
    run.progress.total = Some(assets.len());
    for asset in assets {
        run.control.check()?;
        match source::copy_and_hash(asset, io::sink(), || run.control.check()) {
            Ok(value) => {
                catalog::set_hash(db, &asset.id, &value)?;
                run.progress.bytes = run.progress.bytes.saturating_add(asset.size);
            }
            Err(error) if run.control.mode() != Mode::Cancelled => {
                run.warn(format!("{}: {error:#}", asset.name))
            }
            Err(error) => return Err(error),
        }
        run.progress.done += 1;
        run.change(asset.name.clone());
    }
    Ok(())
}

fn safe_name(name: &str) -> String {
    let name: String = name
        .chars()
        .take(80)
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() {
        "tep".to_owned()
    } else {
        name.to_owned()
    }
}

pub(crate) fn digest(reader: &mut File, check: &Control) -> Result<String> {
    use std::io::Read;
    let mut hash = Sha256::new();
    let mut bytes = vec![0; 128 * 1024];
    loop {
        check.check()?;
        let read = reader.read(&mut bytes)?;
        if read == 0 {
            break;
        }
        hash.update(&bytes[..read]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(crate) fn atomic(
    path: &Path,
    check: &Control,
    expected_sha256: Option<&str>,
    write: impl FnOnce(&mut File) -> Result<()>,
) -> Result<(String, u64)> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow!("Không có thư mục đầu ra"))?;
    let mut stage = tempfile::Builder::new()
        .prefix(".studio-")
        .tempfile_in(dir)?;
    write(stage.as_file_mut())?;
    check.check()?;
    stage.as_file().sync_all()?;
    let bytes = stage.as_file().metadata()?.len();
    let sha256 = digest(&mut stage.reopen()?, check)?;
    ensure!(
        expected_sha256.is_none_or(|expected| expected.eq_ignore_ascii_case(&sha256)),
        "Mã SHA-256 của tệp không khớp"
    );
    match stage.persist_noclobber(path) {
        Ok(_) => (),
        Err(problem) if problem.error.kind() == io::ErrorKind::AlreadyExists => {
            ensure!(
                fs::symlink_metadata(path)?.is_file(),
                "Đầu ra có sẵn không phải tệp thường"
            );
            ensure!(
                digest(&mut File::open(path)?, check)? == sha256,
                "Tệp đích đã có dữ liệu khác"
            );
        }
        Err(problem) => return Err(problem.into()),
    }
    Ok((sha256, bytes))
}

fn prepare_folder(root: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        fs::symlink_metadata(root)?.is_dir(),
        "Thư mục xuất đã bị di chuyển hoặc thay thế"
    );
    let dir = root.join(name);
    match fs::create_dir(&dir) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        fs::symlink_metadata(&dir)?.is_dir(),
        "Thư mục xuất không hợp lệ"
    );
    Ok(dir)
}

enum ExportData {
    Original,
    Image(RgbaImage),
    Mesh(Vec<u8>),
    Audio(media::audio::Pcm),
}

fn output_format(asset: &Asset, requested: Format) -> Format {
    let mesh = crate::model::is_convertible_mesh(asset);
    let image = media::is_previewable_image(asset);
    match requested {
        Format::Auto if mesh => Format::Glb,
        Format::Auto if image && asset.format != "PNG" => Format::Png,
        Format::Glb if mesh => Format::Glb,
        Format::Wav if media::audio::supports(asset) => Format::Wav,
        Format::Png | Format::Webp | Format::Jpeg | Format::Tga if image => requested,
        _ => Format::Original,
    }
}

fn export_data(asset: &Asset, format: Format, control: &Control) -> Result<ExportData> {
    match format {
        Format::Original => Ok(ExportData::Original),
        Format::Glb => Ok(ExportData::Mesh(crate::model::mesh_glb(asset)?)),
        Format::Wav => Ok(ExportData::Audio(media::audio::decode(
            asset,
            false,
            || control.check(),
        )?)),
        _ => Ok(ExportData::Image(media::decode(asset)?)),
    }
}

fn export(
    db: &Connection,
    target: &Path,
    assets: &[Asset],
    format: Format,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<()> {
    run.progress.total = Some(assets.len());
    let mut entries = Vec::with_capacity(assets.len());
    let mut pending_hashes: Vec<(String, String)> = Vec::new();
    for asset in assets {
        if let Err(error) = run.control.check() {
            let _ = catalog::set_hashes(db, &pending_hashes);
            return Err(error);
        }
        let mut entry = ManifestEntry {
            id: asset.id.clone(),
            name: asset.name.clone(),
            group: asset.group(),
            source: asset.origin.display(),
            format: asset.format.clone(),
            path: None,
            sha256: None,
            bytes: None,
            error: None,
            fallback: None,
            dependencies: Vec::new(),
            license: None,
        };
        if asset.group == Group::Model && matches!(asset.format.as_str(), "GLTF" | "GLB") {
            match crate::model::inspect(asset) {
                Ok(info) => {
                    entry.dependencies = info["dependencies"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                    if !entry.dependencies.is_empty() {
                        run.warn(format!(
                            "{}: GLTF/GLB có tệp phụ. Gói chỉ chứa tệp đã chọn",
                            asset.name
                        ));
                    }
                }
                Err(error) => run.warn(format!(
                    "{}: Không đọc được metadata mô hình: {error:#}",
                    asset.name
                )),
            }
        }
        let mut actual = output_format(asset, format);
        let folder = entry.group.folder();
        let mut notes = Vec::new();
        let operation = (|| -> Result<(String, String, u64)> {
            let directory = prepare_folder(target, folder)?;
            if actual != Format::Original {
                entry.format = actual.label().to_owned();
            }
            let data = match export_data(asset, actual, run.control) {
                Ok(data) => data,
                Err(error) if format == Format::Auto && actual != Format::Original => {
                    run.control.check()?;
                    entry.fallback = Some(format!(
                        "Không chuyển được sang {}: {error:#}",
                        actual.label()
                    ));
                    actual = Format::Original;
                    entry.format = asset.format.clone();
                    ExportData::Original
                }
                Err(error) => return Err(error),
            };
            let base = if let Some(extension) = actual.extension() {
                let stem = asset
                    .name
                    .rsplit_once('.')
                    .map_or(asset.name.as_str(), |(stem, _)| stem);
                format!("{}.{}", safe_name(stem), extension)
            } else {
                safe_name(&asset.name)
            };
            let name = format!("{}-{base}", &asset.id[..asset.id.len().min(20)]);
            let (sha256, bytes) = atomic(&directory.join(&name), run.control, None, |staged| {
                match data {
                    ExportData::Mesh(glb) => {
                        notes = crate::model::unity_notes(&glb);
                        staged.write_all(&glb)?;
                    }
                    ExportData::Image(pixels) => actual.encode(pixels, staged)?,
                    ExportData::Audio(pcm) => pcm.write_wav(staged)?,
                    ExportData::Original => {
                        source::copy_and_hash(asset, staged, || run.control.check())?;
                    }
                }
                Ok(())
            })?;
            Ok((name, sha256, bytes))
        })();
        match operation {
            Ok((name, sha256, bytes)) => {
                if actual == Format::Original {
                    pending_hashes.push((asset.id.clone(), sha256.clone()));
                    if pending_hashes.len() >= 256 {
                        catalog::set_hashes(db, &pending_hashes)?;
                        pending_hashes.clear();
                    }
                }
                if let Some(reason) = &entry.fallback {
                    run.warn(format!("{}: {reason}. Đã xuất nguyên bản.", asset.name));
                }
                entry.path = Some(format!("{folder}/{name}"));
                entry.sha256 = Some(sha256);
                entry.bytes = Some(bytes);
                run.progress.bytes = run.progress.bytes.saturating_add(bytes);
                for note in notes {
                    run.warn(format!("{}: {note}", asset.name));
                }
            }
            Err(error) if run.control.mode() != Mode::Cancelled => {
                entry.error = Some(format!("{error:#}"));
                run.warn(format!("{}: {error:#}", asset.name));
            }
            Err(error) => {
                let _ = catalog::set_hashes(db, &pending_hashes);
                return Err(error);
            }
        }
        run.progress.done += 1;
        run.change(asset.name.clone());
        entries.push(entry);
    }
    catalog::set_hashes(db, &pending_hashes)?;
    ensure!(
        fs::symlink_metadata(target)?.is_dir(),
        "Thư mục xuất không hợp lệ"
    );
    let manifest = json!({"schema_version": 1, "assets": entries});
    write_json(&target.join("manifest.json"), &manifest, run.control)
}

fn sprites(
    target: &Path,
    asset: &Asset,
    grid: Grid,
    padding: GridPadding,
    clip: &SpriteClip,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<()> {
    run.control.check()?;
    let image = media::decode(asset)?;
    let grid_frames = grid.frames_with_padding(image.width(), image.height(), padding)?;
    let sequence = clip.sequence(grid_frames.len() as u32)?;
    let count = sequence.frame_count() as usize;
    let reordered = clip.order != media::SpriteOrder::Forward;
    let name = match clip.name.trim() {
        "" if clip.godot => "default",
        "" => asset.name.as_str(),
        name => name,
    };
    ensure!(
        !clip.godot || !name.chars().any(char::is_control),
        "Tên chuyển động chứa ký tự điều khiển"
    );
    run.progress.total = Some(count);
    let mut manifest = Vec::with_capacity(count);
    let directory = prepare_folder(target, "Animations")?;
    for (index, source_index) in sequence.indices().enumerate() {
        run.control.check()?;
        let frame = grid_frames[source_index as usize];
        let mut entry = write_sprite_frame(&directory, &image, frame, index as u32, run)?;
        entry["index"] = json!(index);
        entry["time_seconds"] = json!(index as f64 / f64::from(grid.fps));
        entry["duration_seconds"] = json!(1.0 / f64::from(grid.fps));
        if clip.frames.is_some() || reordered {
            entry["source_index"] = json!(source_index);
        }
        manifest.push(entry);
    }
    let mut value = json!({"schema_version": 1, "source": asset.origin.display(),
        "asset_id": asset.id, "clip": name, "fps": grid.fps, "frames": manifest,
        "columns": grid.columns, "rows": grid.rows, "order": "row-major"});
    if padding != GridPadding::default() {
        value["padding"] = json!(padding);
    }
    if clip.frames.is_some()
        || clip.godot
        || clip.play_once
        || reordered
        || !clip.name.trim().is_empty()
    {
        value["loop"] = json!(!clip.play_once);
    }
    if reordered {
        value["playback_order"] = json!(clip.order);
    }
    if clip.godot {
        let animation = SpriteAnimation {
            name,
            fps: grid.fps,
            looped: !clip.play_once,
            indices: (0..sequence.frame_count()).collect(),
        };
        let used = animation.indices.iter().copied().collect();
        godot_sprite::write(
            target,
            &[animation],
            godot_sprite::FrameTextures::Files(&used),
            grid_frames[0].height,
            run.control,
        )?;
        value["godot"] =
            json!({"sprite_frames": godot_sprite::FRAMES, "scene": godot_sprite::SCENE});
    }
    write_json(&target.join("manifest.json"), &value, run.control)
}

#[derive(Serialize)]
struct SpriteAnimation<'a> {
    name: &'a str,
    fps: u32,
    #[serde(rename = "loop")]
    looped: bool,
    #[serde(rename = "source_indices")]
    indices: Vec<u32>,
}

fn sprite_animations<'a>(
    clips: &'a [NamedSpriteClip],
    count: u32,
    control: &Control,
) -> Result<Vec<SpriteAnimation<'a>>> {
    ensure!(!clips.is_empty(), "Cần ít nhất một chuyển động");
    let mut names = BTreeSet::new();
    let mut animations = Vec::with_capacity(clips.len());
    for named in clips {
        control.check()?;
        let name = named.clip.name.trim();
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "Tên chuyển động không hợp lệ"
        );
        ensure!(names.insert(name), "Tên chuyển động bị trùng: {name}");
        ensure!(
            (1..=120).contains(&named.fps),
            "FPS không hợp lệ cho {name}"
        );
        animations.push(SpriteAnimation {
            name,
            fps: named.fps,
            looped: !named.clip.play_once,
            indices: named.clip.sequence(count)?.indices().collect(),
        });
    }
    Ok(animations)
}

fn godot_sprite_batch(
    target: &Path,
    asset: &Asset,
    grid: Grid,
    padding: GridPadding,
    clips: &[NamedSpriteClip],
    atlas_page_size: Option<u32>,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<()> {
    run.control.check()?;
    let image = media::decode(asset)?;
    let frames = grid.frames_with_padding(image.width(), image.height(), padding)?;
    let animations = sprite_animations(clips, frames.len() as u32, run.control)?;
    let used: BTreeSet<_> = animations
        .iter()
        .flat_map(|clip| clip.indices.iter().copied())
        .collect();
    run.progress.total = Some(used.len());
    let (exported, atlas_pages) = if let Some(maximum) = atlas_page_size {
        let atlas = write_godot_atlas(target, &image, &frames, &used, maximum, run)?;
        godot_sprite::write(
            target,
            &animations,
            godot_sprite::FrameTextures::Atlas {
                pages: &atlas.pages,
                regions: &atlas.regions,
            },
            frames[0].height,
            run.control,
        )?;
        (atlas.entries, atlas.pages)
    } else {
        let directory = prepare_folder(target, "Animations")?;
        let mut exported = Vec::with_capacity(used.len());
        for &index in &used {
            run.control.check()?;
            let mut entry =
                write_sprite_frame(&directory, &image, frames[index as usize], index, run)?;
            entry["source_index"] = json!(index);
            exported.push(entry);
        }
        godot_sprite::write(
            target,
            &animations,
            godot_sprite::FrameTextures::Files(&used),
            frames[0].height,
            run.control,
        )?;
        (exported, Vec::new())
    };
    let mut manifest = json!({
        "schema_version": match atlas_pages.len() { 0 => 2, 1 => 3, _ => 4 }, "source": asset.origin.display(), "asset_id": asset.id,
        "rows": grid.rows, "columns": grid.columns, "order": "row-major",
        "frames": exported, "clips": animations,
        "godot": {"sprite_frames": godot_sprite::FRAMES, "scene": godot_sprite::SCENE},
    });
    match atlas_pages.as_slice() {
        [] => {}
        [page] => manifest["atlas"] = json!(page),
        pages => manifest["atlases"] = json!(pages),
    }
    if padding != GridPadding::default() {
        manifest["padding"] = json!(padding);
    }
    write_json(&target.join("manifest.json"), &manifest, run.control)
}

struct GodotAtlas {
    entries: Vec<Value>,
    regions: BTreeMap<u32, godot_sprite::AtlasRegion>,
    pages: Vec<godot_sprite::AtlasPage>,
}

fn write_godot_atlas(
    target: &Path,
    image: &RgbaImage,
    frames: &[media::Frame],
    used: &BTreeSet<u32>,
    maximum: u32,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<GodotAtlas> {
    ensure!(
        fs::symlink_metadata(target)?.is_dir(),
        "Thư mục xuất không hợp lệ"
    );
    let [width, height] = [frames[0].width, frames[0].height];
    ensure!(
        GODOT_ATLAS_PAGE_SIZES.contains(&maximum),
        "Giới hạn trang atlas không hợp lệ"
    );
    ensure!(width <= maximum && height <= maximum,
        "Khung {width} × {height} px vượt giới hạn trang {maximum} px. Hãy chọn kích thước trang lớn hơn");
    let max_columns = maximum / width;
    let max_rows = maximum / height;
    let row_capacity = |columns| {
        let row_pixels = u64::from(columns * width) * u64::from(height);
        max_rows.min((media::MAX_IMAGE_AREA / row_pixels) as u32)
    };
    let capacity = (1..=max_columns)
        .map(|columns| columns * row_capacity(columns))
        .max()
        .filter(|&value| value > 0)
        .ok_or_else(|| anyhow!("Khung vượt giới hạn diện tích của PNG"))?;
    let count = used.len() as u32;
    let page_count = count.div_ceil(capacity);
    let mut regions = BTreeMap::new();
    let mut entries = Vec::with_capacity(used.len());
    let mut pages = Vec::with_capacity(page_count as usize);
    let mut indices = used.iter().copied();
    for page in 0..page_count {
        run.control.check()?;
        let length = (count - page * capacity).min(capacity);
        let columns = (1..=length.min(max_columns))
            .filter(|&columns| length.div_ceil(columns) <= row_capacity(columns))
            .min_by_key(|&columns| {
                let w = columns * width;
                let h = length.div_ceil(columns) * height;
                (w.max(h), w * h)
            })
            .ok_or_else(|| anyhow!("Không xếp được các khung trong trang atlas"))?;
        let [atlas_width, atlas_height] = [columns * width, length.div_ceil(columns) * height];
        let path = if page_count == 1 {
            "SpriteAtlas.png".to_owned()
        } else {
            format!("SpriteAtlas-{:03}.png", page + 1)
        };
        let mut sheet = RgbaImage::new(atlas_width, atlas_height);
        for (slot, index) in (0u32..).zip(indices.by_ref().take(length as usize)) {
            run.control.check()?;
            let source = frames[index as usize];
            let rect = media::Frame {
                x: (slot % columns) * width,
                y: (slot / columns) * height,
                width,
                height,
            };
            let pixels = media::frame_image(image, source);
            image::imageops::replace(&mut sheet, &pixels, i64::from(rect.x), i64::from(rect.y));
            let mut entry = sprite_frame_metadata(&path, source, &pixels);
            entry["source_index"] = json!(index);
            entry["atlas_rect"] = json!([rect.x, rect.y, rect.width, rect.height]);
            entries.push(entry);
            regions.insert(
                index,
                godot_sprite::AtlasRegion {
                    page: page as usize,
                    rect,
                },
            );
            run.progress.done += 1;
            run.change(format!("{path} · khung {}", index + 1));
        }
        let (sha256, bytes) = write_png(&target.join(&path), sheet, run.control)?;
        run.progress.bytes += bytes;
        pages.push(godot_sprite::AtlasPage {
            path,
            width: atlas_width,
            height: atlas_height,
            sha256,
        });
    }
    Ok(GodotAtlas {
        entries,
        regions,
        pages,
    })
}

fn write_sprite_frame(
    directory: &Path,
    image: &RgbaImage,
    frame: media::Frame,
    index: u32,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<Value> {
    let filename = format!("frame-{index:05}.png");
    let pixels = media::frame_image(image, frame);
    let mut entry = sprite_frame_metadata(&format!("Animations/{filename}"), frame, &pixels);
    let (sha256, bytes) = atomic(&directory.join(&filename), run.control, None, |file| {
        Format::Png.encode(pixels, file)
    })?;
    run.progress.done += 1;
    run.progress.bytes += bytes;
    run.change(filename.clone());
    entry["sha256"] = json!(sha256);
    Ok(entry)
}

fn sprite_frame_metadata(path: &str, frame: media::Frame, pixels: &RgbaImage) -> Value {
    json!({
        "path": path,
        "source_rect": [frame.x, frame.y, frame.width, frame.height],
        "pivot": [frame.width as f64 / 2.0, frame.height],
        "bounding_box": media::image_edit::alpha_bounds(pixels),
    })
}

fn write_json(path: &Path, value: &Value, control: &Control) -> Result<()> {
    atomic(path, control, None, |file| {
        serde_json::to_writer_pretty(&mut *file, value)?;
        file.write_all(b"\n")?;
        Ok(())
    })?;
    Ok(())
}
