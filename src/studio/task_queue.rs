use super::{catalog, egui, jobs, open_export_folder, queue, Job, RichText, Studio};

impl Studio {
    pub(super) fn can_submit(&self) -> bool {
        self.db.is_some()
    }

    pub(super) fn start(&mut self, request: Job, ctx: &egui::Context) {
        let Some(db) = &self.db else {
            return;
        };
        match queue::enqueue(db, &request) {
            Ok(entry) => {
                self.waiting_jobs.push(entry);
                self.advance_queue(ctx);
            }
            Err(error) => self.message = format!("Không thêm được tác vụ vào hàng đợi: {error:#}"),
        }
    }

    pub(super) fn advance_queue(&mut self, ctx: &egui::Context) {
        if self.queue_paused
            || self.job.is_some()
            || self.suspended.is_some()
            || self.waiting_jobs.is_empty()
        {
            return;
        }
        let Some(db) = &self.db else {
            return;
        };
        match queue::promote(db) {
            Ok(Some((id, request))) => {
                self.waiting_jobs.retain(|entry| entry.id != id);
                self.launch_worker(request, ctx);
            }
            Ok(None) => self.waiting_jobs.clear(),
            Err(error) => {
                self.queue_paused = true;
                self.message = format!("Không chạy được tác vụ kế tiếp: {error:#}");
            }
        }
    }

    pub(super) fn resume_pending(&mut self, ctx: &egui::Context) {
        if self.can_submit() && self.job.is_none() {
            if let Some(request) = self.suspended.take() {
                self.launch_worker(request, ctx);
            }
        }
    }

    pub(super) fn discard_pending(&mut self, ctx: &egui::Context) {
        if let Some(db) = &self.db {
            match catalog::remove_state(db, jobs::PENDING) {
                Ok(()) => {
                    self.suspended = None;
                    self.advance_queue(ctx);
                }
                Err(error) => self.message = format!("Không bỏ được tác vụ: {error:#}"),
            }
        }
    }

    pub(super) fn remove_waiting(&mut self, id: i64) {
        if let Some(db) = &self.db {
            match queue::remove(db, id) {
                Ok(()) => self.waiting_jobs.retain(|entry| entry.id != id),
                Err(error) => self.message = format!("Không bỏ được tác vụ đang chờ: {error:#}"),
            }
        }
    }

    pub(super) fn queue_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} tác vụ chờ", self.waiting_jobs.len()));
            if ui
                .add_enabled(
                    self.can_submit()
                        && (self.queue_paused
                            || self.job.is_some()
                            || !self.waiting_jobs.is_empty()),
                    egui::Button::new(if self.queue_paused {
                        "Chạy hàng đợi"
                    } else {
                        "Tạm dừng hàng đợi"
                    }),
                )
                .on_hover_text("Tạm dừng hàng đợi sau khi lượt đang chạy kết thúc.")
                .clicked()
            {
                self.queue_paused = !self.queue_paused;
                self.advance_queue(ctx);
            }
        });
        if self.suspended.is_some() {
            ui.label("Chọn Chạy tiếp hoặc Bỏ tác vụ ở thanh trạng thái.");
        }
        ui.separator();
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("task-queue")
            .show(ui, |ui| {
                for entry in &self.waiting_jobs {
                    ui.push_id(entry.id, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&entry.title).strong());
                            if ui.small_button("Bỏ khỏi hàng đợi").clicked() {
                                remove = Some(entry.id);
                            }
                        });
                        ui.label(&entry.detail);
                        ui.separator();
                    });
                }
                if !self.completed_jobs.is_empty() {
                    ui.heading("Kết quả gần đây");
                    for (index, run) in self.completed_jobs.iter().enumerate() {
                        ui.push_id(("completed", index), |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let status = if run.cancelled {
                                    "Đã hủy"
                                } else {
                                    "Đã kết thúc"
                                };
                                ui.label(format!(
                                    "{} · {status} · {} mục · {} cảnh báo",
                                    run.title, run.done, run.warnings
                                ));
                                if let Some(output) = &run.output {
                                    if ui
                                        .small_button("Mở thư mục xuất")
                                        .on_hover_text(output.display().to_string())
                                        .clicked()
                                    {
                                        if let Err(error) = open_export_folder(output) {
                                            self.message =
                                                format!("Không mở được thư mục xuất: {error:#}");
                                        }
                                    }
                                }
                            });
                            if let Some(output) = &run.output {
                                ui.label(output.display().to_string());
                            }
                            ui.separator();
                        });
                    }
                }
            });
        if let Some(id) = remove {
            self.remove_waiting(id);
        }
    }
}
