use crate::catalog::{Asset, Group, Origin, PckOrigin, UnityOrigin};
use anyhow::{anyhow, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::{read::ZipFile, ZipArchive};

mod pck;
mod unity;

pub const MAX_ZIP_ENTRY: u64 = 4 * 1024 * 1024 * 1024;
const MAX_ZIP_RATIO: u64 = 1000;
const HEADER_SIZE: usize = 8192;

fn prefix(reader: &mut impl Read) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(HEADER_SIZE);
    reader.take(HEADER_SIZE as u64).read_to_end(&mut data)?;
    Ok(data)
}

pub fn suffix(name: &str) -> String {
    name.rsplit_once('.')
        .map_or("", |(_, ext)| ext)
        .to_ascii_lowercase()
}

fn graphics(head: &[u8], ext: &str) -> Option<&'static str> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("PNG");
    }
    if head.starts_with(b"\xff\xd8\xff") {
        return Some("JPEG");
    }
    if head.starts_with(b"DDS ") {
        return Some("DDS");
    }
    if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        return Some("GIF");
    }
    if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        return Some("WEBP");
    }
    if head.starts_with(b"BM") && head.len() >= 26 {
        return Some("BMP");
    }
    if ext == "tga"
        && head.len() >= 18
        && matches!(head[2], 1..=3 | 9..=11)
        && matches!(head[16], 8 | 15 | 16 | 24 | 32)
    {
        return Some("TGA");
    }
    None
}

pub fn detect<'a>(head: &[u8], ext: &'a str) -> (Group, &'a str, Option<&'static str>) {
    if head.starts_with(b"GST2") {
        return (Group::Image, "CTEX", Some("Texture bên trong Godot 4. Xem và chuyển đổi PNG, WebP, pixel 8-bit và BC1–BC5/BC7 được hỗ trợ."));
    }
    if let Some(format) = graphics(head, ext) {
        return (Group::Image, format, None);
    }
    if [b"PK\x03\x04", b"PK\x05\x06", b"PK\x07\x08"]
        .iter()
        .any(|sig| head.starts_with(*sig))
    {
        return (Group::Archive, "ZIP", None);
    }
    if head.starts_with(b"glTF") && head.len() >= 12 {
        return (Group::Model, "GLB", None);
    }
    if ext == "gltf" && head.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'{') {
        return (
            Group::Model,
            "GLTF",
            Some("Có thể cần các tệp .bin và texture đi kèm"),
        );
    }
    if ext == "obj"
        && std::str::from_utf8(head).is_ok_and(|v| {
            v.lines()
                .any(|line| line.starts_with("v ") || line.starts_with("f "))
        })
    {
        return (
            Group::Model,
            "OBJ",
            Some("Xuất nguyên tệp. Chế độ xem 3D hỗ trợ glTF/GLB"),
        );
    }
    if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE") {
        return (Group::Audio, "WAV", None);
    }
    for (sig, format) in [
        (b"OggS" as &[u8], "OGG"),
        (b"fLaC", "FLAC"),
        (b"ID3", "MP3"),
    ] {
        if head.starts_with(sig) {
            return (Group::Audio, format, Some("Xuất nguyên tệp"));
        }
    }
    for (sig, format, message) in [
        (
            b"UnityFS\0" as &[u8],
            "UnityFS",
            "Gói UnityFS. Quét danh mục và tệp bên trong.",
        ),
        (
            b"GDPC",
            "PCK",
            "Gói Godot PCK. Quét tệp PCK độc lập format 2–4.",
        ),
        (
            b"\xc1\x83\x2a\x9e",
            "UASSET",
            "Đã nhận diện định dạng gói Unreal. Chưa có bộ đọc nội dung",
        ),
        (
            b"7z\xbc\xaf\x27\x1c",
            "7Z",
            "Đã nhận diện 7z. Chưa có bộ đọc nội dung",
        ),
        (
            b"Rar!\x1a\x07",
            "RAR",
            "Đã nhận diện RAR. Chưa có bộ đọc nội dung",
        ),
        (
            b"MPQ\x1a",
            "MPQ",
            "Đã nhận diện MPQ. Chưa có bộ đọc nội dung",
        ),
        (
            b"\x34\x12\xaa\x55",
            "VPK",
            "Đã nhận diện VPK. Chưa có bộ đọc nội dung",
        ),
        (b"BSA\0", "BSA", "Đã nhận diện BSA. Chưa có bộ đọc nội dung"),
        (b"BTDX", "BA2", "Đã nhận diện BA2. Chưa có bộ đọc nội dung"),
    ] {
        if head.starts_with(sig) {
            return (Group::Archive, format, Some(message));
        }
    }
    if ext == "json"
        && std::str::from_utf8(head).is_ok_and(|v| v.trim_start().starts_with(['{', '[']))
    {
        return (Group::Data, "JSON", None);
    }
    (
        Group::Unknown,
        ext,
        Some("Chưa nhận diện từ nội dung. Có thể lưu bản sao nguyên tệp"),
    )
}

