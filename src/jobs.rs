use crate::{
    catalog::{self, Asset, Group},
    media::{self, Format, Grid},
    source::{self, ScanItem},
};
use anyhow::{anyhow, ensure, Result};
use image::{Rgba, RgbaImage};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

pub const PENDING: &str = "pending_job";
pub const LAST_RUN: &str = "last_run";

#[derive(Debug, Serialize, Deserialize)]
pub enum Job {
    Scan {
        roots: Vec<PathBuf>,
    },
    Export {
        target: PathBuf,
        assets: Vec<Asset>,
        format: Format,
    },
    Sprites {
        target: PathBuf,
        asset: Box<Asset>,
        grid: Grid,
    },
    Hash {
        assets: Vec<Asset>,
    },
    Backup {
        destination: PathBuf,
    },
    Prune,
}

impl Job {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Scan { .. } => "Quét nguồn",
            Self::Export { .. } => "Xuất tài nguyên",
            Self::Sprites { .. } => "Tách khung sprite",
            Self::Hash { .. } => "Tính SHA-256",
            Self::Backup { .. } => "Sao lưu thư viện",
            Self::Prune => "Dọn mục mất nguồn",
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<ManifestFile>,
}

#[derive(Serialize)]
struct ManifestFile {
    uri: String,
    path: Option<String>,
    sha256: Option<String>,
    bytes: Option<u64>,
    error: Option<String>,
}

struct Run<'a, F> {
    control: &'a Control,
    notify: F,
    started: Instant,
    last_update: Option<Instant>,
    progress: Progress,
    log: Vec<String>,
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
    fn warn(&mut self, message: String) {
        self.progress.warnings += 1;
        if self.log.len() < 1000 {
            self.log.push(message.clone());
        }
        self.change(message);
    }
}

pub fn output_dir(parent: &Path) -> Result<PathBuf> {
    Ok(tempfile::Builder::new()
        .prefix("GameAssets-")
        .tempdir_in(parent)?
        .keep())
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
    };
    let mut output = None;
    let result = match job {
        Job::Scan { roots } => scan(db, roots, &mut run),
        Job::Export {
            target,
            assets,
            format,
        } => {
            output = Some(target.clone());
            export(db, target, assets, *format, &mut run)
        }
        Job::Sprites {
            target,
            asset,
            grid,
        } => {
            output = Some(target.clone());
            sprites(target, asset, *grid, &mut run)
        }
        Job::Hash { assets } => hash(db, assets, &mut run),
        Job::Backup { destination } => {
            run.change("Đang sao chép thư viện".to_owned());
            catalog::backup(db, destination).map(|path| {
                run.progress.done = 1;
                run.progress.bytes = fs::metadata(&path).map_or(0, |m| m.len());
                output = Some(path);
            })
        }
        Job::Prune => {
            let control = run.control;
            catalog::remove_missing(db, || control.check()).map(|removed| {
                run.progress.done = removed;
                run.change(format!("Đã xóa {removed} mục mất nguồn"));
            })
        }
    };
    let cancelled = control.mode() == Mode::Cancelled;
    if let Err(error) = result {
        if !cancelled {
            return Err(error);
        }
    }
    if run.progress.warnings > run.log.len() {
        run.log.push(format!(
            "Đã lược {} mục nhật ký trong giao diện",
            run.progress.warnings - run.log.len()
        ));
    }
    run.progress.elapsed_ms = run.started.elapsed().as_millis();
    Ok(Summary {
        title: job.label().to_owned(),
        progress: run.progress,
        output,
        log: run.log,
        cancelled,
    })
}

fn scan(db: &Connection, roots: &[PathBuf], run: &mut Run<impl FnMut(Progress)>) -> Result<()> {
    let control = run.control;
    let seen = catalog::next_scan(db)?;
    let mut batch = Vec::with_capacity(64);
    let mut root = String::new();
    let mut scanned = Vec::new();
    let mut skipped = Vec::new();
    let result = source::scan(
        roots,
        |entry| {
            match entry {
                ScanItem::Root(path) => {
                    root = path.display().to_string();
                    scanned.push(path);
                }
                ScanItem::Asset(asset) => {
                    run.progress.done += 1;
                    if matches!(asset.origin, catalog::Origin::File(_)) {
                        run.progress.bytes = run.progress.bytes.saturating_add(asset.size);
                    }
                    run.change(asset.name.clone());
                    batch.push((root.clone(), asset));
                    if batch.len() == 64 {
                        flush(db, &mut batch, seen)?;
                    }
                }
                ScanItem::Warning(warning) => run.warn(warning),
                ScanItem::Skipped(path) => skipped.push(path),
            }
            Ok(())
        },
        || control.check(),
    );
    // Luôn ghi lô cuối, kể cả khi quét dừng giữa chừng.
    let flushed = flush(db, &mut batch, seen);
    result?;
    flushed?;
    let removed = catalog::remove_unseen(db, &scanned, seen, &skipped)?;
    if removed > 0 {
        run.log.push(format!(
            "Đã xóa {removed} mục không còn trong nguồn đã quét"
        ));
    }
    Ok(())
}

