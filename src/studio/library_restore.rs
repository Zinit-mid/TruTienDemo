use super::{
    apply_theme, catalog, egui, jobs, mpsc, queue, thread, Asset, BTreeSet, Connection, Job,
    PathBuf, Progress, Settings, SpriteSetup, Studio, Summary,
};

#[derive(Default)]
pub(super) struct LibraryState {
    pub(super) assets: Vec<Asset>,
    pub(super) source_folders: BTreeSet<PathBuf>,
    pub(super) settings: Settings,
    pub(super) summary: Option<Summary>,
    pub(super) last_mpk_scan: Option<Summary>,
    pub(super) suspended: Option<Job>,
    pub(super) waiting_jobs: Vec<queue::Waiting>,
    pub(super) completed_jobs: Vec<queue::Completed>,
}

impl LibraryState {
    pub(super) fn read(db: &Connection) -> anyhow::Result<Self> {
        Ok(Self {
            assets: catalog::assets(db)?,
            source_folders: catalog::source_folders(db)?,
            settings: catalog::get_state(db, "settings")?.unwrap_or_default(),
            summary: catalog::get_state(db, jobs::LAST_RUN)?,
            last_mpk_scan: catalog::get_state(db, jobs::LAST_MPK_SCAN)?,
            suspended: catalog::get_state(db, jobs::PENDING)?,
            waiting_jobs: queue::waiting(db)?,
            completed_jobs: queue::completed(db)?,
        })
    }
}

type RestoreResult = Result<(PathBuf, LibraryState), String>;
pub(super) type RestoreTask = mpsc::Receiver<(Connection, RestoreResult)>;

impl Studio {
    pub(super) fn can_restore(&self) -> bool {
        self.db.is_some() && self.job.is_none() && self.restore_task.is_none()
    }

    pub(super) fn pick_restore_file(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Chọn bản sao lưu thư viện")
            .add_filter("Bản sao lưu SQLite", &["sqlite3"])
            .pick_file()
        else {
            return;
        };
        let answer = rfd::MessageDialog::new()
            .set_title("Khôi phục thư viện")
            .set_level(rfd::MessageLevel::Warning)
            .set_description(format!(
                "Khôi phục danh mục, cài đặt và hàng đợi từ {}?\n\nApp sẽ sao lưu thư viện hiện tại trước khi thay dữ liệu.",
                path.display()
            ))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if answer == rfd::MessageDialogResult::Yes {
            self.begin_restore(path, ctx);
        }
    }

    pub(super) fn begin_restore(&mut self, path: PathBuf, ctx: &egui::Context) {
        if !self.can_restore() {
            return;
        }
        let Some(mut db) = self.db.take() else {
            return;
        };
        self.message.clear();
        let (sender, receiver) = mpsc::channel();
        let context = ctx.clone();
        thread::spawn(move || {
            let result = catalog::restore(&mut db, &path, LibraryState::read)
                .map_err(|error| format!("{error:#}"));
            let _ = sender.send((db, result));
            context.request_repaint();
        });
        self.restore_task = Some(receiver);
        ctx.request_repaint();
    }

    pub(super) fn poll_restore(&mut self, ctx: &egui::Context) {
        let Some(task) = &self.restore_task else {
            return;
        };
        match task.try_recv() {
            Ok((db, result)) => {
                self.restore_task = None;
                self.db = Some(db);
                self.message = match result {
                    Ok((rollback, state)) => {
                        self.apply_library_state(state, ctx);
                        format!(
                            "Đã khôi phục thư viện. Bản dự phòng tại {}",
                            rollback.display()
                        )
                    }
                    Err(error) => format!("Khôi phục thất bại: {error}"),
                };
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.restore_task = None;
                self.message = "Luồng khôi phục đã dừng.".to_owned();
                match catalog::database(&self.db_path) {
                    Ok(db) => {
                        match LibraryState::read(&db) {
                            Ok(state) => self.apply_library_state(state, ctx),
                            Err(error) => self
                                .message
                                .push_str(&format!(" Không đọc được thư viện: {error:#}")),
                        }
                        self.db = Some(db);
                    }
                    Err(error) => self
                        .message
                        .push_str(&format!(" Không mở lại được thư viện: {error:#}")),
                }
            }
        }
    }

    fn apply_library_state(&mut self, state: LibraryState, ctx: &egui::Context) {
        self.assets = state.assets;
        self.source_folders = state.source_folders;
        self.settings = state.settings;
        self.summary = state.summary;
        self.last_mpk_scan = state.last_mpk_scan;
        self.suspended = state.suspended;
        self.waiting_jobs = state.waiting_jobs;
        self.completed_jobs = state.completed_jobs;
        self.queue_paused = self.suspended.is_none() && !self.waiting_jobs.is_empty();
        self.progress = Progress::default();
        self.show_mpk_scan = false;
        self.filter.clear();
        self.sprite = SpriteSetup::default();
        self.sprite_edit = None;
        self.restore_sprite_on_preview = false;
        self.set_mpk_filter(None);
        apply_theme(ctx, &self.settings);
    }
}
