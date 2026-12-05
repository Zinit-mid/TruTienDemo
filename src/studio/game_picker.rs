use super::{egui, mpsc, thread, PathBuf, RichText, Studio, View};
use game_asset_studio::installed_games::{self, Discovery};

#[derive(Default)]
enum Search {
    #[default]
    New,
    Working(mpsc::Receiver<Discovery>),
    Found(Discovery),
    Failed,
}

#[derive(Default)]
pub(super) struct GamePicker {
    search: Search,
    filter: String,
}

impl GamePicker {
    fn refresh(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            if let Ok(discovery) = std::panic::catch_unwind(installed_games::discover) {
                let _ = sender.send(discovery);
            }
            drop(sender);
            ctx.request_repaint();
        });
        self.search = Search::Working(receiver);
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, can_scan: bool) -> Option<PathBuf> {
        if matches!(self.search, Search::New) {
            self.refresh(ui.ctx());
        }
        if let Search::Working(receiver) = &self.search {
            match receiver.try_recv() {
                Ok(discovery) => self.search = Search::Found(discovery),
                Err(mpsc::TryRecvError::Disconnected) => self.search = Search::Failed,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Tìm theo tên game hoặc launcher"),
            );
            if ui
                .add_enabled(
                    !matches!(self.search, Search::Working(_)),
                    egui::Button::new("Tìm lại"),
                )
                .clicked()
            {
                self.refresh(ui.ctx());
            }
        });

        match &self.search {
            Search::New | Search::Working(_) => {
                ui.spinner();
                None
            }
            Search::Failed => {
                ui.colored_label(ui.visuals().error_fg_color, "Quá trình tìm game đã dừng.");
                None
            }
            Search::Found(discovery) => {
                if discovery.unreadable > 0 {
                    ui.label(format!(
                        "Có {} mục cài đặt không đọc được.",
                        discovery.unreadable
                    ));
                }
                if discovery.games.is_empty() {
                    ui.label("Chưa tìm thấy game cài qua Steam hoặc Epic Games. Dùng + Thư mục để chọn vị trí cài.");
                    return None;
                }
                let filter = self.filter.trim().to_lowercase();
                let mut selected = None;
                let mut matches = 0;
                egui::ScrollArea::vertical()
                    .id_salt("installed-games")
                    .show(ui, |ui| {
                        for game in &discovery.games {
                            if !filter.is_empty()
                                && !game.name.to_lowercase().contains(&filter)
                                && !game.launcher.label().to_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            matches += 1;
                            ui.push_id(&game.directory, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add_enabled(
                                            can_scan,
                                            egui::Button::new("Quét game").small(),
                                        )
                                        .clicked()
                                    {
                                        selected = Some(game.directory.clone());
                                    }
                                    ui.label(RichText::new(&game.name).strong());
                                    ui.label(game.launcher.label());
                                });
                                ui.label(game.directory.display().to_string());
                                ui.separator();
                            });
                        }
                        if matches == 0 {
                            ui.label("Không có game khớp với từ khóa.");
                        }
                    });
                selected
            }
        }
    }
}

impl Studio {
    pub(super) fn scan_installed_game(&mut self, directory: PathBuf, ctx: &egui::Context) {
        if !self.can_submit() {
            return;
        }
        if !directory.is_dir() {
            self.message = "Thư mục cài game không còn tồn tại. Hãy tìm lại danh sách.".to_owned();
            return;
        }
        self.select_roots(vec![directory.clone()], ctx);
        self.set_source_folder(Some(directory), ctx);
        self.set_view(View::All);
        self.filter.clear();
    }
}
