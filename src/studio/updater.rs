use super::{byte_label, egui, mpsc, open_export_folder, thread, PathBuf, RichText};
use game_asset_studio::update::{self, Package, PackageKind, Release};
use std::path::Path;

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
type Reply<T> = mpsc::Receiver<Result<T, String>>;

#[derive(Default)]
enum Check {
    #[default]
    Idle,
    Checking(Reply<Option<Release>>),
    Current,
    Available {
        release: Box<Release>,
        transfer: Transfer,
    },
    Failed(String),
}

#[derive(Default)]
enum Transfer {
    #[default]
    Idle,
    Downloading(Reply<(Package, PathBuf)>),
    Saved {
        package: Package,
        path: PathBuf,
        action_error: Option<String>,
    },
    Failed(String),
}

#[derive(Default)]
pub(super) struct Updater {
    check: Check,
    installing: Option<Reply<()>>,
}

impl Updater {
    pub(super) fn show_header_button(&mut self, ui: &mut egui::Ui, library: Option<&Path>) {
        if self.installing.is_some() {
            ui.label("Đang cập nhật…");
            ui.spinner();
            return;
        }
        match &self.check {
            Check::Checking(_) => {
                ui.label("Đang kiểm tra…");
                ui.spinner();
            }
            Check::Available { release, .. } => {
                let label = format!("Cập nhật v{}", release.version());
                let enabled = cfg!(windows) && library.is_some() && release.installer().is_some();
                let button = egui::Button::new(RichText::new(label).strong());
                if ui
                    .add_enabled(enabled, button)
                    .on_hover_text("Tự tải bộ cài MSI, sao lưu thư viện và cài đặt ngay")
                    .on_disabled_hover_text(
                        "Cài cập nhật tự động trên Windows sau khi tác vụ hiện tại kết thúc.",
                    )
                    .clicked()
                {
                    #[cfg(windows)]
                    if let (Some(package), Some(library)) = (release.installer(), library) {
                        let package = package.clone();
                        let library = library.to_path_buf();
                        self.installing = Some(background(ui.ctx(), move || {
                            let directory = tempfile::Builder::new()
                                .prefix("GameAssetStudio-update-")
                                .tempdir()?;
                            let path = update::download(&package, directory.path())?;
                            update::install(&package, &path, &library)?;
                            let _ = directory.keep();
                            Ok(())
                        }));
                        ui.ctx().request_repaint();
                    }
                }
            }
            Check::Idle | Check::Current | Check::Failed(_) => {
                let hover = match &self.check {
                    Check::Current => "Bạn đang dùng phiên bản mới nhất. Bấm để kiểm tra lại.",
                    Check::Failed(error) => error.as_str(),
                    _ => "Kiểm tra và cài đặt bản cập nhật mới",
                };
                if ui.button("Cập nhật").on_hover_text(hover).clicked() {
                    self.check =
                        Check::Checking(background(ui.ctx(), || update::check(CURRENT_VERSION)));
                }
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, library: Option<&Path>) {
        let busy = matches!(
            self.check,
            Check::Checking(_)
                | Check::Available {
                    transfer: Transfer::Downloading(_),
                    ..
                }
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Phiên bản {CURRENT_VERSION}"));
            if ui
                .add_enabled(!busy, egui::Button::new("Kiểm tra cập nhật"))
                .clicked()
            {
                self.check =
                    Check::Checking(background(ui.ctx(), || update::check(CURRENT_VERSION)));
            }
            ui.hyperlink_to("Trang phát hành", update::RELEASES_PAGE);
        });
        match &mut self.check {
            Check::Idle => {}
            Check::Checking(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Đang kiểm tra bản phát hành…");
                });
            }
            Check::Current => {
                ui.label("Bạn đang dùng phiên bản mới nhất.");
            }
            Check::Failed(error) => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("Không kiểm tra được cập nhật: {error}"),
                );
            }
            Check::Available { release, transfer } => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Có bản v{}", release.version())).strong());
                    #[cfg(windows)]
                    if let (Some(package), Some(library)) = (release.installer(), library) {
                        if ui
                            .add_enabled(!busy, egui::Button::new("Cập nhật ngay"))
                            .clicked()
                        {
                            let package = package.clone();
                            let library = library.to_path_buf();
                            self.installing = Some(background(ui.ctx(), move || {
                                let directory = tempfile::Builder::new()
                                    .prefix("GameAssetStudio-update-")
                                    .tempdir()?;
                                let path = update::download(&package, directory.path())?;
                                update::install(&package, &path, &library)?;
                                let _ = directory.keep();
                                Ok(())
                            }));
                            ui.ctx().request_repaint();
                        }
                    }
                    for (package, label) in [
                        (release.installer(), "Tải bộ cài Windows…"),
                        (release.portable(), "Tải ZIP portable…"),
                    ] {
                        if let Some(package) = package {
                            let title = format!("{label} ({})", byte_label(package.bytes()));
                            if ui.add_enabled(!busy, egui::Button::new(title)).clicked() {
                                if let Some(directory) = rfd::FileDialog::new()
                                    .set_title("Chọn thư mục lưu gói cập nhật")
                                    .pick_folder()
                                {
                                    let package = package.clone();
                                    *transfer =
                                        Transfer::Downloading(background(ui.ctx(), move || {
                                            let path = update::download(&package, &directory)?;
                                            Ok((package, path))
                                        }));
                                }
                            }
                        }
                    }
                    ui.hyperlink_to("Chi tiết bản mới", release.page());
                });
                match transfer {
                    Transfer::Idle => {}
                    Transfer::Downloading(_) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Đang tải và kiểm tra SHA-256…");
                        });
                    }
                    Transfer::Saved {
                        package,
                        path,
                        action_error,
                    } => {
                        ui.label(format!(
                            "Đã tải và kiểm tra SHA-256. Tệp lưu tại {}",
                            path.display()
                        ));
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("Mở thư mục tải").clicked() {
                                if let Some(directory) = path.parent() {
                                    *action_error = open_export_folder(directory).err()
                                        .map(|error| format!("Không mở được thư mục: {error:#}"));
                                }
                            }
                            if package.kind() == PackageKind::Installer
                                && ui
                                    .add_enabled(cfg!(windows) && library.is_some(), egui::Button::new("Cài cập nhật"))
                                    .on_hover_text("Sao lưu thư viện rồi đóng app và mở Windows Installer.")
                                    .on_disabled_hover_text("Cài cập nhật trên Windows sau khi tác vụ hiện tại kết thúc.")
                                    .clicked()
                            {
                                #[cfg(windows)]
                                if let Some(library) = library {
                                    let (package, path, library) =
                                        (package.clone(), path.clone(), library.to_path_buf());
                                    *action_error = None;
                                    self.installing = Some(background(ui.ctx(), move || {
                                        update::install(&package, &path, &library)
                                    }));
                                    ui.ctx().request_repaint();
                                }
                            }
                        });
                        if let Some(error) = action_error {
                            ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                        }
                    }
                    Transfer::Failed(error) => {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            format!("Không hoàn tất cập nhật: {error}"),
                        );
                    }
                }
                if !release.notes().trim().is_empty() {
                    egui::CollapsingHeader::new("Thay đổi trong bản mới").show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("update-notes")
                            .max_height(125.0)
                            .show(ui, |ui| ui.label(release.notes()));
                    });
                }
            }
        }
    }

    pub(super) fn installing(&self) -> bool {
        self.installing.is_some()
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) -> bool {
        if let Some(result) = self.installing.as_ref().and_then(poll) {
            self.installing = None;
            match result {
                Ok(()) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return true;
                }
                Err(error) => {
                    if let Check::Available { transfer, .. } = &mut self.check {
                        if let Transfer::Saved { action_error, .. } = transfer {
                            *action_error = Some(format!("Không cài được cập nhật: {error}"));
                        } else {
                            *transfer = Transfer::Failed(error);
                        }
                    }
                }
            }
        }
        match &mut self.check {
            Check::Checking(receiver) => {
                if let Some(result) = poll(receiver) {
                    self.check = match result {
                        Ok(Some(release)) => Check::Available {
                            release: Box::new(release),
                            transfer: Transfer::Idle,
                        },
                        Ok(None) => Check::Current,
                        Err(error) => Check::Failed(error),
                    };
                }
            }
            Check::Available { transfer, .. } => {
                if let Transfer::Downloading(receiver) = transfer {
                    if let Some(result) = poll(receiver) {
                        *transfer = match result {
                            Ok((package, path)) => Transfer::Saved {
                                package,
                                path,
                                action_error: None,
                            },
                            Err(error) => Transfer::Failed(error),
                        };
                    }
                }
            }
            _ => {}
        }
        false
    }
}

fn background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Reply<T> {
    let ctx = ctx.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(work().map_err(|error| format!("{error:#}")));
        ctx.request_repaint();
    });
    receiver
}

fn poll<T>(receiver: &Reply<T>) -> Option<Result<T, String>> {
    match receiver.try_recv() {
        Ok(result) => Some(result),
        Err(mpsc::TryRecvError::Disconnected) => Some(Err("Luồng cập nhật đã dừng".to_owned())),
        Err(mpsc::TryRecvError::Empty) => None,
    }
}