fn identified(origin: Origin, name: &str, size: u64, head: &[u8]) -> Asset {
    let ext = suffix(name);
    let (group, format, detail) = detect(head, &ext);
    let key = match &origin {
        Origin::File(path) => format!("file:{}", path.display()),
        Origin::Zip {
            archive,
            index,
            name,
            ..
        } => format!("zip:{}:{index}:{name}", archive.display()),
        Origin::Unity(entry) => format!("unity:{}:{}", entry.archive.display(), entry.path),
        Origin::Pck(entry) => format!("pck:{}:{}", entry.archive.display(), entry.path),
    };
    let id = format!("{:x}", Sha256::digest(key.as_bytes()));
    Asset {
        id,
        name: name.to_owned(),
        group,
        format: if format.is_empty() {
            "—".to_owned()
        } else {
            format.to_ascii_uppercase()
        },
        origin,
        size,
        modified_ns: None,
        detail: detail.map(str::to_owned),
        favorite: false,
        custom_group: None,
        sha256: None,
    }
}

fn safe_entry<R: Read>(entry: &ZipFile<'_, R>) -> Result<()> {
    let name = entry.name();
    ensure!(
        entry.enclosed_name().is_some(),
        "Đường dẫn ZIP không hợp lệ: {name}"
    );
    ensure!(
        !name.starts_with(['/', '\\'])
            && !name.contains(['\0', ':'])
            && name.split(['/', '\\']).all(|part| part != ".."),
        "Đường dẫn ZIP vượt khỏi gói: {name}"
    );
    ensure!(
        entry
            .unix_mode()
            .is_none_or(|mode| mode & 0o170000 != 0o120000),
        "Đã bỏ qua liên kết tượng trưng: {name}"
    );
    ensure!(
        entry.size() <= MAX_ZIP_ENTRY
            && entry.size()
                <= entry
                    .compressed_size()
                    .saturating_mul(MAX_ZIP_RATIO)
                    .max(1024 * 1024),
        "Kích thước hoặc tỷ lệ giải nén ZIP vượt ngưỡng: {name}"
    );
    Ok(())
}

pub enum ScanItem {
    Asset(Asset),
    Warning(String),
}

fn scan_archive(
    path: &Path,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
    check: &impl Fn() -> Result<()>,
) -> Result<()> {
    let mut zip = match open_file(path).and_then(|file| Ok(ZipArchive::new(file)?)) {
        Ok(zip) => zip,
        Err(error) => return emit(ScanItem::Warning(format!("{}: {error:#}", path.display()))),
    };
    for index in 0..zip.len() {
        check()?;
        let read_entry = (|| -> Result<Option<Asset>> {
            let mut entry = zip.by_index(index)?;
            if entry.is_dir() {
                return Ok(None);
            }
            safe_entry(&entry)?;
            let origin = Origin::Zip {
                archive: path.to_owned(),
                index,
                name: entry.name().to_owned(),
                crc: entry.crc32(),
            };
            let name = entry
                .name()
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("tệp")
                .to_owned();
            let head = prefix(&mut entry)?;
            Ok(Some(identified(origin, &name, entry.size(), &head)))
        })();
        match read_entry {
            Ok(Some(asset)) => emit(ScanItem::Asset(asset))?,
            Ok(None) => (),
            Err(error) => emit(ScanItem::Warning(format!(
                "{} · mục {index}: {error:#}",
                path.display()
            )))?,
        }
    }
    Ok(())
}

