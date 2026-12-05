use eframe::egui;
use game_asset_studio::media::audio::{Pcm, PREVIEW_SECONDS};

#[derive(Default)]
pub(super) struct Player {
    #[cfg(windows)]
    active: Option<(std::time::Instant, tempfile::TempPath)>,
}

impl Player {
    pub(super) fn controls(&mut self, ui: &mut egui::Ui, clip: &Pcm) -> anyhow::Result<()> {
        let channels = if clip.channels() == 1 {
            "Mono"
        } else {
            "Stereo"
        };
        ui.label(format!(
            "{channels} · {} Hz · {:.2} giây",
            clip.sample_rate(),
            clip.duration().as_secs_f64(),
        ));
        if clip.clipped_preview {
            ui.label(format!(
                "Nghe thử {PREVIEW_SECONDS} giây đầu. Xuất WAV lưu cả đoạn."
            ));
        }
        #[cfg(windows)]
        {
            self.playback_buttons(ui, clip)
        }
        #[cfg(not(windows))]
        {
            ui.label("Phát thử có trong bản Windows.");
            Ok(())
        }
    }

    pub(super) fn stop(&mut self) {
        #[cfg(windows)]
        if self.active.is_some() {
            // A null sound stops the active process-local PlaySound playback.
            unsafe { PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0) };
            self.active = None;
        }
    }

    #[cfg(windows)]
    fn playback_buttons(&mut self, ui: &mut egui::Ui, clip: &Pcm) -> anyhow::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use std::time::Instant;
        const SND_ASYNC: u32 = 0x0001;
        const SND_NODEFAULT: u32 = 0x0002;
        const SND_FILENAME: u32 = 0x0002_0000;
        if let Some((end, _)) = &self.active {
            let remaining = end.saturating_duration_since(Instant::now());
            if remaining.is_zero() || ui.button("Dừng").clicked() {
                self.stop();
                ui.ctx().request_repaint();
            } else {
                ui.ctx().request_repaint_after(remaining);
            }
        } else if ui.button("Nghe thử").clicked() {
            let mut file = tempfile::Builder::new().suffix(".wav").tempfile()?;
            clip.write_wav(file.as_file_mut())?;
            let path = file.into_temp_path();
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            // The filename is copied during the call. Keep the file alive until playback stops.
            let started = unsafe {
                PlaySoundW(
                    wide.as_ptr(),
                    std::ptr::null_mut(),
                    SND_ASYNC | SND_NODEFAULT | SND_FILENAME,
                )
            };
            anyhow::ensure!(started != 0, "Windows không phát được âm thanh");
            self.active = Some((Instant::now() + clip.duration(), path));
            ui.ctx().request_repaint();
        }
        Ok(())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
#[link(name = "winmm")]
unsafe extern "system" {
    fn PlaySoundW(sound: *const u16, module: *mut std::ffi::c_void, flags: u32) -> i32;
}
