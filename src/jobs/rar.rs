use super::{atomic, prepare_folder, scan, Control, Mode, Progress, Run};
use crate::{
    catalog::{self, Asset, Origin},
    source,
};
use anyhow::{ensure, Context, Result};
use rar_rs::{ArchiveReader, ExtractOptions, OpenOptions};
use rusqlite::Connection;
use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const MAX_ENTRIES: usize = 100_000;
const MAX_ENTRY_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024 * 1024;

pub fn can_extract(asset: &Asset) -> bool {
    asset.format == "RAR" && matches!(asset.origin, Origin::File(_))
}

pub(super) fn extract(
    db: &Connection,
    asset: &Asset,
    target: &Path,
    run: &mut Run<impl FnMut(Progress)>,
) -> Result<(PathBuf, Option<String>)> {
    let Origin::File(input) = &asset.origin else {
        anyhow::bail!("Chỉ trích xuất được tệp RAR trên ổ đĩa");
    };
    let control = run.control;
    control.check()?;
    verify_source(asset, input)?;
    check_folder(target)?;
    let target = target.canonicalize()?;
    let mut archive = ArchiveReader::open_with(input, OpenOptions::new().max_kdf_strength(15))
        .context("Không mở được gói RAR. Kiểm tra gói có bị hỏng, thiếu phần hoặc cần mật khẩu")?;
    ensure!(!archive.has_encrypted_headers(), "Gói RAR cần mật khẩu");
    let files: Vec<_> = archive
        .entries()
        .filter(|entry| !entry.is_dir())
        .take(MAX_ENTRIES + 1)
        .map(|entry| {
            let ordinary =
                entry.host_os_name() != "Unix" || matches!(entry.attributes() & 0xf000, 0 | 0x8000);
            (
                entry.id(),
                entry.name().to_owned(),
                entry.size(),
                entry.is_encrypted(),
                ordinary,
                entry.damaged(),
            )
        })
        .collect();
    ensure!(!files.is_empty(), "Gói RAR không có tệp để trích xuất");
    ensure!(
        files.len() <= MAX_ENTRIES,
        "Gói RAR vượt giới hạn 100.000 tệp"
    );
    run.progress.total = Some(files.len());
    let options = ExtractOptions {
        max_unpacked_bytes: Some(MAX_ENTRY_BYTES),
        max_total_unpacked_bytes: Some(MAX_TOTAL_BYTES),
        max_dict_size: Some(256 * 1024 * 1024),
        ..Default::default()
    };
    let mut visited = HashSet::new();
    let mut extracted = 0;
    let mut first_error = None;
    for (id, name, size, locked, ordinary, damaged) in files {
        control.check()?;
        run.change(name.clone());
        let result = (|| -> Result<u64> {
            ensure!(!locked, "Tệp cần mật khẩu");
            ensure!(ordinary, "Bỏ qua mục không phải tệp thường");
            ensure!(!damaged, "Đầu tệp trong gói RAR bị hỏng");
            ensure!(size <= MAX_ENTRY_BYTES, "Tệp vượt giới hạn 4 GiB");
            ensure!(
                size <= MAX_TOTAL_BYTES.saturating_sub(run.progress.bytes),
                "Tổng đầu ra vượt giới hạn 16 GiB"
            );
            let relative = safe_path(&name)?;
            ensure!(
                visited.insert(relative.to_ascii_lowercase()),
                "Tên tệp trùng trong gói RAR"
            );
            let output = output_path(&target, &relative)?;
            let (_, bytes) = atomic(&output, control, None, |file| {
                let mut writer = CheckedWriter {
                    file,
                    control,
                    remaining: size,
                };
                let copied =
                    archive.copy_entry_to_with_options(id, &mut writer, options.clone())?;
                ensure!(
                    copied == size && writer.remaining == 0,
                    "Kích thước tệp giải nén không khớp"
                );
                Ok(())
            })?;
            Ok(bytes)
        })();
        match result {
            Ok(bytes) => {
                extracted += 1;
                run.progress.bytes += bytes;
            }
            Err(error) if control.mode() != Mode::Cancelled => {
                let message = format!("{name:?}: {error:#}");
                first_error.get_or_insert_with(|| message.clone());
                run.warn(message);
            }
            Err(error) => return Err(error),
        }
        run.progress.done += 1;
    }
    verify_source(asset, input)?;
    ensure!(
        extracted > 0,
        "Không trích xuất được RAR. {}",
        first_error.unwrap_or_default()
    );
    run.record(format!(
        "Đã trích xuất {extracted} tệp từ {}. Đang nạp vào thư viện.",
        asset.name
    ));
    run.progress.done = 0;
    run.progress.bytes = 0;
    run.progress.total = None;
    let first_image = scan(db, std::slice::from_ref(&target), false, run)?;
    control.check()?;
    catalog::add_source_folders(db, [target.clone()].into())?;
    Ok((target, first_image))
}

fn verify_source(asset: &Asset, path: &Path) -> Result<()> {
    let current = source::inspect(path)?;
    ensure!(
        current.format == "RAR"
            && current.size == asset.size
            && asset
                .modified_ns
                .is_none_or(|stamp| current.modified_ns == Some(stamp)),
        "Gói RAR đã thay đổi. Hãy quét lại thư mục nguồn"
    );
    Ok(())
}

fn safe_path(name: &str) -> Result<String> {
    let path = name.replace('\\', "/");
    ensure!(
        path.len() <= 4096 && path.split('/').count() <= 32,
        "Đường dẫn trong RAR quá dài"
    );
    for part in path.split('/') {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        let reserved = matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|suffix| {
                matches!(
                    suffix,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            });
        ensure!(
            !part.is_empty()
                && part.len() <= 255
                && !part.ends_with([' ', '.'])
                && !reserved
                && !part.contains(['<', '>', ':', '"', '|', '?', '*'])
                && !part.chars().any(char::is_control),
            "Đường dẫn trong RAR không hợp lệ"
        );
    }
    Ok(path)
}

fn check_folder(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(metadata.is_dir(), "Thư mục đầu ra đã bị thay thế");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "Thư mục đầu ra là điểm liên kết"
        );
    }
    Ok(())
}

fn output_path(root: &Path, relative: &str) -> Result<PathBuf> {
    let mut folder = root.to_owned();
    let mut parts = relative.rsplitn(2, '/');
    let filename = parts.next().context("Thiếu tên tệp trong RAR")?;
    if let Some(dirs) = parts.next() {
        for part in dirs.split('/') {
            folder = prepare_folder(&folder, part)?;
            check_folder(&folder)?;
        }
    }
    check_folder(&folder)?;
    Ok(folder.join(filename))
}

struct CheckedWriter<'a> {
    file: &'a mut fs::File,
    control: &'a Control,
    remaining: u64,
}

impl Write for CheckedWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.control.check().map_err(io::Error::other)?;
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::other(
                "Dữ liệu giải nén vượt kích thước đã khai báo",
            ));
        }
        let written = self.file.write(bytes)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::safe_path;

    #[test]
    fn rar_names_cannot_escape_or_target_windows_devices() {
        assert_eq!(safe_path("anh\\quái.png").unwrap(), "anh/quái.png");
        for invalid in [
            "../file",
            "a\\..\\file",
            "/file",
            "C:\\file",
            "x/a:alt",
            "x/NUL.png",
            "COM¹.txt",
            "a./file",
            "//host/file",
        ] {
            assert!(safe_path(invalid).is_err(), "{invalid}");
        }
    }
}
