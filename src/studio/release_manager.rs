use eframe::egui;
use serde::Deserialize;
use std::{collections::BTreeSet, io::Read, sync::mpsc, time::Duration};
use ureq::{
    tls::{RootCerts, TlsConfig, TlsProvider},
    Agent,
};

const API: &str = "https://api.github.com/repos/Zinit-mid/TruTienDemo/releases";

#[derive(Clone, Debug, Deserialize)]
struct Release {
    id: u64,
    tag_name: String,
    published_at: Option<String>,
    draft: bool,
    prerelease: bool,
}

fn agent() -> Agent {
    Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(25)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

fn list(token: &str) -> anyhow::Result<Vec<Release>> {
    let agent = agent();
    let mut releases = Vec::new();
    for page in 1..=100 {
        let response = agent
            .get(format!("{API}?per_page=100&page={page}"))
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", "Game-Asset-Studio")
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()?;
        anyhow::ensure!(
            response.status().as_u16() == 200,
            "GitHub HTTP {}",
            response.status()
        );
        let mut bytes = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        anyhow::ensure!(bytes.len() <= 16 * 1024 * 1024, "Danh sách quá lớn");
        let batch: Vec<Release> = serde_json::from_slice(&bytes)?;
        let done = batch.len() < 100;
        releases.extend(batch);
        if done {
            releases.sort_by(|a, b| {
                b.published_at
                    .cmp(&a.published_at)
                    .then_with(|| b.id.cmp(&a.id))
            });
            return Ok(releases);
        }
    }
    anyhow::bail!("Danh sách vượt giới hạn; không cho phép xóa")
}

fn candidates(releases: &[Release], keep: usize) -> BTreeSet<u64> {
    releases
        .iter()
        .filter(|r| !r.draft && !r.prerelease && r.published_at.is_some())
        .skip(keep.max(1))
        .filter(|r| r.tag_name != "v0.18.46")
        .map(|r| r.id)
        .collect()
}

fn remove(token: &str, keep: usize, selected: &BTreeSet<u64>) -> anyhow::Result<String> {
    let current = list(token)?;
    let allowed = candidates(&current, keep);
    anyhow::ensure!(
        selected.is_subset(&allowed),
        "Danh sách đã thay đổi; hãy tải lại"
    );
    let agent = agent();
    let latest = agent
        .get(format!("{API}/latest"))
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", "Game-Asset-Studio")
        .header("Accept", "application/vnd.github+json")
        .call()?;
    anyhow::ensure!(
        latest.status().as_u16() == 200,
        "Không xác minh được bản mới nhất"
    );
    let mut bytes = Vec::new();
    latest
        .into_body()
        .into_reader()
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    let latest: Release = serde_json::from_slice(&bytes)?;
    anyhow::ensure!(!selected.contains(&latest.id), "Không được xóa bản Latest");
    let mut count = 0;
    for id in selected {
        let result = agent
            .delete(format!("{API}/{id}"))
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", "Game-Asset-Studio")
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call();
        match result {
            Ok(response) if response.status().as_u16() == 204 => count += 1,
            Ok(response) => {
                return Ok(format!(
                    "Đã xóa {count}; dừng tại mã HTTP {}. Hãy tải lại.",
                    response.status()
                ))
            }
            Err(_) => {
                return Ok(format!(
                    "Đã xóa {count}; mất kết nối. Hãy tải lại để xác minh."
                ))
            }
        }
    }
    Ok(format!(
        "Đã xóa {count} Release; giữ nguyên Git tag và mã nguồn."
    ))
}

enum Outcome {
    List(anyhow::Result<Vec<Release>>),
    Deleted(anyhow::Result<String>),
}

pub(super) struct Manager {
    token: String,
    keep: usize,
    releases: Vec<Release>,
    selected: BTreeSet<u64>,
    pending: Option<mpsc::Receiver<Outcome>>,
    confirm: bool,
    status: String,
}

impl Default for Manager {
    fn default() -> Self {
        Self {
            token: String::new(),
            keep: 5,
            releases: Vec::new(),
            selected: BTreeSet::new(),
            pending: None,
            confirm: false,
            status: String::new(),
        }
    }
}

impl Manager {
    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(outcome) => {
                    self.pending = None;
                    self.selected.clear();
                    match outcome {
                        Outcome::List(Ok(rows)) => {
                            self.status = format!("Đã tải {} Release", rows.len());
                            self.releases = rows;
                        }
                        Outcome::Deleted(Ok(message)) => {
                            self.status = message;
                            self.releases.clear();
                        }
                        _ => {
                            self.status = "Thao tác thất bại. Kiểm tra token, quyền và kết nối; tải lại danh sách.".into();
                            self.releases.clear();
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.releases.clear();
                    self.selected.clear();
                    self.status = "Tác vụ bị gián đoạn; hãy tải lại.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        ui.heading("Dọn dẹp Release GitHub");
        ui.label("Zinit-mid/TruTienDemo — chỉ xóa Release và tệp đính kèm, không xóa Git tag. Giữ v0.18.46 dùng để kiểm thử MSI.");
        ui.label("Token GitHub có quyền Contents: Read and write; chỉ giữ trong phiên, không lưu xuống đĩa.");
        let busy = self.pending.is_some();
        ui.add_enabled_ui(!busy && !self.confirm, |ui| {
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.token)
                        .password(true)
                        .hint_text("GitHub token"),
                )
                .changed()
            {
                self.releases.clear();
                self.selected.clear();
            }
            if ui
                .add_enabled(
                    !self.token.trim().is_empty(),
                    egui::Button::new("Tải danh sách"),
                )
                .clicked()
            {
                self.releases.clear();
                self.selected.clear();
                let token = self.token.trim().to_owned();
                let (tx, rx) = mpsc::channel();
                self.pending = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(Outcome::List(list(&token)));
                });
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
            ui.horizontal(|ui| {
                ui.label("Giữ số bản mới nhất:");
                if ui
                    .add(egui::DragValue::new(&mut self.keep).range(1..=1000))
                    .changed()
                {
                    self.selected.clear();
                }
                if ui.button("Chọn bản cũ").clicked() {
                    self.selected = candidates(&self.releases, self.keep);
                }
                if ui.button("Bỏ chọn").clicked() {
                    self.selected.clear();
                }
            });
            let allowed = candidates(&self.releases, self.keep);
            egui::ScrollArea::vertical()
                .max_height(330.0)
                .show(ui, |ui| {
                    for release in &self.releases {
                        let eligible = allowed.contains(&release.id);
                        let mut checked = self.selected.contains(&release.id);
                        if ui
                            .add_enabled(
                                eligible,
                                egui::Checkbox::new(
                                    &mut checked,
                                    format!(
                                        "{} — {}",
                                        release.tag_name,
                                        if eligible {
                                            "Có thể xóa"
                                        } else {
                                            "Giữ lại"
                                        }
                                    ),
                                ),
                            )
                            .changed()
                        {
                            if checked {
                                self.selected.insert(release.id);
                            } else {
                                self.selected.remove(&release.id);
                            }
                        }
                    }
                });
            if ui
                .add_enabled(
                    !self.selected.is_empty(),
                    egui::Button::new(format!("Xóa {} bản đã chọn…", self.selected.len())),
                )
                .clicked()
            {
                self.confirm = true;
            }
        });
        if self.confirm {
            ui.separator();
            ui.label(format!(
                "Xóa vĩnh viễn {} Release và tệp tải xuống?",
                self.selected.len()
            ));
            ui.horizontal(|ui| {
                if ui.button("Hủy").clicked() {
                    self.confirm = false;
                }
                if ui.button("Xác nhận xóa").clicked() {
                    self.confirm = false;
                    let token = self.token.trim().to_owned();
                    let selected = self.selected.clone();
                    let keep = self.keep;
                    let (tx, rx) = mpsc::channel();
                    self.pending = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(Outcome::Deleted(remove(&token, keep, &selected)));
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                }
            });
        }
        if busy {
            ui.spinner();
        }
        ui.label(&self.status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_newest_and_drafts() {
        let rows = (1..=8)
            .rev()
            .map(|id| Release {
                id,
                tag_name: id.to_string(),
                published_at: Some(id.to_string()),
                draft: id == 8,
                prerelease: id == 7,
            })
            .collect::<Vec<_>>();
        assert_eq!(candidates(&rows, 3), BTreeSet::from([1, 2, 3]));
        assert_eq!(candidates(&rows, 0), BTreeSet::from([1, 2, 3, 4, 5]));
        assert!(candidates(&rows, 10).is_empty());
    }
}