fn scan_pck(
    path: &Path,
    mut asset: Asset,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
    check: &impl Fn() -> Result<()>,
) -> Result<()> {
    let stamp = asset.modified_ns;
    let length = asset.size;
    let opened = (|| -> Result<_> {
        let dir = pck::Directory::open(open_stamped(path, length, stamp)?, length)?;
        let file = open_stamped(path, length, stamp)?;
        Ok((dir, file))
    })();
    let (mut dir, mut file) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            asset.detail = Some(format!("Không mở được danh mục PCK: {error:#}"));
            emit(ScanItem::Asset(asset))?;
            return emit(ScanItem::Warning(format!("{}: {error:#}", path.display())));
        }
    };
    let [major, minor, patch] = dir.engine;
    asset.detail = Some(format!(
        "Godot {major}.{minor}.{patch} · PCK format {} · {} mục trong danh mục",
        dir.version,
        dir.count()
    ));
    emit(ScanItem::Asset(asset))?;
    let mut seen = HashSet::new();
    loop {
        check()?;
        let record = match dir.next_record() {
            Ok(Some(record)) => record,
            Ok(None) => break,
            Err(error) => return emit(ScanItem::Warning(format!("{}: {error:#}", path.display()))),
        };
        let index = record.index;
        let result = (|| -> Result<_> {
            let Some(entry) = dir.entry(record)? else {
                return Ok(None);
            };
            ensure!(
                seen.insert(entry.path.clone()),
                "Mục PCK trùng đường dẫn: {}",
                entry.path
            );
            file.seek(SeekFrom::Start(entry.offset))?;
            let head = prefix(&mut (&mut file).take(entry.length))?;
            let mut entry_asset = asset_for_pck(path, length, stamp, entry, &head);
            if entry_asset.detail.is_none() {
                entry_asset.detail = Some(format!("Tệp trong Godot PCK format {}", dir.version));
            }
            Ok(Some(entry_asset))
        })();
        match result {
            Ok(Some(entry)) => emit(ScanItem::Asset(entry))?,
            Ok(None) => (),
            Err(error) => emit(ScanItem::Warning(format!(
                "{} · mục {}: {error:#}",
                path.display(),
                index + 1
            )))?,
        }
    }
    Ok(())
}

fn asset_for_pck(
    path: &Path,
    archive_size: u64,
    stamp: Option<u64>,
    entry: pck::Entry,
    head: &[u8],
) -> Asset {
    let name = entry.path.rsplit('/').next().unwrap_or("tệp").to_owned();
    let origin = Origin::Pck(Box::new(PckOrigin {
        archive: path.to_owned(),
        path: entry.path,
        offset: entry.offset,
        archive_size,
        checksum: entry.checksum,
    }));
    let mut asset = identified(origin, &name, entry.length, head);
    asset.modified_ns = stamp;
    asset
}

pub(crate) fn pck_dependency(asset: &Asset, relative: &str, limit: u64) -> Result<Vec<u8>> {
    let Origin::Pck(entry) = &asset.origin else {
        return Err(anyhow!("Nguồn không phải mục PCK"));
    };
    let PckOrigin {
        archive,
        path,
        archive_size,
        ..
    } = entry.as_ref();
    let prefix = path.rsplit_once('/').map_or("", |(parent, _)| parent);
    let name = if prefix.is_empty() {
        relative.to_owned()
    } else {
        format!("{prefix}/{relative}")
    };
    let mut directory = pck::Directory::open(
        open_stamped(archive, *archive_size, asset.modified_ns)?,
        *archive_size,
    )?;
    while let Some(record) = directory.next_record()? {
        if let Ok(Some(entry)) = directory.entry(record) {
            if entry.path == name {
                let source = asset_for_pck(archive, *archive_size, asset.modified_ns, entry, &[]);
                return bytes(&source, limit);
            }
        }
    }
    Err(anyhow!("Thiếu tệp phụ res://{name} trong PCK"))
}

