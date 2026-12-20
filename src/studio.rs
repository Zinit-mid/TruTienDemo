use crate::model_view::{self, Camera, Renderer};
use anyhow::Context;
use eframe::egui::{self, Color32, FontId, RichText, Sense, Stroke, Vec2};
use game_asset_studio::{
    catalog::{self, Asset, Group},
    jobs::{
        self, queue, Control, Job, Mode, Progress, Summary, XceProfile, XceRequest, XCE_PROFILES,
        XCE_RIG_TIERS,
    },
    media::{
        self, ColorKey, Format, GridLayout, GridPadding, ImageEdit, SpriteClipEdit, SpriteOrder,
        SpriteSetup,
    },
    model::{self, SpriteRenderClip, SpriteRenderOptions},
    source::{self, MpkScanReport},
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

const ACCENT: Color32 = Color32::from_rgb(91, 221, 182);
const SUBTLE: Color32 = Color32::from_rgb(155, 172, 196);
const NAVY: Color32 = Color32::from_rgb(17, 24, 38);
const PANEL: Color32 = Color32::from_rgb(23, 33, 50);
const OUTLINE: Color32 = Color32::from_rgb(48, 64, 86);

mod audio;
mod development;
mod game_picker;
mod library_restore;
mod task_queue;
mod thumbnails;
mod updater;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq)]
enum View {
    All,
    Favorites,
    Duplicates,
    InstalledGames,
    Development,
    Group(Group),
    Queue,
    Log,
    Settings,
    Formats,
}

impl View {
    fn title(self) -> &'static str {
        match self {
            Self::All => "Tất cả tài nguyên",
            Self::Favorites => "Yêu thích",
            Self::Duplicates => "Tệp trùng",
            Self::InstalledGames => "Game đã cài",
            Self::Development => "Game Development Studio",
            Self::Group(group) => group.label(),
            Self::Queue => "Hàng đợi tác vụ",
            Self::Log => "Nhật ký tác vụ",
            Self::Settings => "Cài đặt",
            Self::Formats => "Định dạng hỗ trợ",
        }
    }

    fn library(self) -> bool {
        !matches!(
            self,
            Self::Development
                | Self::InstalledGames
                | Self::Queue
                | Self::Log
                | Self::Settings
                | Self::Formats
        )
    }
}

#[derive(Serialize, Deserialize)]
struct Settings {
    dark: bool,
    scale: f32,
    format: Format,
    #[serde(default)]
    scan_all_files: bool,
    #[serde(default)]
    source_folder: Option<PathBuf>,
    #[serde(default)]
    godot_atlas: bool,
    #[serde(default)]
    godot_atlas_page_size: Option<u32>,
    #[serde(default)]
    hide_thumbnails: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    xce_cli: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: true,
            scale: 1.0,
            format: Format::Original,
            scan_all_files: false,
            source_folder: None,
            godot_atlas: false,
            godot_atlas_page_size: None,
            hide_thumbnails: false,
            xce_cli: None,
        }
    }
}

enum TaskEvent {
    Progress(Progress),
    Done(Result<Summary, String>),
}

struct Worker {
    control: Arc<Control>,
    title: String,
    updates: mpsc::Receiver<TaskEvent>,
}

enum Loaded {
    Picture {
        size: [u32; 2],
        preview: egui::ColorImage,
        gpu_downscaled: bool,
    },
    Model(model::Model),
    Audio(media::audio::Pcm),
    Text(String),
}

struct Picture {
    size: [u32; 2],
    texture: egui::TextureHandle,
    gpu_downscaled: bool,
}

enum Preview {
    None,
    Loading,
    Picture(Picture),
    Model(model::Model),
    Audio(media::audio::Pcm),
    Text(String),
    Error(String),
}

type PreviewEvent = (u64, Result<Option<Loaded>, String>);

enum SpriteSetupAction {
    Save([u32; 2]),
    Reload([u32; 2]),
}

enum SpriteExport {
    Frames,
    Godot,
    Bevy,
}

pub struct Studio {
    db: Option<Connection>,
    db_path: PathBuf,
    restore_task: Option<library_restore::RestoreTask>,
    game_picker: game_picker::GamePicker,
    updater: updater::Updater,
    _instance: Option<File>,
    startup_error: Option<String>,
    assets: Vec<Asset>,
    source_folders: BTreeSet<PathBuf>,
    mpk_filter: Option<MpkScanReport>,
    view: View,
    visible: Vec<usize>,
    rebuild: bool,
    filter: String,
    sort_by_size: bool,
    selected: HashSet<String>,
    focused: Option<usize>,
    photo: Preview,
    serial: u64,
    preview_tx: mpsc::Sender<PreviewEvent>,
    preview_rx: mpsc::Receiver<PreviewEvent>,
    waiting_preview: Option<(u64, Asset)>,
    preview_busy: bool,
    thumbnails: thumbnails::Thumbnails,
    audio_player: audio::Player,
    motion: MotionPlayer,
    model_sprite: SpriteRenderOptions,
    model_sprite_clips: BTreeMap<usize, bool>,
    camera: Camera,
    model_renderer: Result<Arc<std::sync::Mutex<Renderer>>, String>,
    solid_model: bool,
    sprite: SpriteSetup,
    image_edit: ImageEdit,
    sprite_edit: Option<SpriteClipEdit>,
    restore_sprite_on_preview: bool,
    sprite_mode: bool,
    show_sprite_grid: bool,
    sprite_grid_anchor: Option<(GridLayout, u32)>,
    frame: u32,
    playback: Option<(Instant, u32)>,
    settings: Settings,
    job: Option<Worker>,
    suspended: Option<Job>,
    waiting_jobs: Vec<queue::Waiting>,
    completed_jobs: Vec<queue::Completed>,
    queue_paused: bool,
    progress: Progress,
    summary: Option<Summary>,
    last_mpk_scan: Option<Summary>,
    show_mpk_scan: bool,
    xce_profile: XceProfile,
    xce_rig_bones: u32,
    message: String,
}

impl Studio {
    pub fn new(ctx: &egui::Context, gl: Option<&eframe::glow::Context>, dir: PathBuf) -> Self {
        install_font(ctx);
        let db_path = dir.join("thu-vien.sqlite3");
        let result = (|| -> anyhow::Result<(Connection, File)> {
            fs::create_dir_all(&dir)?;
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(dir.join("studio.lock"))?;
            lock.try_lock()
                .map_err(|_| anyhow::anyhow!("Thư viện đang được sử dụng bởi một cửa sổ khác"))?;
            Ok((catalog::database(&db_path)?, lock))
        })();
        let (db, instance, startup_error) = match result {
            Ok((connection, lock)) => (Some(connection), Some(lock), None),
            Err(error) => (None, None, Some(format!("{error:#}"))),
        };
        let mut message = String::new();
        let state = match db.as_ref().map(library_restore::LibraryState::read) {
            Some(Ok(state)) => state,
            Some(Err(error)) => {
                message = format!("Không đọc được thư viện: {error:#}");
                library_restore::LibraryState::default()
            }
            None => library_restore::LibraryState::default(),
        };
        let queue_paused = state.suspended.is_none() && !state.waiting_jobs.is_empty();
        apply_theme(ctx, &state.settings);
        let (preview_tx, preview_rx) = mpsc::channel();
        Self {
            db,
            db_path,
            restore_task: None,
            game_picker: game_picker::GamePicker::default(),
            updater: updater::Updater::default(),
            _instance: instance,
            startup_error,
            assets: state.assets,
            source_folders: state.source_folders,
            mpk_filter: None,
            view: View::All,
            visible: Vec::new(),
            rebuild: true,
            filter: String::new(),
            sort_by_size: false,
            selected: HashSet::new(),
            focused: None,
            photo: Preview::None,
            serial: 0,
            preview_tx,
            preview_rx,
            waiting_preview: None,
            preview_busy: false,
            thumbnails: thumbnails::Thumbnails::new(ctx),
            audio_player: audio::Player::default(),
            motion: MotionPlayer::default(),
            model_sprite: SpriteRenderOptions::default(),
            model_sprite_clips: BTreeMap::new(),
            camera: Camera::default(),
            model_renderer: gl
                .ok_or_else(|| "Thiếu OpenGL".to_owned())
                .and_then(Renderer::new)
                .map(|renderer| Arc::new(std::sync::Mutex::new(renderer))),
            solid_model: true,
            sprite: SpriteSetup::default(),
            image_edit: ImageEdit::default(),
            sprite_edit: None,
            restore_sprite_on_preview: false,
            sprite_mode: false,
            show_sprite_grid: false,
            sprite_grid_anchor: None,
            frame: 0,
            playback: None,
            settings: state.settings,
            job: None,
            suspended: state.suspended,
            waiting_jobs: state.waiting_jobs,
            completed_jobs: state.completed_jobs,
            queue_paused,
            progress: Progress::default(),
            summary: state.summary,
            last_mpk_scan: state.last_mpk_scan,
            show_mpk_scan: false,
            xce_profile: XceProfile::RealFemale,
            xce_rig_bones: 56,
            message,
        }
    }

    pub fn open_inputs(&mut self, roots: Vec<PathBuf>, ctx: &egui::Context) {
        self.select_roots(roots, ctx);
    }

    fn set_view(&mut self, view: View) {
        if view != self.view {
            self.view = view;
            self.rebuild = true;
        }
    }

    fn select_roots(&mut self, roots: Vec<PathBuf>, ctx: &egui::Context) {
        if roots.is_empty() || !self.can_submit() {
            return;
        }
        if self.mpk_filter.is_some() {
            self.set_mpk_filter(None);
        }
        if self.settings.scan_all_files || !roots.iter().any(|path| path.is_dir()) {
            self.set_source_folder(None, ctx);
            self.start(Job::Scan { roots }, ctx);
            return;
        }
        let folder = match roots.as_slice() {
            [root] => root.canonicalize().ok(),
            _ => None,
        };
        self.set_view(View::All);
        self.set_source_folder(folder, ctx);
        self.filter.clear();
        self.start(Job::ScanGame { roots }, ctx);
    }

    fn set_source_folder(&mut self, folder: Option<PathBuf>, ctx: &egui::Context) {
        if self.settings.source_folder != folder {
            self.settings.source_folder = folder;
            self.set_mpk_filter(None);
            self.save_settings(ctx);
        }
    }

    fn set_mpk_filter(&mut self, report: Option<MpkScanReport>) {
        self.mpk_filter = report;
        self.selected.clear();
        self.focused = None;
        self.request_preview();
        self.rebuild = true;
    }

    fn in_source(&self, asset: &Asset) -> bool {
        asset.in_source_folder(self.settings.source_folder.as_deref())
            && self
                .mpk_filter
                .as_ref()
                .is_none_or(|report| report.contains(asset))
    }