fn flush(db: &Connection, batch: &mut Vec<(String, Asset)>, seen: i64) -> Result<()> {
    if batch.is_empty() {
        return Ok(());
    }
    let transaction = db.unchecked_transaction()?;
    for (root, asset) in batch.iter() {
        catalog::put(&transaction, asset, root, seen)?;
    }
    transaction.commit()?;
    batch.clear();
    Ok(())
}

fn hash(db: &Connection, assets: &[Asset], run: &mut Run<impl FnMut(Progress)>) -> Result<()> {
    run.progress.total = Some(assets.len());
    let mut archives = source::Archives::default();
    for asset in assets {
        run.control.check()?;
        match source::copy_and_hash_with(asset, io::sink(), || run.control.check(), &mut archives) {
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

fn digest(reader: &mut File, check: &Control) -> Result<String> {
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

/// Ghi vào tệp và tính SHA-256 cùng lúc, để không phải đọc lại tệp vừa ghi.
struct Hashing<'a> {
    file: &'a mut File,
    hash: Sha256,
    bytes: u64,
}

impl Write for Hashing<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let n = self.file.write(data)?;
        self.hash.update(&data[..n]);
        self.bytes += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn atomic(
    path: &Path,
    check: &Control,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<(String, u64)> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow!("Không có thư mục đầu ra"))?;
    let mut stage = tempfile::Builder::new()
        .prefix(".studio-")
        .tempfile_in(dir)?;
    let mut writer = Hashing {
        file: stage.as_file_mut(),
        hash: Sha256::new(),
        bytes: 0,
    };
    write(&mut writer)?;
    writer.flush()?;
    let (sha256, bytes) = (format!("{:x}", writer.hash.finalize()), writer.bytes);
    check.check()?;
    stage.as_file().sync_all()?;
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

/// Mã hóa ảnh vào bộ nhớ (bộ mã hóa cần Seek) rồi ghi ra luồng.
fn encode_to(format: Format, pixels: RgbaImage, output: &mut dyn Write) -> Result<()> {
    let mut buffer = Cursor::new(Vec::new());
    format.encode(pixels, &mut buffer)?;
    output.write_all(buffer.get_ref())?;
    Ok(())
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

fn export(
    db: &Connection,
    target: &Path,
    assets: &[Asset],
    format: Format,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<()> {
    run.progress.total = Some(assets.len());
    let mut entries = Vec::with_capacity(assets.len());
    let mut archives = source::Archives::default();
    for asset in assets {
        run.control.check()?;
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
            dependencies: Vec::new(),
            license: None,
            files: Vec::new(),
        };
        if asset.group == Group::Model && matches!(asset.format.as_str(), "GLTF" | "GLB") {
            match crate::model::inspect_with(asset, &mut archives) {
                Ok(info) => {
                    let mut unique = HashSet::new();
                    entry.dependencies = info["dependencies"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|uri| unique.insert(*uri))
                        .map(str::to_owned)
                        .collect();
                }
                Err(error) => run.warn(format!(
                    "{}: Không đọc được metadata mô hình: {error:#}",
                    asset.name
                )),
            }
        }
        let convert = asset.group == Group::Image && format != Format::Original;
        let base = if let Some(extension) = format.extension().filter(|_| convert) {
            entry.format = format.label().to_owned();
            let stem = asset
                .name
                .rsplit_once('.')
                .map_or(asset.name.as_str(), |(stem, _)| stem);
            format!("{}.{}", safe_name(stem), extension)
        } else {
            safe_name(&asset.name)
        };
        let prefix = &asset.id[..asset.id.len().min(20)];
        let folder = entry.group.folder();
        // Mô hình có tệp phụ được xuất vào thư mục riêng, giữ tên gốc và đường dẫn tương đối.
        let bundle = (!entry.dependencies.is_empty()).then(|| format!("{prefix}-{base}"));
        let relative = match &bundle {
            Some(bundle) => format!("{folder}/{bundle}/{base}"),
            None => format!("{folder}/{prefix}-{base}"),
        };
        let operation = (|| -> Result<(String, u64)> {
            let mut directory = prepare_folder(target, folder)?;
            if let Some(bundle) = &bundle {
                directory = prepare_folder(&directory, bundle)?;
            }
            let file = relative.rsplit('/').next().unwrap_or(&base);
            atomic(&directory.join(file), run.control, |staged| {
                if convert {
                    encode_to(format, media::decode_with(asset, &mut archives)?, staged)?;
                } else {
                    source::copy_and_hash_with(
                        asset,
                        staged,
                        || run.control.check(),
                        &mut archives,
                    )?;
                }
                Ok(())
            })
        })();
        if let (Some(bundle), Ok(_)) = (&bundle, &operation) {
            let directory = target.join(folder).join(bundle);
            for uri in &entry.dependencies {
                run.control.check()?;
                let file = export_dependency(asset, uri, &directory, run.control, &mut archives);
                let file = match file {
                    Ok(file) => file,
                    Err(error) if run.control.mode() != Mode::Cancelled => {
                        run.warn(format!("{}: tệp phụ {uri}: {error:#}", asset.name));
                        ManifestFile {
                            uri: uri.clone(),
                            path: None,
                            sha256: None,
                            bytes: None,
                            error: Some(format!("{error:#}")),
                        }
                    }
                    Err(error) => return Err(error),
                };
                if let Some(bytes) = file.bytes {
                    run.progress.bytes = run.progress.bytes.saturating_add(bytes);
                }
                entry.files.push(ManifestFile {
                    path: file.path.map(|path| format!("{folder}/{bundle}/{path}")),
                    ..file
                });
            }
        }
        match operation {
            Ok((sha256, bytes)) => {
                if !convert {
                    catalog::set_hash(db, &asset.id, &sha256)?;
                }
                entry.path = Some(relative);
                entry.sha256 = Some(sha256);
                entry.bytes = Some(bytes);
                run.progress.bytes = run.progress.bytes.saturating_add(bytes);
            }
            Err(error) if run.control.mode() != Mode::Cancelled => {
                entry.error = Some(format!("{error:#}"));
                run.warn(format!("{}: {error:#}", asset.name));
            }
            Err(error) => return Err(error),
        }
        run.progress.done += 1;
        run.change(asset.name.clone());
        entries.push(entry);
    }
    ensure!(
        fs::symlink_metadata(target)?.is_dir(),
        "Thư mục xuất không hợp lệ"
    );
    let manifest = json!({"schema_version": 1, "assets": entries});
    write_json(&target.join("manifest.json"), &manifest, run.control)
}

fn export_dependency(
    asset: &Asset,
    uri: &str,
    directory: &Path,
    control: &Control,
    archives: &mut source::Archives,
) -> Result<ManifestFile> {
    let relative = crate::model::dependency_path(uri)?;
    let mut folder = directory.to_owned();
    let parts: Vec<_> = relative.components().collect();
    let (file, parents) = parts
        .split_last()
        .ok_or_else(|| anyhow!("Đường dẫn tệp phụ rỗng"))?;
    for part in parents {
        folder = prepare_folder(&folder, &part.as_os_str().to_string_lossy())?;
    }
    let data = crate::model::read_dependency(asset, uri, crate::model::DEPENDENCY_LIMIT, archives)?;
    let (sha256, bytes) = atomic(&folder.join(file.as_os_str()), control, |staged| {
        staged.write_all(&data)?;
        Ok(())
    })?;
    let path = parts
        .iter()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    Ok(ManifestFile {
        uri: uri.to_owned(),
        path: Some(path),
        sha256: Some(sha256),
        bytes: Some(bytes),
        error: None,
    })
}

fn sprites(
    target: &Path,
    asset: &Asset,
    grid: Grid,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<()> {
    run.control.check()?;
    let image = media::decode(asset)?;
    let frames = grid.frames(image.width(), image.height())?;
    run.progress.total = Some(frames.len());
    let mut manifest = Vec::with_capacity(frames.len());
    let directory = prepare_folder(target, "Animations")?;
    for (index, frame) in frames.iter().copied().enumerate() {
        run.control.check()?;
        let filename = format!("frame-{index:05}.png");
        let pixels = media::frame_image(&image, frame);
        let bounds = bounding_box(&pixels);
        let (sha256, bytes) = atomic(&directory.join(&filename), run.control, |file| {
            encode_to(Format::Png, pixels, file)
        })?;
        manifest.push(json!({
            "index": index, "path": format!("Animations/{filename}"),
            "source_rect": [frame.x, frame.y, frame.width, frame.height],
            "pivot": [frame.width as f64 / 2.0, frame.height],
            "bounding_box": bounds, "time_seconds": index as f64 / f64::from(grid.fps),
            "duration_seconds": 1.0 / f64::from(grid.fps), "sha256": sha256,
        }));
        run.progress.done += 1;
        run.progress.bytes += bytes;
        run.change(filename);
    }
    let value = json!({"schema_version": 1, "source": asset.origin.display(),
        "asset_id": asset.id, "clip": asset.name, "fps": grid.fps, "frames": manifest,
        "columns": grid.columns, "rows": grid.rows, "order": "row-major"});
    write_json(&target.join("manifest.json"), &value, run.control)
}

fn bounding_box(image: &RgbaImage) -> Option<[u32; 4]> {
    let (mut x1, mut y1, mut x2, mut y2) = (image.width(), image.height(), 0, 0);
    for (x, y, Rgba([_, _, _, alpha])) in image.enumerate_pixels() {
        if *alpha > 0 {
            x1 = x1.min(x);
            y1 = y1.min(y);
            x2 = x2.max(x + 1);
            y2 = y2.max(y + 1);
        }
    }
    (x1 < x2).then(|| [x1, y1, x2 - x1, y2 - y1])
}

fn write_json(path: &Path, value: &Value, control: &Control) -> Result<()> {
    atomic(path, control, |file| {
        serde_json::to_writer_pretty(&mut *file, value)?;
        file.write_all(b"\n")?;
        Ok(())
    })?;
    Ok(())
}
