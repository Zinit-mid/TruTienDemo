#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod model_view;
mod studio;

use eframe::egui;
use std::path::PathBuf;

fn data_dir() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
    }
    .unwrap_or_else(std::env::temp_dir)
    .join("GameAssetStudio")
}

fn main() -> eframe::Result {
    let icon = image::load_from_memory(include_bytes!("../assets/studio.png"))
        .expect("Ảnh biểu tượng tích hợp")
        .into_rgba8();
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([1320.0, 820.0])
        .with_min_inner_size([980.0, 660.0])
        .with_drag_and_drop(true)
        .with_icon(egui::IconData {
            width: icon.width(),
            height: icon.height(),
            rgba: icon.into_raw(),
        });
    eframe::run_native(
        "Game Asset Studio",
        eframe::NativeOptions {
            viewport,
            depth_buffer: 24,
            ..Default::default()
        },
        Box::new(|cc| {
            let mut studio = studio::Studio::new(&cc.egui_ctx, cc.gl.as_deref(), data_dir());
            let sources = std::env::args_os().skip(1).map(PathBuf::from).collect();
            studio.open_inputs(sources, &cc.egui_ctx);
            Ok(Box::new(studio))
        }),
    )
}