    fn launch_worker(&mut self, request: Job, ctx: &egui::Context) {
        self.progress = Progress::default();
        self.message.clear();
        let control = Arc::new(Control::default());
        let worker_control = Arc::clone(&control);
        let db_path = self.db_path.clone();
        let context = ctx.clone();
        let title = request.label().to_owned();
        let (tx, updates) = mpsc::channel();
        thread::spawn(move || {
            let result = (|| -> anyhow::Result<Summary> {
                let db =
                    catalog::database(&db_path).context("Không mở được thư viện cho tác vụ")?;
                let summary = jobs::execute(&db, &request, &worker_control, |progress| {
                    let _ = tx.send(TaskEvent::Progress(progress));
                    context.request_repaint();
                })?;
                jobs::persist_summary(&db, &summary).context("Không lưu được kết quả tác vụ")?;
                Ok(summary)
            })();
            let _ = tx.send(TaskEvent::Done(result.map_err(|err| format!("{err:#}"))));
            context.request_repaint();
        });
        self.job = Some(Worker {
            control,
            title,
            updates,
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.poll_restore(ctx);
        let mut finished = None;
        if let Some(worker) = &self.job {
            loop {
                match worker.updates.try_recv() {
                    Ok(TaskEvent::Progress(progress)) => self.progress = progress,
                    Ok(TaskEvent::Done(result)) => {
                        finished = Some(result);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        finished = Some(Err("Luồng xử lý đã dừng".to_owned()));
                        break;
                    }
                }
            }
        }
        if let Some(result) = finished {
            self.job = None;
            let mut imported_asset = None;
            let mut imported_folder = None;
            match result {
                Ok(summary) => {
                    if !summary.cancelled {
                        imported_asset.clone_from(&summary.imported_asset);
                        imported_folder.clone_from(&summary.imported_folder);
                    }
                    let replaced_by_other_job = summary.mpk_results.is_empty();
                    let previous = self.summary.replace(summary);
                    if let Some(scan) = previous
                        .filter(|summary| replaced_by_other_job && !summary.mpk_results.is_empty())
                    {
                        self.last_mpk_scan = Some(scan);
                    }
                    self.show_mpk_scan = false;
                }
                Err(error) => {
                    self.message = error;
                    if let Some(db) = &self.db {
                        match catalog::get_state(db, jobs::PENDING) {
                            Ok(suspended) => self.suspended = suspended,
                            Err(error) => {
                                self.queue_paused = true;
                                self.message
                                    .push_str(&format!(" · Không đọc được tác vụ: {error:#}"));
                            }
                        }
                    }
                }
            }
            if imported_asset.is_some() || imported_folder.is_some() {
                self.set_source_folder(imported_folder, ctx);
                self.set_mpk_filter(None);
                self.filter.clear();
                self.set_view(View::All);
            }
            if let Some(db) = &self.db {
                match queue::completed(db) {
                    Ok(completed) => self.completed_jobs = completed,
                    Err(error) => {
                        self.message = format!("Không tải được kết quả tác vụ: {error:#}")
                    }
                }
                let focused_id = self.focused.map(|i| self.assets[i].id.clone());
                match catalog::source_folders(db) {
                    Ok(folders) => self.source_folders = folders,
                    Err(error) => self.message = format!("Không tải được thư mục nguồn: {error:#}"),
                }
                match catalog::assets(db) {
                    Ok(assets) => {
                        self.assets = assets;
                        self.focused = focused_id
                            .and_then(|id| self.assets.iter().position(|asset| asset.id == id));
                        self.rebuild = true;
                        let keep_sprite_mode = self.sprite_mode && self.focused.is_some();
                        self.request_preview();
                        self.sprite_mode = keep_sprite_mode;
                        if let Some(index) = imported_asset
                            .and_then(|id| self.assets.iter().position(|asset| asset.id == id))
                        {
                            self.focus(index);
                        }
                    }
                    Err(error) => self.message = format!("Không tải lại được thư viện: {error:#}"),
                }
            }
            self.advance_queue(ctx);
        }
        while let Ok((serial, result)) = self.preview_rx.try_recv() {
            self.preview_busy = false;
            if serial != self.serial {
                continue;
            }
            let restore_sprite = std::mem::take(&mut self.restore_sprite_on_preview);
            self.photo = match result {
                Ok(Some(Loaded::Picture {
                    size,
                    preview,
                    gpu_downscaled,
                })) => {
                    if restore_sprite {
                        self.load_sprite_setup(size, false);
                    }
                    Preview::Picture(Picture {
                        size,
                        texture: ctx.load_texture(
                            "asset-preview",
                            preview,
                            egui::TextureOptions::NEAREST,
                        ),
                        gpu_downscaled,
                    })
                }
                Ok(Some(Loaded::Model(model))) => Preview::Model(model),
                Ok(Some(Loaded::Audio(clip))) => Preview::Audio(clip),
                Ok(Some(Loaded::Text(text))) => Preview::Text(text),
                Ok(None) => Preview::None,
                Err(error) => Preview::Error(error),
            };
        }
        if !self.preview_busy {
            if let Some((serial, asset)) = self.waiting_preview.take() {
                let sender = self.preview_tx.clone();
                let context = ctx.clone();
                self.preview_busy = true;
                thread::spawn(move || {
                    let result = std::panic::catch_unwind(|| load_preview(&asset))
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("Bộ đọc xem trước đã dừng")));
                    let _ = sender.send((serial, result.map_err(|err| format!("{err:#}"))));
                    context.request_repaint();
                });
            }
        }
    }

    fn request_preview(&mut self) {
        self.audio_player.stop();
        self.serial += 1;
        self.motion = MotionPlayer::default();
        self.model_sprite_clips.clear();
        self.model_sprite.anchor_node = None;
        self.playback = None;
        self.frame = 0;
        self.sprite_mode = false;
        self.sprite_grid_anchor = None;
        self.photo = if let Some(index) = self.focused {
            self.waiting_preview = Some((self.serial, self.assets[index].clone()));
            Preview::Loading
        } else {
            self.waiting_preview = None;
            Preview::None
        };
    }

    fn focus(&mut self, index: usize) {
        if self.focused != Some(index) {
            self.focused = Some(index);
            self.sprite = SpriteSetup::default();
            self.image_edit = ImageEdit::default();
            self.sprite_edit = None;
            self.restore_sprite_on_preview = true;
            self.request_preview();
        }
    }

    fn save_sprite_setup(&mut self, dimensions: [u32; 2]) {
        let (Some(db), Some(index)) = (&self.db, self.focused) else {
            return;
        };
        let id = &self.assets[index].id;
        self.message = match catalog::save_sprite_setup(db, id, dimensions, self.sprite.clone()) {
            Ok(()) => "Đã lưu cấu hình sprite cho ảnh này.".to_owned(),
            Err(error) => format!("Không lưu được cấu hình sprite: {error:#}"),
        };
    }

    fn load_sprite_setup(&mut self, dimensions: [u32; 2], manual: bool) {
        let (Some(db), Some(index)) = (&self.db, self.focused) else {
            return;
        };
        let id = &self.assets[index].id;
        match catalog::load_sprite_setup(db, id, dimensions) {
            Ok(Some(setup)) => {
                self.sprite = setup;
                self.sprite_edit = None;
                self.sprite_grid_anchor = None;
                self.sprite_mode = true;
                self.frame = 0;
                self.playback = None;
                if manual {
                    self.message = "Đã nạp cấu hình sprite đã lưu.".to_owned();
                }
            }
            Ok(None) if manual => {
                self.message = "Ảnh này chưa có cấu hình sprite đã lưu.".to_owned();
            }
            Ok(None) => {}
            Err(error) => self.message = format!("Không nạp được cấu hình sprite: {error:#}"),
        }
    }