fn scan_unity(
    path: &Path,
    mut asset: Asset,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
    check: &impl Fn() -> Result<()>,
) -> Result<()> {
    let length = asset.size;
    let stamp = asset.modified_ns;
    let mut bundle = match unity::Bundle::open(open_stamped(path, length, stamp)?, length) {
        Ok(bundle) => bundle,
        Err(error) => {
            asset.detail = Some(format!("Không mở được danh mục UnityFS: {error:#}"));
            emit(ScanItem::Asset(asset))?;
            return emit(ScanItem::Warning(format!("{}: {error:#}", path.display())));
        }
    };
    asset.detail = Some(format!(
        "Unity {} · UnityFS format {} · {} mục trong danh mục",
        bundle.revision,
        bundle.version,
        bundle.entries.len()
    ));
    emit(ScanItem::Asset(asset))?;
    let mut seen = HashSet::new();
    for index in 0..bundle.entries.len() {
        check()?;
        let result = (|| -> Result<Asset> {
            let entry = &bundle.entries[index];
            ensure!(
                unity::safe_path(&entry.path),
                "Đường dẫn UnityFS không an toàn"
            );
            ensure!(
                seen.insert(entry.path.clone()),
                "Mục UnityFS trùng đường dẫn: {}",
                entry.path
            );
            let size = entry.size;
            let serialized = entry.flags & 4 != 0;
            let origin = Origin::Unity(Box::new(UnityOrigin {
                archive: path.to_owned(),
                archive_size: length,
                index,
                path: entry.path.clone(),
            }));
            let name = entry.path.rsplit('/').next().unwrap_or("tệp").to_owned();
            let head = if serialized {
                Vec::new()
            } else {
                prefix(&mut bundle.reader(index)?)?
            };
            let mut asset = identified(origin, &name, size, &head);
            asset.modified_ns = stamp;
            if serialized {
                asset.group = Group::Data;
                asset.format = "UNITY SERIALIZED".to_owned();
                asset.detail = Some(
                    "Tệp Unity SerializedFile. Xuất nguyên tệp. Chưa đọc đối tượng bên trong."
                        .to_owned(),
                );
            }
            Ok(asset)
        })();
        match result {
            Ok(asset) => emit(ScanItem::Asset(asset))?,
            Err(error) => emit(ScanItem::Warning(format!(
                "{} · mục {}: {error:#}",
                path.display(),
                index + 1
            )))?,
        }
    }
    Ok(())
}

pub(crate) fn unity_dependency(asset: &Asset, relative: &str, limit: u64) -> Result<Vec<u8>> {
    let Origin::Unity(entry) = &asset.origin else {
        return Err(anyhow!("Nguồn không phải mục UnityFS"));
    };
    let name = entry.path.rsplit_once('/').map_or_else(
        || relative.to_owned(),
        |(parent, _)| format!("{parent}/{relative}"),
    );
    ensure!(unity::safe_path(&name), "Đường dẫn tệp phụ không an toàn");
    let file = open_stamped(&entry.archive, entry.archive_size, asset.modified_ns)?;
    let mut bundle = unity::Bundle::open(file, entry.archive_size)?;
    let (index, dependency) = bundle
        .entries
        .iter()
        .enumerate()
        .find(|(_, dependency)| dependency.path == name)
        .ok_or_else(|| anyhow!("Thiếu tệp phụ {name} trong UnityFS"))?;
    ensure!(dependency.size <= limit, "Tệp phụ vượt giới hạn đọc");
    let mut bytes = Vec::new();
    bundle.reader(index)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn inspect(path: &Path) -> Result<Asset> {
    let mut file = open_file(path)?;
    let metadata = file.metadata()?;
    let size = metadata.len();
    let head = prefix(&mut file)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut asset = identified(Origin::File(path.to_owned()), &name, size, &head);
    asset.modified_ns = modified_ns(&metadata);
    Ok(asset)
}

fn modified_ns(metadata: &fs::Metadata) -> Option<u64> {
    metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos()
        .try_into()
        .ok()
}

pub fn scan(
    inputs: &[PathBuf],
    mut emit: impl FnMut(ScanItem) -> Result<()>,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    for input in inputs {
        check()?;
        let path = match input.canonicalize() {
            Ok(path) => path,
            Err(error) => {
                emit(ScanItem::Warning(format!("{}: {error}", input.display())))?;
                continue;
            }
        };
        for item in WalkDir::new(&path).follow_links(false) {
            check()?;
            let item = match item {
                Ok(item) if item.file_type().is_file() => item,
                Ok(_) => continue,
                Err(error) => {
                    emit(ScanItem::Warning(error.to_string()))?;
                    continue;
                }
            };
            match inspect(item.path()) {
                Ok(asset) if asset.group == Group::Archive && asset.format == "PCK" => {
                    scan_pck(item.path(), asset, &mut emit, &check)?;
                }
                Ok(asset) if asset.group == Group::Archive && asset.format == "UNITYFS" => {
                    scan_unity(item.path(), asset, &mut emit, &check)?;
                }
                Ok(asset) => {
                    let archive = asset.group == Group::Archive && asset.format == "ZIP";
                    emit(ScanItem::Asset(asset))?;
                    if archive {
                        scan_archive(item.path(), &mut emit, &check)?;
                    }
                }
                Err(error) => emit(ScanItem::Warning(format!(
                    "{}: {error:#}",
                    item.path().display()
                )))?,
            }
        }
    }
    Ok(())
}

fn open_file(path: &Path) -> Result<File> {
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "Nguồn đã mất hoặc không còn là tệp thường"
    );
    File::open(path).with_context(|| format!("Mở {}", path.display()))
}

