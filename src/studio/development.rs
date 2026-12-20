use anyhow::Context;
use eframe::egui;
use std::{fs, io::Write, path::Path, process::Command};

const HTML: &[u8] = include_bytes!("../../development/studio.html");

fn launch(database: &Path) -> anyhow::Result<()> {
    let dir = database
        .parent()
        .context("Thiếu thư mục thư viện")?
        .join("development");
    fs::create_dir_all(&dir)?;
    let page = dir.join("Game-Development-Studio.html");
    let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
    temp.write_all(HTML)?;
    temp.flush()?;
    temp.persist(&page)?;
    let launcher = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(launcher).arg(page).spawn()?;
    Ok(())
}

pub(super) fn show(ui: &mut egui::Ui, db: &Path, message: &mut String) {
    egui::ScrollArea::vertical().show(ui,|ui|{
        ui.label("Chỉnh nhân vật, chuyển động và bản đồ GLB trên máy. Không cần kết nối mạng.");
        ui.add_space(10.0);
        if ui.button("Mở trình chỉnh sửa 3D").clicked(){
            *message=match launch(db){
                Ok(())=>"Đã yêu cầu mở trình chỉnh sửa trong trình duyệt mặc định.".into(),
                Err(e)=>format!("Không mở được trình chỉnh sửa: {e:#}"),
            };
        }
        if ui.button("Lưu bản HTML dùng riêng…").clicked(){
            if let Some(path)=rfd::FileDialog::new().set_file_name("Game-Development-Studio.html").add_filter("HTML",&["html"]).save_file(){
                *message=match fs::write(&path,HTML){
                    Ok(())=>format!("Đã lưu {}",path.display()),
                    Err(e)=>format!("Không lưu được: {e}"),
                };
            }
        }
        ui.separator();
        ui.heading("Từ thư viện đến Game-Demo");
        for line in [
            "1. Xuất mô hình từ thư viện thành GLB tự chứa hoặc dùng GLB của bạn.",
            "2. Mở trình chỉnh sửa và chọn Mở GLB. Xem thử chuyển động, chỉnh vật liệu hoặc gắn trang bị.",
            "3. Xuất GLB hoặc gói Game-Demo vào thư mục mới. Kiểm tra lại trong game trước khi thay tài nguyên.",
        ]{ui.label(line);}
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn embeds_offline_studio() {
        let html = std::str::from_utf8(super::HTML).unwrap();
        assert!(html.contains("Game Development Studio"));
        assert!(!html.contains("<script src="));
    }
}