    fn refresh_filter(&mut self) {
        if !self.rebuild {
            return;
        }
        let query = self.filter.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        let mut hashes = HashMap::new();
        if self.view == View::Duplicates {
            for asset in self.assets.iter().filter(|asset| self.in_source(asset)) {
                if let Some(hash) = &asset.sha256 {
                    *hashes.entry(hash.as_str()).or_insert(0) += 1;
                }
            }
        }
        self.visible = self
            .assets
            .iter()
            .enumerate()
            .filter_map(|(index, asset)| {
                if !self.in_source(asset) {
                    return None;
                }
                let in_view = match self.view {
                    View::Favorites => asset.favorite,
                    View::Duplicates => asset
                        .sha256
                        .as_deref()
                        .is_some_and(|v| hashes.get(v).copied().unwrap_or(0) > 1),
                    View::Group(group) => {
                        let displayed_group = if self.mpk_filter.is_some() {
                            asset.group
                        } else {
                            asset.group()
                        };
                        displayed_group == group
                            || (group == Group::Animation && displayed_group == Group::Image)
                    }
                    _ => true,
                };
                if !in_view {
                    return None;
                }
                if !words.is_empty() {
                    let content =
                        format!("{} {} {}", asset.name, asset.format, asset.origin.display())
                            .to_lowercase();
                    if !words.iter().all(|word| content.contains(word)) {
                        return None;
                    }
                }
                Some(index)
            })
            .collect();
        self.visible.sort_unstable_by(|a, b| {
            let (a, b) = (&self.assets[*a], &self.assets[*b]);
            if self.sort_by_size {
                b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name))
            } else if self.view == View::Duplicates {
                a.sha256.cmp(&b.sha256).then_with(|| a.name.cmp(&b.name))
            } else {
                a.name.cmp(&b.name)
            }
            .then_with(|| a.id.cmp(&b.id))
        });
        self.rebuild = false;
    }

    fn highlighted(&self) -> Vec<Asset> {
        if self.selected.is_empty() {
            self.focused
                .map(|index| &self.assets[index])
                .filter(|asset| self.in_source(asset))
                .map(|asset| vec![asset.clone()])
                .unwrap_or_default()
        } else {
            self.assets
                .iter()
                .filter(|asset| self.selected.contains(&asset.id) && self.in_source(asset))
                .cloned()
                .collect()
        }
    }

    fn begin_export(&mut self, ctx: &egui::Context) {
        self.choose_export_folder(self.highlighted(), self.settings.format, ctx);
    }

    fn begin_rar_extraction(&mut self, asset: Asset, ctx: &egui::Context) {
        if !self.can_submit() || !jobs::can_extract_rar(&asset) {
            return;
        }
        if let Some(parent) = rfd::FileDialog::new()
            .set_title("Chọn nơi lưu các tệp trích xuất")
            .pick_folder()
        {
            match jobs::output_dir(&parent) {
                Ok(target) => self.start(
                    Job::ExtractRar {
                        asset: Box::new(asset),
                        target,
                    },
                    ctx,
                ),
                Err(error) => {
                    self.message = format!("Không tạo được thư mục trích xuất: {error:#}")
                }
            }
        }
    }

    fn import_atlas(&mut self, ctx: &egui::Context, metadata: PathBuf, destination: PathBuf) {
        if !self.can_submit() {
            return;
        }
        match jobs::output_dir(&destination) {
            Ok(target) => self.start(Job::ImportAtlas { metadata, target }, ctx),
            Err(error) => self.message = format!("Không tạo được thư mục atlas: {error:#}"),
        }
    }

    fn choose_export_folder(&mut self, assets: Vec<Asset>, format: Format, ctx: &egui::Context) {
        if assets.is_empty() || !self.can_submit() {
            return;
        }
        if let Some(parent) = rfd::FileDialog::new()
            .set_title("Chọn thư mục xuất")
            .pick_folder()
        {
            match jobs::output_dir(&parent) {
                Ok(target) => self.start(
                    Job::Export {
                        target,
                        assets,
                        format,
                    },
                    ctx,
                ),
                Err(error) => self.message = format!("Không tạo được thư mục xuất: {error:#}"),
            }
        }
    }

    fn begin_sprites(&mut self, ctx: &egui::Context, export: SpriteExport, parent: PathBuf) {
        let Some(index) = self.focused else {
            return;
        };
        match jobs::output_dir(&parent) {
            Ok(target) => {
                let asset = Box::new(self.assets[index].clone());
                let grid = self.sprite.grid;
                let job = match export {
                    SpriteExport::Godot => Job::GodotSpriteBatch {
                        target,
                        asset,
                        grid,
                        padding: self.sprite.padding,
                        clips: self.sprite.animations.clone(),
                        atlas: self.settings.godot_atlas,
                        atlas_page_size: self.settings.godot_atlas_page_size,
                    },
                    SpriteExport::Bevy => Job::BevySpriteBatch {
                        target,
                        asset,
                        grid,
                        padding: self.sprite.padding,
                        clips: self.sprite.animations.clone(),
                    },
                    SpriteExport::Frames => Job::Sprites {
                        target,
                        asset,
                        grid,
                        padding: self.sprite.padding,
                        clip: self.sprite.clip.clone(),
                    },
                };
                self.start(job, ctx);
            }
            Err(error) => self.message = format!("Không tạo được thư mục xuất: {error:#}"),
        }
    }

    fn begin_model_sprites(&mut self, ctx: &egui::Context, parent: PathBuf) {
        let Some(index) = self.focused else {
            return;
        };
        match jobs::output_dir(&parent) {
            Ok(target) => {
                let options = SpriteRenderOptions {
                    clip: self.motion.clip,
                    looped: self.motion.repeat,
                    ..self.model_sprite
                };
                self.start(
                    Job::RenderModelSprites {
                        asset: Box::new(self.assets[index].clone()),
                        target,
                        options,
                        clips: self
                            .model_sprite_clips
                            .iter()
                            .map(|(&index, &looped)| SpriteRenderClip { index, looped })
                            .collect(),
                    },
                    ctx,
                );
            }
            Err(error) => self.message = format!("Không tạo được thư mục xuất: {error:#}"),
        }
    }

    fn sprite_batch_controls(
        &mut self,
        ui: &mut egui::Ui,
        valid_grid: bool,
    ) -> Option<SpriteExport> {
        let editing = self.sprite_edit.is_some();
        if let Some(edit) = &self.sprite_edit {
            ui.label(format!(
                "Đang sửa: {}",
                self.sprite.animations[edit.index()].clip.name
            ));
        }
        let name_valid = self
            .sprite
            .checked_animation_name(self.sprite_edit.as_ref())
            .is_ok();
        let mut apply = false;
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            apply = ui
                .add_enabled(
                    valid_grid && name_valid,
                    egui::Button::new(if editing {
                        "Cập nhật động tác"
                    } else {
                        "Thêm vào bộ chuyển động"
                    }),
                )
                .on_disabled_hover_text(
                    "Chọn đoạn khung hợp lệ và nhập tên chưa được động tác khác sử dụng.",
                )
                .clicked();
            if editing {
                cancel = ui.small_button("Hủy sửa").clicked();
            }
        });
        if apply {
            match self.sprite.save_animation(self.sprite_edit.as_ref()) {
                Ok(()) => {
                    self.sprite_edit = None;
                    ui.ctx().request_repaint();
                }
                Err(error) => self.message = error.to_string(),
            }
        }
        if cancel {
            if let Some(edit) = self.sprite_edit.take() {
                edit.cancel(&mut self.sprite);
                self.frame = 0;
                self.playback = None;
                self.sprite_grid_anchor = None;
                ui.ctx().request_repaint();
            }
        }
        if self.sprite.animations.is_empty() {
            return None;
        }

        let editing = self.sprite_edit.is_some();
        let mut changed = ui
            .checkbox(&mut self.settings.godot_atlas, "Xuất Godot dạng atlas")
            .on_hover_text("Gom các khung trong bộ vào ảnh atlas")
            .changed();
        if self.settings.godot_atlas {
            ui.horizontal_wrapped(|ui| {
                ui.label("Cạnh tối đa của trang");
                let limit = &mut self.settings.godot_atlas_page_size;
                egui::ComboBox::from_id_salt("godot-atlas-page-size")
                    .selected_text(
                        limit.map_or_else(|| "Tự động".to_owned(), |size| format!("{size} px")),
                    )
                    .show_ui(ui, |ui| {
                        changed |= ui.selectable_value(limit, None, "Tự động").changed();
                        for size in jobs::GODOT_ATLAS_PAGE_SIZES {
                            changed |= ui
                                .selectable_value(limit, Some(size), format!("{size} px"))
                                .changed();
                        }
                    });
            });
        }
        if changed {
            self.save_settings(ui.ctx());
        }
        let mut export = None;
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in [
                (SpriteExport::Godot, "Xuất bộ chuyển động Godot"),
                (SpriteExport::Bevy, "Xuất bộ chuyển động Bevy"),
            ] {
                if ui
                    .add_enabled(self.can_submit() && !editing, egui::Button::new(label))
                    .on_disabled_hover_text(
                        "Cập nhật hoặc hủy động tác đang sửa trước khi xuất cả bộ.",
                    )
                    .clicked()
                {
                    export = Some(kind);
                }
            }
        });
        let mut edit = None;
        let mut remove = None;
        for (index, saved) in self.sprite.animations.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                let range = saved.clip.frames.map_or_else(
                    || "Cả lưới".to_owned(),
                    |[first, last]| format!("Khung {first}–{last}"),
                );
                let mut summary = format!("{} · {range} · {} FPS", saved.clip.name, saved.fps);
                if saved.clip.order != SpriteOrder::Forward {
                    summary.push_str(" · ");
                    summary.push_str(sprite_order_label(saved.clip.order));
                }
                ui.label(summary);
                if ui
                    .add_enabled(!editing, egui::Button::new("Xem / Sửa").small())
                    .on_disabled_hover_text("Cập nhật hoặc hủy động tác đang sửa trước.")
                    .clicked()
                {
                    edit = Some(index);
                }
                if ui
                    .add_enabled(!editing, egui::Button::new("Bỏ").small())
                    .on_hover_text(&saved.clip.name)
                    .clicked()
                {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove {
            self.sprite.animations.remove(index);
        }
        if let Some(index) = edit {
            self.sprite_edit = self.sprite.start_animation_edit(index);
            self.frame = 0;
            self.playback = None;
            self.sprite_grid_anchor = None;
            ui.ctx().request_repaint();
        }
        export
    }

    fn save_settings(&mut self, ctx: &egui::Context) {
        if let Some(db) = &self.db {
            if let Err(error) = catalog::set_state(db, "settings", &self.settings) {
                self.message = format!("Không lưu được cài đặt: {error:#}");
            }
        }
        apply_theme(ctx, &self.settings);
    }

    fn header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(7.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("GAME ASSET STUDIO").size(19.0).strong());
                ui.separator();
                let ready = self.can_submit();
                if ui
                    .add_enabled(ready, egui::Button::new("+ Thư mục"))
                    .on_hover_text("Chọn thư mục cài game hoặc thư mục chứa tài nguyên")
                    .clicked()
                {
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title("Chọn thư mục cài game hoặc thư mục tài nguyên")
                        .pick_folder()
                    {
                        self.select_roots(vec![folder], ctx);
                    }
                }
                if ui
                    .add_enabled(ready, egui::Button::new("+ Tệp / Gói"))
                    .clicked()
                {
                    if let Some(paths) = rfd::FileDialog::new()
                        .set_title("Chọn tệp tài nguyên")
                        .pick_files()
                    {
                        self.select_roots(paths, ctx);
                    }
                }
                if ui
                    .add_enabled(ready, egui::Button::new("+ Atlas"))
                    .on_hover_text("Nhập TexturePacker JSON hoặc manifest atlas Game Asset Studio")
                    .clicked()
                {
                    if let Some((metadata, destination)) = rfd::FileDialog::new()
                        .set_title("Chọn JSON của atlas sprite")
                        .add_filter("JSON atlas", &["json"])
                        .pick_file()
                        .and_then(|metadata| {
                            rfd::FileDialog::new()
                                .set_title("Chọn thư mục lưu sheet đã phục hồi")
                                .pick_folder()
                                .map(|destination| (metadata, destination))
                        })
                    {
                        self.import_atlas(ctx, metadata, destination);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_export = ready && (!self.selected.is_empty() || self.focused.is_some());
                    let fill = if can_export {
                        ACCENT
                    } else {
                        ui.visuals().widgets.inactive.bg_fill
                    };
                    let title = if can_export {
                        RichText::new("Xuất tài nguyên").strong().color(NAVY)
                    } else {
                        RichText::new("Xuất tài nguyên")
                    };
                    if ui
                        .add_enabled(can_export, egui::Button::new(title).fill(fill))
                        .clicked()
                    {
                        self.begin_export(ctx);
                    }
                    let mut changed = false;
                    egui::ComboBox::from_id_salt("export-format")
                        .selected_text(self.settings.format.label())
                        .width(116.0)
                        .show_ui(ui, |ui| {
                            for format in Format::ALL {
                                changed |= ui
                                    .selectable_value(
                                        &mut self.settings.format,
                                        format,
                                        format.label(),
                                    )
                                    .on_hover_text(if format == Format::Auto {
                                        "Xuất ảnh sang PNG, Mesh Unity sang GLB và giữ tệp khác ở dạng gốc."
                                    } else {
                                        format.label()
                                    })
                                    .changed();
                            }
                        });
                    if changed {
                        self.save_settings(ctx);
                    }
                    let library =
                        (self.db.is_some() && self.job.is_none() && self.restore_task.is_none())
                            .then_some(self.db_path.as_path());
                    self.updater.show_header_button(ui, library);
                });
            });
            ui.add_space(7.0);
        });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("navigation")
            .default_width(218.0)
            .resizable(false)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(13.0);
                    section(ui, "THƯ VIỆN");
                    self.nav(ui, View::All);
                    self.nav(ui, View::Favorites);
                    self.nav(ui, View::Duplicates);
                    self.nav(ui, View::InstalledGames);
                    self.nav(ui, View::Development);
                    section(ui, "NHÓM TÀI NGUYÊN");
                    for group in Group::ALL {
                        self.nav(ui, View::Group(group));
                    }
                    section(ui, "ỨNG DỤNG");
                    self.nav(ui, View::Formats);
                    self.nav(ui, View::Queue);
                    self.nav(ui, View::Log);
                    self.nav(ui, View::Settings);
                    ui.add_space(14.0);
                });
            });
    }

    fn nav(&mut self, ui: &mut egui::Ui, view: View) {
        if ui
            .add_sized(
                [ui.available_width(), 24.0],
                egui::Button::new(view.title()).selected(self.view == view),
            )
            .clicked()
        {
            self.set_view(view);
        }
    }

    fn status(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            if let Some(error) = &self.startup_error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            if !self.message.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Đóng").clicked() {
                        self.message.clear();
                    }
                    ui.label(&self.message);
                });
            }
            if !self.waiting_jobs.is_empty()
                && ui
                    .small_button(format!("Hàng đợi ({})", self.waiting_jobs.len()))
                    .clicked()
            {
                self.set_view(View::Queue);
            }
            if let Some(worker) = &self.job {
                let control = &worker.control;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&worker.title).strong());
                    if let Some(total) = self.progress.total.filter(|n| *n > 0) {
                        let fraction = self.progress.done as f32 / total as f32;
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_width(168.0)
                                .show_percentage(),
                        );
                    }
                    ui.label(format!(
                        "{} mục · {} cảnh báo · {}",
                        self.progress.done,
                        self.progress.warnings,
                        byte_label(self.progress.bytes)
                    ));
                    let mode = control.mode();
                    let paused = mode == Mode::Paused;
                    if ui
                        .add_enabled(
                            mode != Mode::Cancelled,
                            egui::Button::new(if paused {
                                "Tiếp tục"
                            } else {
                                "Tạm dừng"
                            })
                            .small(),
                        )
                        .clicked()
                    {
                        control.set(if paused { Mode::Running } else { Mode::Paused });
                    }
                    if ui
                        .add_enabled(mode != Mode::Cancelled, egui::Button::new("Hủy").small())
                        .clicked()
                    {
                        control.set(Mode::Cancelled);
                    }
                });
                if !self.progress.recent.is_empty() {
                    ui.add(egui::Label::new(&self.progress.recent).truncate());
                }
            } else if self.restore_task.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Đang kiểm tra và khôi phục thư viện…");
                });
            } else if self.suspended.is_some() {
                ui.horizontal(|ui| {
                    ui.label("Có tác vụ chưa hoàn tất");
                    if ui.small_button("Chạy tiếp").clicked() {
                        self.resume_pending(ctx);
                    }
                    if ui.small_button("Bỏ tác vụ").clicked() {
                        self.discard_pending(ctx);
                    }
                });
            } else if let Some(summary) = &self.summary {
                let (show_log, open_output) = ui
                    .horizontal_wrapped(|ui| {
                        ui.label(if summary.cancelled {
                            "Đã hủy"
                        } else {
                            "Đã kết thúc"
                        });
                        ui.label(format!(
                            "{} · {} mục · {} cảnh báo · {:.2}s",
                            summary.title,
                            summary.progress.done,
                            summary.progress.warnings,
                            summary.progress.elapsed_ms as f64 / 1000.0
                        ));
                        let show_log = ui.small_button("Nhật ký").clicked();
                        let open_output = summary
                            .output
                            .as_ref()
                            .filter(|_| ui.small_button("Mở thư mục xuất").clicked());
                        (show_log, open_output)
                    })
                    .inner;
                if let Some(output) = open_output {
                    if let Err(error) = open_export_folder(output) {
                        self.message = format!("Không mở được thư mục xuất: {error:#}");
                    }
                }
                if show_log {
                    self.show_mpk_scan = false;
                    self.set_view(View::Log);
                }
            } else {
                ui.label(
                    "Kéo thả gói MPK, PCK, UnityFS, ZIP, ảnh hoặc thư mục vào cửa sổ để bắt đầu.",
                );
            }
        });
    }

    fn source_folder_picker(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let current = self.settings.source_folder.as_deref();
        let mut next = self.settings.source_folder.clone();
        let mut browse = false;
        ui.horizontal(|ui| {
            ui.label("Thư mục nguồn");
            let label = current.map_or_else(
                || "Tất cả thư mục".into(),
                |path| {
                    path.file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                },
            );
            let response = egui::ComboBox::from_id_salt("source-folder")
                .selected_text(label)
                .width(190.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut next, None, "Tất cả thư mục");
                    for folder in &self.source_folders {
                        let path = folder.display().to_string();
                        if ui
                            .selectable_label(current == Some(folder.as_path()), &path)
                            .clicked()
                        {
                            next = Some(folder.clone());
                        }
                    }
                    if ui.button("Chọn thư mục khác…").clicked() {
                        browse = true;
                        ui.close_menu();
                    }
                });
            if let Some(path) = current {
                response.response.on_hover_text(path.display().to_string());
            }
        });
        if browse {
            if let Some(folder) = rfd::FileDialog::new()
                .set_title("Chọn thư mục để lọc tài nguyên")
                .pick_folder()
            {
                match folder.canonicalize() {
                    Ok(path) => next = Some(path),
                    Err(error) => self.message = format!("Không mở được thư mục: {error}"),
                }
            }
        }
        self.set_source_folder(next, ctx);
    }

    fn catalog_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        self.thumbnails.poll(ctx);
        ui.heading(self.view.title());
        ui.add_space(5.0);
        self.source_folder_picker(ctx, ui);
        if let Some(report) = &self.mpk_filter {
            let clear = ui
                .horizontal_wrapped(|ui| {
                    let source = &report.source;
                    let name = source
                        .file_name()
                        .unwrap_or(source.as_os_str())
                        .to_string_lossy();
                    ui.label(format!("Gói đang lọc: {name}"))
                        .on_hover_text(source.display().to_string());
                    ui.small_button("Bỏ lọc gói").clicked()
                })
                .inner;
            if clear {
                self.set_mpk_filter(None);
            }
        }

        ui.horizontal(|ui| {
            let search =
                egui::TextEdit::singleline(&mut self.filter).hint_text("Tên, định dạng hoặc nguồn");
            self.rebuild |= ui
                .add_sized(
                    [(ui.available_width() - 110.0).clamp(110.0, 300.0), 28.0],
                    search,
                )
                .changed();
            self.rebuild |= ui
                .checkbox(&mut self.sort_by_size, "Theo dung lượng")
                .changed();
        });
        self.refresh_filter();
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} mục", self.visible.len()));
            let mut show_thumbnails = !self.settings.hide_thumbnails;
            if ui.checkbox(&mut show_thumbnails, "Ảnh thu nhỏ").changed() {
                self.settings.hide_thumbnails = !show_thumbnails;
                self.save_settings(ctx);
            }
            if ui.small_button("Chọn mục đang hiện").clicked() {
                self.selected
                    .extend(self.visible.iter().map(|i| self.assets[*i].id.clone()));
            }
            if !self.selected.is_empty()
                && ui
                    .small_button(format!("Bỏ chọn ({})", self.selected.len()))
                    .clicked()
            {
                self.selected.clear();
            }
            if ui
                .add_enabled(
                    self.can_submit() && (!self.selected.is_empty() || self.focused.is_some()),
                    egui::Button::new("Tính SHA-256").small(),
                )
                .clicked()
            {
                self.start(
                    Job::Hash {
                        assets: self.highlighted(),
                    },
                    ctx,
                );
            }
        });
        ui.separator();
        if self.visible.is_empty() {
            ui.add_space(42.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(if self.assets.is_empty() {
                        "Thư viện đang trống"
                    } else {
                        "Không tìm thấy tài nguyên"
                    })
                    .size(21.0)
                    .strong(),
                );
                ui.label(if self.assets.is_empty() {
                    "Chọn tệp hoặc thư mục trên thanh công cụ."
                } else if self.view == View::Duplicates {
                    "Tính SHA-256 cho các tệp để so sánh nội dung."
                } else {
                    "Thử đổi thư mục nguồn, nhóm hoặc từ khóa tìm kiếm."
                });
            });
            return;
        }
        let mut focused = None;
        let show_thumbnails = !self.settings.hide_thumbnails;
        let row_height = if show_thumbnails { 48.0 } else { 32.0 };
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, self.visible.len(), |ui, rows| {
                for row in rows {
                    let index = self.visible[row];
                    let asset = &self.assets[index];
                    let selected = self.selected.contains(&asset.id);
                    let mut checked = selected;
                    ui.horizontal(|ui| {
                        ui.set_min_height(row_height);
                        if ui.checkbox(&mut checked, "").changed() {
                            if checked {
                                self.selected.insert(asset.id.clone());
                            } else {
                                self.selected.remove(&asset.id);
                            }
                            focused = Some(index);
                        }
                        if show_thumbnails {
                            let (rect, hit) =
                                ui.allocate_exact_size(egui::vec2(48.0, 48.0), Sense::click());
                            if let Some(texture) = self.thumbnails.get(asset) {
                                let size = texture.size_vec2();
                                let scale = (rect.width() / size.x).min(rect.height() / size.y);
                                ui.painter().image(
                                    texture.id(),
                                    egui::Rect::from_center_size(rect.center(), size * scale),
                                    egui::Rect::from_min_max(
                                        egui::Pos2::ZERO,
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    Color32::WHITE,
                                );
                            }
                            if hit.clicked() {
                                focused = Some(index);
                            }
                        }
                        let badge = RichText::new(&asset.format).small().monospace();
                        ui.add_sized([56.0, 24.0], egui::Label::new(badge).truncate());
                        let width = (ui.available_width() - 79.0).max(65.0);
                        let title = if asset.favorite {
                            format!("★ {}", asset.name)
                        } else {
                            asset.name.clone()
                        };
                        let hit = ui
                            .add_sized(
                                [width, 28.0],
                                egui::Button::new(title)
                                    .selected(self.focused == Some(index))
                                    .truncate(),
                            )
                            .on_hover_text(asset.origin.display());
                        if hit.clicked() {
                            focused = Some(index);
                        }
                        ui.add(egui::Label::new(byte_label(asset.size)).truncate());
                    });
                }
            });
        if let Some(index) = focused {
            self.focus(index);
        }
    }

    fn inspector(&mut self, ctx: &egui::Context, pick_output_folder: impl Fn() -> Option<PathBuf>) {
        egui::SidePanel::right("inspector")
            .default_width(395.0)
            .width_range(310.0..=660.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.heading("Xem trước");
                        ui.add_space(6.0);
                        let Some(i) = self.focused else {
                            ui.label("Chọn một tài nguyên trong thư viện.");
                            return;
                        };
                        ui.label(RichText::new(&self.assets[i].name).strong().size(17.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(self.assets[i].format.as_str());
                            ui.separator();
                            ui.label(byte_label(self.assets[i].size));
                            ui.separator();
                            ui.label(self.assets[i].group().label());
                        });
                        ui.add_space(8.0);
                        let extractable_rar = jobs::can_extract_rar(&self.assets[i]);
                        if extractable_rar && ui
                            .add_enabled(self.can_submit(), egui::Button::new("Trích xuất"))
                            .on_hover_text("Giải nén từng tệp, nạp vào thư viện và mở ảnh để xem trước")
                            .clicked()
                        {
                            self.begin_rar_extraction(self.assets[i].clone(), ctx);
                        }
                        let mut export_sprite = false;
                        let mut export_sprite_batch = None;
                        let mut render_model_sprite = false;
                        let mut export_audio = false;
                        let mut image_edit = None;
                        let mut setup_action = None;
                        let can_submit = self.can_submit();
                        match &self.photo {
                            Preview::Loading => {
                                ui.spinner();
                            }
                            Preview::None => {
                                if extractable_rar {
                                    ui.label("Bấm Trích xuất để mở các tệp bên trong gói RAR.");
                                } else {
                                    ui.label("Tệp có thể được lưu ở định dạng nguyên bản.");
                                }
                            }
                            Preview::Error(error) => {
                                ui.colored_label(ui.visuals().error_fg_color, error);
                            }
                            Preview::Text(text) => {
                                egui::ScrollArea::both()
                                    .id_salt("text-preview")
                                    .max_height(260.0)
                                    .show(ui, |ui| {
                                        ui.monospace(text);
                                    });
                            }
                            Preview::Audio(clip) => {
                                if let Err(error) = self.audio_player.controls(ui, clip) {
                                    self.message = format!("Không nghe thử được: {error:#}");
                                }
                                export_audio = ui
                                    .add_enabled(self.can_submit(), egui::Button::new("Xuất WAV…"))
                                    .clicked();
                            }
                            Preview::Picture(picture) => {
                                ui.label(format!("{} × {} px", picture.size[0], picture.size[1]));
                                if picture.gpu_downscaled {
                                    ui.label("Ảnh xem trước đã thu nhỏ. Xuất từ ảnh nguồn.");
                                }
                                image_edit = image_edit_controls(ui, &mut self.image_edit, picture.size, can_submit);
                                if ui.checkbox(
                                    &mut self.sprite_mode,
                                    "Xem chuyển động theo lưới sprite",
                                ).changed() {
                                    self.sprite_grid_anchor = None;
                                }
                                let mut area = egui::Rect::from_min_max(
                                    egui::Pos2::ZERO,
                                    egui::pos2(1.0, 1.0),
                                );
                                let mut size =
                                    Vec2::new(picture.size[0] as f32, picture.size[1] as f32);
                                let mut valid_grid = false;
                                if self.sprite_mode {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Cột");
                                        ui.add_enabled(
                                            self.sprite.animations.is_empty(),
                                            egui::DragValue::new(&mut self.sprite.grid.columns)
                                                .range(1..=256),
                                        ).on_disabled_hover_text("Bỏ các chuyển động đã thêm trước khi đổi lưới.");
                                        ui.label("Hàng");
                                        ui.add_enabled(
                                            self.sprite.animations.is_empty(),
                                            egui::DragValue::new(&mut self.sprite.grid.rows)
                                                .range(1..=256),
                                        ).on_disabled_hover_text("Bỏ các chuyển động đã thêm trước khi đổi lưới.");
                                        ui.label("FPS");
                                        ui.add(
                                            egui::DragValue::new(&mut self.sprite.grid.fps).range(1..=120),
                                        );
                                    });
                                    if sprite_padding_controls(ui, &mut self.sprite.padding, !self.sprite.animations.is_empty()) {
                                        self.frame = 0;
                                        self.playback = None;
                                    }
                                    let range = self.sprite.grid.layout(picture.size[0], picture.size[1], self.sprite.padding)
                                        .and_then(|layout| {
                                            let total = layout.frame_count();
                                            let show_grid = ui.checkbox(&mut self.show_sprite_grid, "Hiện lưới và chọn khung");
                                            if show_grid.changed() || self.sprite_grid_anchor.is_some_and(|(saved, _)| saved != layout) {
                                                self.sprite_grid_anchor = None;
                                            }
                                            if self.show_sprite_grid {
                                                if let Some((_, first)) = self.sprite_grid_anchor {
                                                    ui.label(format!("Đã chọn khung {}. Bấm ô cuối của đoạn.", first + 1));
                                                } else {
                                                    ui.label("Bấm ô đầu, rồi bấm ô cuối của đoạn.");
                                                }
                                                if let Some(index) = show_sprite_grid(ui, picture, layout, self.sprite.clip.frames) {
                                                    let first = match self.sprite_grid_anchor.take() {
                                                        Some((_, first)) => first,
                                                        None => {
                                                            self.sprite_grid_anchor = Some((layout, index));
                                                            index
                                                        }
                                                    };
                                                    self.sprite.clip.frames = Some([first.min(index) + 1, first.max(index) + 1]);
                                                    self.frame = if self.sprite.clip.order == SpriteOrder::Reverse {
                                                        first.max(index) - index
                                                    } else {
                                                        index - first.min(index)
                                                    };
                                                    self.playback = None;
                                                    ctx.request_repaint();
                                                }
                                            }
                                            let mut limited = self.sprite.clip.frames.is_some();
                                            let mut changed = ui.checkbox(&mut limited, "Chọn đoạn khung").changed();
                                            if limited {
                                                let [first, last] = self.sprite.clip.frames.get_or_insert([1, total]);
                                                ui.horizontal(|ui| {
                                                    ui.label("Từ khung");
                                                    changed |= ui.add(egui::DragValue::new(first).range(1..=total)).changed();
                                                    ui.label("Đến khung");
                                                    changed |= ui.add(egui::DragValue::new(last).range(1..=total)).changed();
                                                });
                                            } else {
                                                self.sprite.clip.frames = None;
                                            }
                                            changed |= ui.checkbox(&mut self.sprite.clip.play_once, "Phát một lần").changed();
                                            let previous_order = self.sprite.clip.order;
                                            egui::ComboBox::from_id_salt("sprite-order")
                                                .selected_text(sprite_order_label(previous_order))
                                                .show_ui(ui, |ui| {
                                                    for order in [SpriteOrder::Forward, SpriteOrder::Reverse, SpriteOrder::PingPong] {
                                                        ui.selectable_value(&mut self.sprite.clip.order, order, sprite_order_label(order));
                                                    }
                                                })
                                                .response
                                                .on_hover_text("Thứ tự phát dùng cho xem trước và khi xuất");
                                            changed |= previous_order != self.sprite.clip.order;
                                            if changed {
                                                self.sprite_grid_anchor = None;
                                                self.frame = 0;
                                                self.playback = None;
                                            }
                                            Ok((layout, self.sprite.clip.sequence(total)?))
                                        });
                                    match range {
                                        Ok((layout, sequence)) => {
                                            let count = sequence.frame_count();
                                            valid_grid = true;
                                            self.frame = self.frame.min(count - 1);
                                            if let Some((started, from)) = self.playback {
                                                let step = u64::from(from)
                                                    + (started.elapsed().as_secs_f64()
                                                        * f64::from(self.sprite.grid.fps)) as u64;
                                                if self.sprite.clip.play_once && step >= u64::from(count) {
                                                    self.frame = count - 1;
                                                    self.playback = None;
                                                } else {
                                                    self.frame = (step % u64::from(count)) as u32;
                                                    ctx.request_repaint_after(Duration::from_secs_f64(
                                                        1.0 / f64::from(self.sprite.grid.fps),
                                                    ));
                                                }
                                            }
                                            ui.horizontal(|ui| {
                                                let playing = self.playback.is_some();
                                                if ui
                                                    .small_button(if playing {
                                                        "Tạm dừng"
                                                    } else {
                                                        "Phát"
                                                    })
                                                    .clicked()
                                                {
                                                    self.playback = if playing {
                                                        None
                                                    } else {
                                                        if self.sprite.clip.play_once && self.frame == count - 1 {
                                                            self.frame = 0;
                                                        }
                                                        Some((Instant::now(), self.frame))
                                                    };
                                                }
                                                if ui.small_button("◀").clicked() {
                                                    self.playback = None;
                                                    self.frame = (self.frame + count - 1) % count;
                                                }
                                                if ui.small_button("▶").clicked() {
                                                    self.playback = None;
                                                    self.frame = (self.frame + 1) % count;
                                                }
                                                if ui
                                                    .add(
                                                        egui::Slider::new(
                                                            &mut self.frame,
                                                            0..=count - 1,
                                                        )
                                                        .show_value(false),
                                                    )
                                                    .changed()
                                                {
                                                    self.playback = None;
                                                }
                                                ui.label(format!("{}/{}", self.frame + 1, count));
                                            });
                                            if let Some(frame) = sequence.indices().nth(self.frame as usize).and_then(|index| layout.frame(index)) {
                                                let image_size = size;
                                                size = Vec2::new(frame.width as f32, frame.height as f32);
                                                let min = egui::pos2(frame.x as f32 / image_size.x, frame.y as f32 / image_size.y);
                                                area = egui::Rect::from_min_size(min, size / image_size);
                                            }
                                        }
                                        Err(error) => {
                                            self.sprite_grid_anchor = None;
                                            self.playback = None;
                                            ui.colored_label(
                                                ui.visuals().warn_fg_color,
                                                error.to_string(),
                                            );
                                        }
                                    }
                                } else {
                                    self.playback = None;
                                }
                                let _ = show_picture(ui, picture, size, area, Sense::hover());
                                if self.sprite_mode {
                                    ui.add(egui::TextEdit::singleline(&mut self.sprite.clip.name)
                                        .hint_text("Tên chuyển động")
                                        .char_limit(160));
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.add_enabled(
                                            self.can_submit() && valid_grid && self.sprite_edit.is_none(),
                                            egui::Button::new("Lưu cấu hình sprite").small(),
                                        ).on_disabled_hover_text("Khi đang sửa động tác, hãy cập nhật hoặc hủy trước khi lưu cấu hình.").clicked() {
                                            setup_action = Some(SpriteSetupAction::Save(picture.size));
                                        }
                                        if ui.add_enabled(
                                            self.db.is_some() && self.sprite_edit.is_none(),
                                            egui::Button::new("Nạp cấu hình đã lưu").small(),
                                        ).on_disabled_hover_text("Khi đang sửa động tác, hãy cập nhật hoặc hủy trước khi nạp cấu hình.").clicked() {
                                            setup_action = Some(SpriteSetupAction::Reload(picture.size));
                                        }
                                    });
                                    ui.checkbox(&mut self.sprite.clip.godot, "Tạo cảnh cho Godot 4");
                                    export_sprite = ui
                                        .add_enabled(
                                            self.can_submit() && valid_grid,
                                            egui::Button::new("Tách khung PNG + JSON"),
                                        )
                                        .clicked();
                                    export_sprite_batch = self.sprite_batch_controls(ui, valid_grid);
                                }
                            }
                            Preview::Model(model) => {
                                self.motion.controls(ui, model);
                                if let Err(error) = &self.model_renderer {
                                    ui.label("OpenGL không hỗ trợ chế độ vật liệu. App đang dùng khung lưới.")
                                        .on_hover_text(error);
                                } else {
                                    ui.checkbox(&mut self.solid_model, "Hiện vật liệu và texture");
                                }
                                show_model(
                                    ui, model, &self.motion, &mut self.camera,
                                    self.model_renderer.as_ref().ok().filter(|_| self.solid_model),
                                    self.serial,
                                );
                                if let Some(notice) = &model.notice {
                                    ui.label(notice);
                                }
                                if matches!(self.assets[i].format.as_str(), "GLB" | "GLTF") {
                                    let ready = self.can_submit() && !model.lines.is_empty();
                                    let current_playable = self.motion.clip.is_none_or(|index| model.clips()[index].playable);
                                    render_model_sprite = model_sprite_controls(
                                        ui, &mut self.model_sprite, model,
                                        &mut self.model_sprite_clips, ready, current_playable,
                                    );
                                }
                                egui::CollapsingHeader::new("Mesh, skeleton, clip và tệp phụ")
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        egui::ScrollArea::both()
                                            .id_salt("model-meta")
                                            .max_height(190.0)
                                            .show(ui, |ui| {
                                                ui.monospace(catalog::pretty(&model.information));
                                            });
                                    });
                            }
                        }
                        if let Some(action) = setup_action {
                            match action {
                                SpriteSetupAction::Save(dimensions) => self.save_sprite_setup(dimensions),
                                SpriteSetupAction::Reload(dimensions) => self.load_sprite_setup(dimensions, true),
                            }
                        }
                        if export_audio {
                            self.choose_export_folder(vec![self.assets[i].clone()], Format::Wav, ctx);
                        }
                        if let Some((edit, parent)) = image_edit.and_then(|edit| pick_output_folder().map(|parent| (edit, parent))) {
                            match jobs::output_dir(&parent) {
                                Ok(target) => self.start(Job::EditImage { asset: Box::new(self.assets[i].clone()), target, edit }, ctx),
                                Err(error) => self.message = format!("Không tạo được thư mục xuất ảnh: {error:#}"),
                            }
                        }
                        let sprite_export = export_sprite_batch.or(export_sprite.then_some(SpriteExport::Frames));
                        if let Some(parent) = (sprite_export.is_some() || render_model_sprite)
                            .then(pick_output_folder)
                            .flatten()
                        {
                            if render_model_sprite {
                                self.begin_model_sprites(ctx, parent);
                            } else if let Some(export) = sprite_export {
                                self.begin_sprites(ctx, export, parent);
                            }
                        }
                        ui.separator();
                        section(ui, "THÔNG TIN NGUỒN");
                        let detail = self.assets[i].detail.clone();
                        if let Some(detail) = detail.filter(|_| !extractable_rar) {
                            ui.label(detail);
                        }
                        if let Some(sha) = &self.assets[i].sha256 {
                            ui.label("SHA-256");
                            ui.monospace(sha);
                        }
                        ui.label(self.assets[i].origin.display());
                        let path = self.assets[i].origin.source_path();
                        if !path.is_file() {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                "Đường dẫn nguồn hiện không có tệp.",
                            );
                        }
                        let asset = &mut self.assets[i];
                        let mut changed = ui.checkbox(&mut asset.favorite, "Yêu thích").changed();
                        egui::ComboBox::from_label("Nhóm thủ công")
                            .selected_text(asset.custom_group.map_or("Tự động", Group::label))
                            .show_ui(ui, |ui| {
                                changed |= ui
                                    .selectable_value(&mut asset.custom_group, None, "Tự động")
                                    .changed();
                                for group in Group::ALL {
                                    changed |= ui
                                        .selectable_value(
                                            &mut asset.custom_group,
                                            Some(group),
                                            group.label(),
                                        )
                                        .changed();
                                }
                            });
                        if changed {
                            if let Some(db) = &self.db {
                                if let Err(error) = catalog::preferences(db, asset) {
                                    self.message = format!("Không lưu được phân loại: {error:#}");
                                }
                            }
                            self.rebuild = true;
                        }
                    });
            });
    }

    fn other(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.heading(self.view.title());
        ui.add_space(12.0);
        match self.view {
            View::InstalledGames => {
                let can_scan = self.can_submit();
                if let Some(directory) = self.game_picker.show(ui, can_scan) {
                    self.scan_installed_game(directory, ctx);
                }
            }
            View::Development => development::show(ui, &self.db_path, &mut self.message),
            View::Queue => self.queue_view(ctx, ui),
            View::Log => {
                let mut open = None;
                let mut export = None;
                let ready = self.can_submit();
                if self.last_mpk_scan.is_some()
                    && self
                        .summary
                        .as_ref()
                        .is_some_and(|summary| summary.mpk_results.is_empty())
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.show_mpk_scan, false, "Tác vụ gần nhất");
                        ui.selectable_value(&mut self.show_mpk_scan, true, "Lần quét MPK gần nhất");
                    });
                }
                let summary = if self.show_mpk_scan {
                    &self.last_mpk_scan
                } else {
                    &self.summary
                };
                if let Some(summary) = summary {
                    ui.label(RichText::new(&summary.title).strong());
                    ui.label(format!(
                        "{} mục · {} cảnh báo · {}",
                        summary.progress.done,
                        summary.progress.warnings,
                        byte_label(summary.progress.bytes)
                    ));
                    if let Some(output) = &summary.output {
                        ui.label(output.display().to_string());
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Mở thư mục xuất").clicked() {
                                if let Err(error) = open_export_folder(output) {
                                    self.message = format!("Không mở được thư mục xuất: {error:#}");
                                }
                            }
                            if ui.button("Sao chép đường dẫn xuất").clicked() {
                                ctx.copy_text(output.display().to_string());
                            }
                        });
                        if summary.cancelled {
                            ui.label("Thư mục có thể chỉ chứa các tệp đã xuất trước khi hủy.");
                        }
                    }
                    ui.separator();
                    if summary.log.is_empty() {
                        ui.label("Không có cảnh báo cho tác vụ này.");
                    }
                    egui::ScrollArea::vertical().id_salt(("job-log", self.show_mpk_scan)).show(ui, |ui| {
                        for (index, log) in summary.log.iter().enumerate() {
                            ui.label(log);
                            if let Some(report) = summary.mpk_results.get(&index) {
                                ui.horizontal_wrapped(|ui| {
                                    if report.models > 0
                                        && ui.small_button("Mở mô hình 3D").clicked()
                                    {
                                        open = Some((report.clone(), Group::Model));
                                    }
                                    if report.images > 0
                                        && ui.small_button("Mở ảnh và texture").clicked()
                                    {
                                        open = Some((report.clone(), Group::Image));
                                    }
                                    if (report.models > 0 || report.images > 0)
                                        && ui
                                            .add_enabled(ready, egui::Button::new("Xuất 3D và ảnh").small())
                                            .on_hover_text("Xuất mô hình và ảnh thuộc bộ này. Dùng GLB hoặc PNG khi hỗ trợ, giữ định dạng gốc khi cần.")
                                            .clicked()
                                    {
                                        export = Some(report.visual_assets(&self.assets).cloned().collect());
                                    }
                                });
                            }
                            ui.separator();
                        }
                    });
                } else {
                    ui.label("Chưa có tác vụ hoàn tất.");
                }
                if let Some((report, group)) = open {
                    self.set_source_folder(report.source.parent().map(PathBuf::from), ctx);
                    self.set_mpk_filter(Some(report));
                    self.filter.clear();
                    self.set_view(View::Group(group));
                }
                if let Some(assets) = export {
                    self.choose_export_folder(assets, Format::Auto, ctx);
                }
            }
            View::Settings => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut changed = ui
                        .checkbox(&mut self.settings.dark, "Giao diện tối")
                        .changed();
                    ui.horizontal(|ui| {
                        ui.label("Tỷ lệ giao diện");
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut self.settings.scale, 0.85..=1.4)
                                    .step_by(0.05)
                                    .fixed_decimals(2),
                            )
                            .changed();
                    });
                    let mut smart_scan = !self.settings.scan_all_files;
                    if ui
                        .checkbox(&mut smart_scan, "Tự tìm dữ liệu game")
                        .changed()
                    {
                        self.settings.scan_all_files = !smart_scan;
                        changed = true;
                    }
                    if changed {
                        self.save_settings(ctx);
                    }
                    ui.separator();
                    ui.label("Thư viện SQLite");
                    ui.label(self.db_path.display().to_string());
                    if ui
                        .add_enabled(
                            self.db.is_some() && self.job.is_none() && self.suspended.is_none(),
                            egui::Button::new("Sao lưu thư viện"),
                        )
                        .clicked()
                    {
                        if let (Some(db), Some(destination)) = (
                            &self.db,
                            rfd::FileDialog::new()
                                .set_title("Chọn thư mục sao lưu")
                                .pick_folder(),
                        ) {
                            self.message = match catalog::backup(db, &destination) {
                                Ok(path) => format!("Đã sao lưu tới {}", path.display()),
                                Err(error) => format!("Sao lưu thất bại: {error:#}"),
                            };
                        }
                    }
                    if ui
                        .add_enabled(self.can_restore(), egui::Button::new("Khôi phục thư viện…"))
                        .on_disabled_hover_text("Đợi tác vụ hiện tại kết thúc trước khi khôi phục.")
                        .clicked()
                    {
                        self.pick_restore_file(ctx);
                    }
                    ui.separator();
                    ui.label(RichText::new("Công cụ ngoài — XCE CLI").strong());
                    ui.label("Gọi XCE cài riêng trên máy để tạo mẫu nhân vật GLB rồi tự nạp vào thư viện.");
                    let mut cli_text = self
                        .settings
                        .xce_cli
                        .as_ref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default();
                    let mut cli_changed = false;
                    ui.horizontal(|ui| {
                        ui.label("Đường dẫn xce:");
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut cli_text)
                                .hint_text("Ví dụ: xce hoặc C:\\XCE\\xce.exe")
                                .desired_width(280.0),
                        );
                        if edit.changed() {
                            let trimmed = cli_text.trim();
                            self.settings.xce_cli = (!trimmed.is_empty()).then(|| PathBuf::from(trimmed));
                            cli_changed = true;
                        }
                        if ui.button("Chọn tệp…").clicked() {
                            if let Some(picked) = rfd::FileDialog::new()
                                .set_title("Chọn tệp thực thi XCE CLI")
                                .pick_file()
                            {
                                self.settings.xce_cli = Some(picked);
                                cli_changed = true;
                            }
                        }
                        if self.settings.xce_cli.is_some() && ui.button("Xóa").clicked() {
                            self.settings.xce_cli = None;
                            cli_changed = true;
                        }
                    });
                    if cli_changed {
                        self.save_settings(ctx);
                    }
                    ui.horizontal(|ui| {
                        ui.label("Mẫu nhân vật:");
                        egui::ComboBox::from_id_salt("xce_profile_combo")
                            .selected_text(self.xce_profile.label())
                            .show_ui(ui, |ui| {
                                for profile in XCE_PROFILES {
                                    ui.selectable_value(
                                        &mut self.xce_profile,
                                        profile,
                                        profile.label(),
                                    );
                                }
                            });
                        if self.xce_profile.supports_rig_bones() {
                            ui.label("Số xương:");
                            egui::ComboBox::from_id_salt("xce_bones_combo")
                                .selected_text(format!("{} xương", self.xce_rig_bones))
                                .show_ui(ui, |ui| {
                                    for bones in XCE_RIG_TIERS {
                                        ui.selectable_value(
                                            &mut self.xce_rig_bones,
                                            bones,
                                            format!("{bones} xương"),
                                        );
                                    }
                                });
                        }
                    });
                    let xce_ready = self.can_submit() && self.settings.xce_cli.is_some();
                    if ui
                        .add_enabled(xce_ready, egui::Button::new("Tạo nhân vật GLB bằng XCE…"))
                        .on_disabled_hover_text(
                            "Cấu hình đường dẫn XCE CLI ở trên và đảm bảo thư viện sẵn sàng.",
                        )
                        .clicked()
                    {
                        if let Some(executable) = self.settings.xce_cli.clone() {
                            if let Some(parent) = rfd::FileDialog::new()
                                .set_title("Chọn thư mục lưu nhân vật XCE")
                                .pick_folder()
                            {
                                match jobs::output_dir(&parent) {
                                    Ok(target) => {
                                        let request = XceRequest {
                                            executable,
                                            profile: self.xce_profile,
                                            rig_bones: self
                                                .xce_profile
                                                .supports_rig_bones()
                                                .then_some(self.xce_rig_bones),
                                            count: 4,
                                            size: 256,
                                        };
                                        self.start(Job::ProduceXce { target, request }, ctx);
                                    }
                                    Err(error) => {
                                        self.message =
                                            format!("Không tạo được thư mục đầu ra: {error:#}");
                                    }
                                }
                            }
                        }
                    }
                    ui.separator();
                    let library =
                        (self.db.is_some() && self.job.is_none() && self.restore_task.is_none())
                            .then_some(self.db_path.as_path());
                    self.updater.show(ui, library);
                });
            }
            View::Formats => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (name, detail) in [
                        ("ZIP", "Liệt kê và đọc mục ZIP lưu thường hoặc nén Deflate. Tự bỏ mục khóa, đường dẫn lỗi và mục vượt ngưỡng."),
                        ("Valve VPK", "Mở *_dir.vpk hoặc phần dữ liệu cùng thư mục. Đọc VPK v1/v2, kiểm tra CRC-32 và xuất từng mục."),
                        ("Quake PAK", "Đọc mục không nén trong gói có chữ ký PACK và danh mục Quake hợp lệ."),
                        ("RAR", "Bấm Trích xuất để giải nén RAR4/RAR5, nạp từng tệp vào thư viện và mở ảnh đầu tiên. App bỏ qua mục cần mật khẩu, đường dẫn lỗi và mục vượt ngưỡng."),
                        ("Hình ảnh", "Xem PNG, JPEG, WebP, TGA, DDS, BMP, PCX, texture Valve VTF 2D tương thích và khung đầu GIF. Xuất PNG, WebP, TGA hoặc JPEG nền trắng."),
                        ("Sprite", "Chia lưới đều, phát lặp, tua từng khung và xuất PNG trong suốt kèm FPS, pivot và vùng nội dung."),
                        ("glTF/GLB", "Xem lưới và texture màu gốc PNG/JPEG, bật hiển thị bộ xương và phát clip di chuyển, xoay, tỷ lệ. Xuất nguyên tệp. GLB tự chứa giữ cả mesh, xương và clip trong một tệp."),
                        ("Godot CTEX", "Xem và xuất ảnh từ texture PNG, WebP, pixel 8-bit và BC1–BC5/BC7. Xuất nguyên bản giữ file .ctex."),
                        ("Mesh Messiah", "Xem và xuất GLB cho mesh tĩnh subtype 8 có một khối hình học và bố cục tương thích."),
                        ("Texture Messiah", "Xem và xuất PNG cho RGBA8, L8, A8 và BC1–BC5/BC7 với mipmap ZSTD cục bộ."),
                        ("Messiah MPK", "Đọc MPKINFO v3, giải nén ZZZ4 hoặc ZSTD không mã hóa và xem các tệp tương thích."),
                        ("Godot PCK", "Quét, xem và xuất tệp rời trong PCK độc lập format 2–4 không mã hóa. Ảnh và GLB/glTF xem theo định dạng."),
                        ("UnityFS", "Quét và xuất tệp trong AssetBundle không nén hoặc nén LZ4. Liệt kê Mesh, Texture2D, AnimationClip và lưu dữ liệu gốc của từng đối tượng SerializedFile."),
                        ("Unity Mesh", "Xem và xuất GLB từ Mesh Unity Windows 2020.3–2022.3. Hỗ trợ đỉnh nhúng, dữ liệu .resS/.resource, skin với tối đa bốn ảnh hưởng mỗi đỉnh và tên, quan hệ xương từ cùng SerializedFile. Chọn Nguyên bản để lưu .unityobj."),
                        ("Unity AnimationClip", "Phát và xuất GLB các clip Legacy, kể cả quaternion nén, hoặc Generic dùng StreamedClip, DenseClip và ConstantClip. Hỗ trợ vị trí, xoay quaternion hoặc Euler, và tỷ lệ khớp đường dẫn xương."),
                        ("Unreal", "Nhận diện chữ ký UASSET."),
                        ("Âm thanh", "Nghe thử trên Windows và xuất WAV 16-bit từ WAV, OGG Vorbis, OGG Opus, FLAC, MP3 và tài nguyên âm thanh Godot hoặc Unity tương thích."),
                        ("Chuyển 3D thành 2D", "Dựng sprite từ mô hình và clip GLB/glTF ở 4, 8, 16 hoặc 32 hướng, lưu PNG, mốc thời gian và góc nhìn."),
                    ] {
                        ui.label(RichText::new(name).strong().size(17.0));
                        ui.label(detail);
                        ui.add_space(10.0);
                    }
                    ui.collapsing("Giấy phép bộ đọc RAR", |ui| {
                        ui.monospace(include_str!("../licenses/rar-rs.txt"));
                    });
                    ui.collapsing("Giấy phép bộ đọc PCX", |ui| {
                        ui.monospace(include_str!("../licenses/pcx.txt"));
                    });
                });
            }
            _ => (),
        }
    }
}