fn open_stamped(path: &Path, size: u64, stamp: Option<u64>) -> Result<File> {
    let file = open_file(path)?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.len() == size && stamp.is_none_or(|value| modified_ns(&metadata) == Some(value)),
        "Nguồn đã thay đổi. Hãy quét lại"
    );
    Ok(file)
}

pub fn read(asset: &Asset, run: impl FnOnce(&mut dyn Read) -> Result<()>) -> Result<()> {
    match &asset.origin {
        Origin::File(path) => run(&mut open_stamped(path, asset.size, asset.modified_ns)?),
        Origin::Pck(entry) => {
            let file = open_stamped(&entry.archive, entry.archive_size, asset.modified_ns)?;
            pck::read_entry(
                file,
                entry.archive_size,
                entry.offset,
                asset.size,
                &entry.checksum,
                run,
            )
        }
        Origin::Unity(entry) => {
            let file = open_stamped(&entry.archive, entry.archive_size, asset.modified_ns)?;
            let mut bundle = unity::Bundle::open(file, entry.archive_size)?;
            ensure!(
                unity::safe_path(&entry.path)
                    && bundle
                        .entries
                        .get(entry.index)
                        .is_some_and(|item| { item.path == entry.path && item.size == asset.size }),
                "Mục UnityFS đã thay đổi. Hãy quét lại"
            );
            run(&mut bundle.reader(entry.index)?)
        }
        Origin::Zip {
            archive,
            index,
            name,
            crc,
        } => {
            let mut zip = ZipArchive::new(open_file(archive)?)?;
            let mut entry = zip.by_index(*index)?;
            safe_entry(&entry)?;
            ensure!(
                entry.name() == name && entry.crc32() == *crc && entry.size() == asset.size,
                "Mục trong gói đã thay đổi. Hãy quét lại"
            );
            run(&mut entry)
        }
    }
}

pub fn bytes(asset: &Asset, limit: u64) -> Result<Vec<u8>> {
    ensure!(
        asset.size <= limit,
        "Tệp vượt giới hạn xem trước ({} MiB)",
        limit / (1024 * 1024)
    );
    let mut buf = Vec::new();
    read(asset, |input| {
        input.take(limit + 1).read_to_end(&mut buf)?;
        ensure!(
            buf.len() as u64 == asset.size,
            "Tệp đã thay đổi hoặc bị hỏng"
        );
        Ok(())
    })?;
    Ok(buf)
}

pub fn copy_and_hash(
    asset: &Asset,
    mut output: impl io::Write,
    check: impl Fn() -> Result<()>,
) -> Result<String> {
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    read(asset, |input| {
        let mut copied = 0_u64;
        loop {
            check()?;
            let n = input.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            copied += n as u64;
            if copied > asset.size {
                return Err(anyhow!("Kích thước nguồn đã thay đổi"));
            }
            output.write_all(&buffer[..n])?;
            digest.update(&buffer[..n]);
        }
        ensure!(copied == asset.size, "Tệp đã bị cắt ngắn");
        Ok(())
    })?;
    Ok(format!("{:x}", digest.finalize()))
}