impl eframe::App for Studio {
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let (Some(gl), Ok(renderer)) = (gl, &self.model_renderer) {
            if let Ok(mut renderer) = renderer.lock() {
                renderer.destroy(gl);
            }
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.updater.poll(ctx) {
            return;
        }
        if self.updater.installing() {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Đang tải, xác minh hoặc sao lưu và chuẩn bị cài cập nhật…");
                });
            });
            return;
        }
        self.poll(ctx);
        let dropped = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect::<Vec<_>>()
        });
        if !dropped.is_empty() {
            self.select_roots(dropped, ctx);
        }

        self.header(ctx);
        self.status(ctx);
        self.sidebar(ctx);
        if self.view.library() && self.restore_task.is_none() {
            self.inspector(ctx, || {
                rfd::FileDialog::new()
                    .set_title("Chọn thư mục lưu ảnh hoặc sprite")
                    .pick_folder()
            });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_enabled_ui(self.restore_task.is_none(), |ui| {
                if self.view.library() {
                    self.catalog_view(ctx, ui);
                } else {
                    self.other(ctx, ui);
                }
            });
        });
        if self.waiting_preview.is_some() && !self.preview_busy {
            ctx.request_repaint();
        }
    }
}

fn image_edit_controls(
    ui: &mut egui::Ui,
    edit: &mut ImageEdit,
    size: [u32; 2],
    ready: bool,
) -> Option<ImageEdit> {
    egui::CollapsingHeader::new("Chỉnh ảnh 2D")
        .show(ui, |ui| {
            let mut keying = edit.background.is_some();
            if ui.checkbox(&mut keying, "Bỏ nền màu nối với mép").changed() {
                edit.background = keying.then_some(ColorKey {
                    rgb: [255, 0, 255],
                    tolerance: 0,
                });
            }
            if let Some(key) = &mut edit.background {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Màu nền");
                    ui.color_edit_button_srgb(&mut key.rgb);
                    ui.label("Dung sai");
                    ui.add(egui::DragValue::new(&mut key.tolerance).range(0..=255));
                });
            }
            ui.checkbox(&mut edit.trim_transparent, "Cắt viền trong suốt");
            let mut resize = edit.resize.is_some();
            if ui.checkbox(&mut resize, "Đổi kích thước").changed() {
                edit.resize = resize.then_some(size);
            }
            if let Some([width, height]) = &mut edit.resize {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Rộng");
                    ui.add(egui::DragValue::new(width).range(1..=8192).suffix(" px"));
                    ui.label("Cao");
                    ui.add(egui::DragValue::new(height).range(1..=8192).suffix(" px"));
                });
            }
            ui.add_enabled(
                ready && !edit.is_empty(),
                egui::Button::new("Lưu ảnh đã chỉnh…"),
            )
            .clicked()
            .then_some(*edit)
        })
        .body_returned
        .flatten()
}

fn open_export_folder(path: &std::path::Path) -> anyhow::Result<()> {
    anyhow::ensure!(path.is_dir(), "Thư mục không còn tồn tại");
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(path).spawn()?;
    Ok(())
}

fn section(ui: &mut egui::Ui, label: &str) {
    ui.add_space(9.0);
    let color = if ui.visuals().dark_mode {
        SUBTLE
    } else {
        ui.visuals().weak_text_color()
    };
    ui.label(RichText::new(label).color(color).small().strong());
    ui.add_space(2.0);
}

fn load_preview(asset: &Asset) -> anyhow::Result<Option<Loaded>> {
    match (asset.group, asset.format.as_str()) {
        (Group::Audio, _) if media::audio::supports(asset) => Ok(Some(Loaded::Audio(
            media::audio::decode(asset, true, || Ok(()))?,
        ))),
        (Group::Image, _) if media::is_previewable_image(asset) => {
            let original = media::decode(asset)?;
            let size = [original.width(), original.height()];
            let gpu_downscaled = size[0] > 2048 || size[1] > 2048;
            let img = if gpu_downscaled {
                image::DynamicImage::ImageRgba8(original)
                    .thumbnail(2048, 2048)
                    .into_rgba8()
            } else {
                original
            };
            let dimensions = [img.width() as usize, img.height() as usize];
            let preview = egui::ColorImage::from_rgba_unmultiplied(dimensions, img.as_raw());
            Ok(Some(Loaded::Picture {
                size,
                preview,
                gpu_downscaled,
            }))
        }
        (Group::Model, "GLB" | "GLTF" | "UNITY MESH" | "MESSIAH MESH") => {
            Ok(Some(Loaded::Model(model::preview(asset)?)))
        }
        (Group::Data, "JSON") => {
            let bytes = source::bytes(asset, 512 * 1024)?;
            let value = serde_json::from_slice(&bytes)?;
            Ok(Some(Loaded::Text(catalog::pretty(&value))))
        }
        (Group::Data, "GODOT RESOURCE") => Ok(Some(Loaded::Text(catalog::pretty(
            &source::godot_resource::inspect(asset)?,
        )))),
        _ => Ok(None),
    }
}

fn sprite_order_label(order: SpriteOrder) -> &'static str {
    match order {
        SpriteOrder::Forward => "Phát xuôi",
        SpriteOrder::Reverse => "Phát ngược",
        SpriteOrder::PingPong => "Phát qua lại",
    }
}

fn sprite_padding_controls(ui: &mut egui::Ui, padding: &mut GridPadding, locked: bool) -> bool {
    let mut changed = false;
    egui::CollapsingHeader::new("Viền và khoảng cách (px)").show(ui, |ui| {
        if locked {
            ui.label("Bỏ các chuyển động đã thêm trước khi đổi kích thước lưới.");
        }
        ui.add_enabled_ui(!locked, |ui| {
            for pair in [
                [("Trái", &mut padding.left), ("Phải", &mut padding.right)],
                [("Trên", &mut padding.top), ("Dưới", &mut padding.bottom)],
                [
                    ("Cách cột", &mut padding.gap_x),
                    ("Cách hàng", &mut padding.gap_y),
                ],
            ] {
                ui.horizontal_wrapped(|ui| {
                    for (label, value) in pair {
                        ui.label(label);
                        changed |= ui
                            .add(egui::DragValue::new(value).range(0..=8_192))
                            .changed();
                    }
                });
            }
        });
    });
    changed
}

fn show_sprite_grid(
    ui: &mut egui::Ui,
    picture: &Picture,
    layout: GridLayout,
    selected: Option<[u32; 2]>,
) -> Option<u32> {
    let dimensions = egui::vec2(picture.size[0] as f32, picture.size[1] as f32);
    let full_uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    let response = show_picture(ui, picture, dimensions, full_uv, Sense::click());
    let rect = response.rect;
    let scale = rect.size() / dimensions;
    let hovered = response.hover_pos().and_then(|pos| {
        let pixel = (pos - rect.min) / scale;
        layout.frame_at(pixel.x as u32, pixel.y as u32)
    });
    let painter = ui.painter_at(rect);
    let dst_rect = |frame: media::Frame| {
        let min = rect.min + egui::vec2(frame.x as f32, frame.y as f32) * scale;
        egui::Rect::from_min_size(
            min,
            egui::vec2(frame.width as f32, frame.height as f32) * scale,
        )
    };
    if layout
        .frame(0)
        .is_some_and(|frame| dst_rect(frame).size().min_elem() >= 4.0)
    {
        let normal = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 150));
        let fill = Color32::from_rgba_unmultiplied(91, 221, 182, 75);
        for index in 0..layout.frame_count() {
            if let Some(frame) = layout.frame(index) {
                let bounds = dst_rect(frame);
                let active =
                    selected.is_some_and(|[first, last]| (first..=last).contains(&(index + 1)));
                if active {
                    painter.rect_filled(bounds, 0, fill);
                }
                painter.rect_stroke(
                    bounds,
                    0,
                    if active {
                        Stroke::new(1.0_f32, ACCENT)
                    } else {
                        normal
                    },
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    if let Some(index) = hovered {
        if let Some(frame) = layout.frame(index) {
            painter.rect_stroke(
                dst_rect(frame),
                0,
                Stroke::new(2.0_f32, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        let clicked = response.clicked();
        let _ = response.on_hover_text(format!("Khung {}", index + 1));
        return clicked.then_some(index);
    }
    None
}

fn show_picture(
    ui: &mut egui::Ui,
    picture: &Picture,
    dimensions: Vec2,
    uv: egui::Rect,
    sense: Sense,
) -> egui::Response {
    let ratio = (ui.available_width() / dimensions.x).min(285.0 / dimensions.y);
    let (rect, response) = ui.allocate_exact_size(dimensions * ratio, sense);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0, Color32::from_gray(45));
    let square = 14.0;
    let cols = (rect.width() / square).ceil() as i32;
    let rows = (rect.height() / square).ceil() as i32;
    for row in 0..rows {
        for col in 0..cols {
            if (row + col) % 2 == 0 {
                let min = rect.min + egui::vec2(col as f32 * square, row as f32 * square);
                painter.rect_filled(
                    egui::Rect::from_min_size(min, Vec2::splat(square)).intersect(rect),
                    0,
                    Color32::from_gray(67),
                );
            }
        }
    }
    painter.image(picture.texture.id(), rect, uv, Color32::WHITE);
    response
}

struct MotionPlayer {
    clip: Option<usize>,
    seconds: f32,
    tick: Option<Instant>,
    speed: f32,
    repeat: bool,
    show_bones: bool,
}

impl Default for MotionPlayer {
    fn default() -> Self {
        Self {
            clip: None,
            seconds: 0.0,
            tick: None,
            speed: 1.0,
            repeat: true,
            show_bones: false,
        }
    }
}

impl MotionPlayer {
    fn controls(&mut self, ui: &mut egui::Ui, model: &model::Model) {
        if model.has_skeleton() {
            ui.checkbox(&mut self.show_bones, "Hiện bộ xương");
        }
        let clips = model.clips();
        if clips.is_empty() {
            return;
        }
        let previous = self.clip;
        egui::ComboBox::from_id_salt("gltf-clip")
            .selected_text(
                self.clip
                    .map_or("Tư thế gốc", |clip| clips[clip].name.as_str()),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.clip, None, "Tư thế gốc");
                for (i, clip) in clips.iter().enumerate() {
                    let label = if clip.playable {
                        clip.name.clone()
                    } else {
                        format!("{} (chưa phát được)", clip.name)
                    };
                    ui.selectable_value(&mut self.clip, Some(i), label);
                }
            });
        if self.clip != previous {
            self.seconds = 0.0;
            self.tick = None;
        }
        let Some(clip) = self.clip.map(|index| &clips[index]) else {
            return;
        };
        if !clip.playable {
            ui.label("Clip không có kênh chuyển động đọc được.");
            return;
        }
        if clip.duration <= 0.0 {
            ui.label("Clip có một tư thế tại 0 giây.");
            return;
        }
        if let Some(tick) = self.tick {
            let now = Instant::now();
            let next = self.seconds + (now - tick).as_secs_f32() * self.speed;
            if !self.repeat && next >= clip.duration {
                self.seconds = clip.duration;
                self.tick = None;
            } else {
                self.seconds = next.rem_euclid(clip.duration);
                self.tick = Some(now);
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if self.tick.is_some() {
                    "Tạm dừng"
                } else {
                    "Phát"
                })
                .clicked()
                && self.tick.take().is_none()
            {
                if self.seconds >= clip.duration {
                    self.seconds = 0.0;
                }
                self.tick = Some(Instant::now());
                ui.ctx().request_repaint();
            }
            ui.checkbox(&mut self.repeat, "Lặp");
            egui::ComboBox::from_id_salt("gltf-speed")
                .selected_text(format!("{}×", self.speed))
                .show_ui(ui, |ui| {
                    for speed in [0.5, 1.0, 1.5, 2.0] {
                        ui.selectable_value(&mut self.speed, speed, format!("{speed}×"));
                    }
                });
        });
        if ui
            .add(
                egui::Slider::new(&mut self.seconds, 0.0..=clip.duration)
                    // Rounding on passive redraw would report a change and stop playback.
                    .clamping(egui::SliderClamping::Edits)
                    .suffix(" s")
                    .fixed_decimals(2),
            )
            .changed()
        {
            self.tick = None;
        }
        ui.label(format!("{:.2} / {:.2} giây", self.seconds, clip.duration));
    }
}

fn model_sprite_controls(
    ui: &mut egui::Ui,
    options: &mut SpriteRenderOptions,
    model: &model::Model,
    selected: &mut BTreeMap<usize, bool>,
    ready: bool,
    current_playable: bool,
) -> bool {
    egui::CollapsingHeader::new("Sprite 2D nhiều hướng")
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Góc nhìn");
                for count in model::SPRITE_DIRECTION_COUNTS {
                    ui.selectable_value(&mut options.directions, count, format!("{count} hướng"));
                }
                egui::ComboBox::from_id_salt("model-sprite-size")
                    .selected_text(format!("{} px", options.size))
                    .show_ui(ui, |ui| {
                        for size in [64, 128, 256] {
                            ui.selectable_value(&mut options.size, size, format!("{size} px"));
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("FPS");
                ui.add(egui::DragValue::new(&mut options.fps).range(1..=30));
                ui.label("Góc nhìn từ trên");
                ui.add(
                    egui::DragValue::new(&mut options.pitch_degrees)
                        .range(0..=60)
                        .suffix("°"),
                );
            });
            let anchors = model.sprite_anchor_nodes();
            if !anchors.is_empty() {
                let label = |node: &model::SpriteAnchorNode| {
                    if node.name.is_empty() {
                        format!("Node #{}", node.index)
                    } else {
                        format!("{} (#{})", node.name, node.index)
                    }
                };
                let current = anchors.iter().find(|node| Some(node.index) == options.anchor_node);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Giữ nhân vật tại chỗ");
                    egui::ComboBox::from_id_salt("model-sprite-anchor")
                        .selected_text(current.map_or_else(|| "Tắt".to_owned(), label))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut options.anchor_node, None, "Tắt");
                            let row_height = ui.spacing().interact_size.y;
                            egui::ScrollArea::vertical().id_salt("model-sprite-anchor-nodes").max_height(164.0)
                                .show_rows(ui, row_height, anchors.len(), |ui, rows| {
                                    for node in &anchors[rows] {
                                        ui.selectable_value(&mut options.anchor_node, Some(node.index), label(node));
                                    }
                                });
                        })
                        .response
                        .on_hover_text("Chọn node gốc để giữ vị trí X/Z khi dựng sprite. Chuyển động theo chiều cao vẫn được giữ.");
                });
            }
            let clips = model.clips();
            if clips.iter().any(|clip| clip.playable) {
                egui::CollapsingHeader::new("Chọn nhiều clip").show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("model-sprite-clips")
                        .max_height(148.0)
                        .show(ui, |ui| {
                            for (index, clip) in
                                clips.iter().enumerate().filter(|(_, clip)| clip.playable)
                            {
                                ui.horizontal_wrapped(|ui| {
                                    let mut include = selected.contains_key(&index);
                                    if ui.checkbox(&mut include, &clip.name).changed() {
                                        if include {
                                            selected.insert(index, true);
                                        } else {
                                            selected.remove(&index);
                                        }
                                    }
                                    if let Some(looped) = selected.get_mut(&index) {
                                        ui.checkbox(looped, "Lặp clip");
                                    }
                                });
                            }
                        });
                });
            }
            let hover = if selected.is_empty() {
                "Dùng tư thế gốc hoặc clip đang xem"
            } else {
                ui.label(format!("Đã chọn {} clip", selected.len()));
                "Dựng các clip đã chọn với cùng khung nhìn và FPS"
            };
            ui.add_enabled(
                ready && (current_playable || !selected.is_empty()),
                egui::Button::new("Dựng sprite từ mô hình"),
            )
            .on_hover_text(hover)
            .clicked()
        })
        .body_returned
        .unwrap_or(false)
}

fn show_model(
    ui: &mut egui::Ui,
    model: &model::Model,
    motion: &MotionPlayer,
    camera: &mut Camera,
    renderer: Option<&Arc<std::sync::Mutex<Renderer>>>,
    serial: u64,
) {
    if model.lines.is_empty() && !model.has_skeleton() {
        return;
    }
    let mut pose = if renderer.is_some() {
        model.surface_pose(motion.clip, motion.seconds, motion.show_bones)
    } else if motion.clip.is_some() || motion.show_bones {
        model.pose(motion.clip, motion.seconds, motion.show_bones)
    } else {
        model::Pose::default()
    };
    let lines = if renderer.is_none() && motion.clip.is_none() && !motion.show_bones {
        model.lines.as_slice()
    } else {
        pose.lines.as_slice()
    };
    let bones = pose.bones.as_slice();
    ui.label("Kéo để xoay · Lăn chuột để thu phóng");
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 275.0), Sense::drag());
    if !rect.is_positive() {
        return;
    }
    if response.dragged() {
        let delta = response.drag_delta();
        camera.yaw += delta.x * 0.012;
        camera.pitch = (camera.pitch + delta.y * 0.012).clamp(-1.55, 1.55);
    }
    if response.hovered() {
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        camera.zoom = (camera.zoom * (scroll * 0.003).exp()).clamp(0.3, 5.0);
    }
    if ui.small_button("Đặt lại góc nhìn").clicked() {
        *camera = Camera::default();
    }
    let rotate = camera.rotate();
    let scale = camera.scale(rect);
    let project = |point: [f32; 3]| {
        let [x, y, _] = rotate(point);
        rect.center() + egui::vec2(x, -y) * scale
    };
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, 6, NAVY);
    paint.line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, OUTLINE),
    );
    paint.line_segment(
        [rect.center_top(), rect.center_bottom()],
        Stroke::new(1.0_f32, OUTLINE),
    );
    if let Some(renderer) = renderer {
        let surfaces = std::mem::take(&mut pose.surfaces);
        let frame = model_view::Frame::new(surfaces, &model.appearance, *camera);
        model_view::paint(
            &paint,
            rect,
            Arc::clone(renderer),
            serial,
            Arc::clone(&model.appearance),
            frame,
            *camera,
        );
    }
    for &[a, b] in lines {
        paint.line_segment([project(a), project(b)], Stroke::new(1.0_f32, ACCENT));
    }
    let bone_color = Color32::from_rgb(255, 192, 103);
    for &[a, b] in bones {
        paint.line_segment([project(a), project(b)], Stroke::new(2.0_f32, bone_color));
        paint.circle_filled(project(b), 3.0, bone_color);
    }
}

fn install_font(ctx: &egui::Context) {
    let windows = std::env::var_os("WINDIR").map(PathBuf::from);
    let candidates = [
        windows.map(|p| p.join("Fonts/segoeui.ttf")),
        Some(PathBuf::from(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        )),
        Some(PathBuf::from("/Library/Fonts/Arial.ttf")),
    ];
    let data = candidates
        .into_iter()
        .flatten()
        .find_map(|path| fs::read(path).ok());
    if let Some(bytes) = data {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "system-vietnamese".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "system-vietnamese".to_owned());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("system-vietnamese".to_owned());
        ctx.set_fonts(fonts);
    }
}

fn apply_theme(ctx: &egui::Context, settings: &Settings) {
    let mut style = (*ctx.style()).clone();
    style.visuals = if settings.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    if settings.dark {
        style.visuals.panel_fill = PANEL;
        style.visuals.window_fill = NAVY;
        style.visuals.extreme_bg_color = NAVY;
        style.visuals.faint_bg_color = NAVY;
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(30, 45, 65);
        style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(30, 45, 65);
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(46, 66, 86);
        style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(46, 66, 86);
        style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(39, 79, 81);
        style.visuals.selection.bg_fill = Color32::from_rgb(29, 80, 73);
        style.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        style.visuals.hyperlink_color = ACCENT;
    }
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::proportional(23.0));
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(15.5));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(14.5));
    ctx.set_style(style);
    ctx.set_zoom_factor(settings.scale.clamp(0.85, 1.4));
}

fn byte_label(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GiB", bytes as f64 / (1024.0 * MIB))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
