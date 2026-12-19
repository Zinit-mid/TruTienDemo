use crate::catalog::{
    Asset, Group, Origin, PckOrigin, SerializedSource, UnityObjectOrigin, UnityOrigin,
};
use anyhow::{anyhow, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{hash_map::Entry, BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::{read::ZipFile, ZipArchive};

pub mod godot_resource;
mod mpk;
mod pck;
mod serialized;
mod stored_archive;
mod unity;
mod unity_animation;
mod unity_rig;
pub(crate) use unity_animation::Samples as UnitySamples;
pub(crate) use unity_rig::Rig as UnityRig;
pub(crate) use unity_rig::SurfaceMaterial;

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
    if head.starts_with(b"\xabKTX 20\xbb\r\n\x1a\n") {
        return Some("KTX2");
    }
    if head.starts_with(b"\xabKTX 11\xbb\r\n\x1a\n") {
        return Some("KTX");
    }
    if head.starts_with(b"qoif") && head.len() >= 14 {
        return Some("QOI");
    }
    if head.starts_with(b"SPR\0") && head.len() >= 32 {
        return Some("SPR");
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
    if crate::media::is_pcx(head) {
        return Some("PCX");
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
    if head.starts_with(b"VTF\0") {
        return (
            Group::Image,
            "VTF",
            Some("Texture Valve VTF. Xem và xuất PNG cho ảnh 2D tương thích."),
        );
    }
    if head.starts_with(b"GST2") {
        return (Group::Image, "CTEX", Some("Texture bên trong Godot 4. Xem và chuyển đổi PNG, WebP, pixel 8-bit và BC1–BC5/BC7 được hỗ trợ."));
    }
    if crate::model::is_messiah_mesh_header(head) {
        return (
            Group::Model,
            "MESSIAH MESH",
            Some("Mesh tĩnh Messiah subtype 8. App thử đọc bố cục hình học khi xem hoặc xuất GLB."),
        );
    }
    if crate::media::is_messiah_texture(head) {
        return (Group::Image, "MESSIAH TEXTURE", Some("Texture Messiah. Xem và xuất PNG với mipmap ZSTD cục bộ và kiểu pixel được hỗ trợ."));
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
    if crate::media::is_ogg_opus(head) {
        return (Group::Audio, "OGG OPUS", None);
    }
    if let Some(format) = crate::media::godot_audio_format(head) {
        return (
            Group::Audio,
            format,
            Some("Âm thanh nhúng trong tài nguyên Godot 4."),
        );
    }
    if head.starts_with(b"RSCC") && matches!(ext, "sample" | "mp3str") {
        return (
            Group::Audio,
            "GODOT AUDIO RSCC",
            Some("Tài nguyên âm thanh Godot nén Zstandard."),
        );
    }
    if head.starts_with(b"RSRC") || head.starts_with(b"RSCC") {
        return (
            Group::Data,
            "GODOT RESOURCE",
            Some("Tài nguyên nhị phân Godot. Khung xem đọc lớp gốc và danh sách phụ thuộc."),
        );
    }
    for (sig, format) in [
        (b"OggS" as &[u8], "OGG"),
        (b"fLaC", "FLAC"),
        (b"ID3", "MP3"),
    ] {
        if head.starts_with(sig) {
            return (Group::Audio, format, None);
        }
    }
    if ext.eq_ignore_ascii_case("mp3")
        && head.len() >= 4
        && head[0] == 0xff
        && head[1] & 0xe0 == 0xe0
        && head[1] & 0x18 != 0x08
        && head[1] & 0x06 == 0x02
        && !matches!(head[2] & 0xf0, 0 | 0xf0)
        && head[2] & 0x0c != 0x0c
    {
        return (Group::Audio, "MP3", None);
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
            "Gói RAR. Chọn Trích xuất để giải nén từng tệp và nạp vào thư viện.",
        ),
        (
            b"MPQ\x1a",
            "MPQ",
            "Đã nhận diện MPQ. Chưa có bộ đọc nội dung",
        ),
        (
            b"\x34\x12\xaa\x55",
            "VPK",
            "Gói Valve VPK. Đọc danh mục v1/v2 và các phần dữ liệu đi kèm.",
        ),
        (
            b"PACK",
            "QUAKE PAK",
            "Gói Quake PAK. Đọc danh mục và tệp không nén.",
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
        Origin::UnityObject(object) => match &object.source {
            SerializedSource::File { path, .. } => {
                format!("unity-object:file:{}:{}", path.display(), object.path_id)
            }
            SerializedSource::Bundle { entry, .. } => format!(
                "unity-object:bundle:{}:{}:{}",
                entry.archive.display(),
                entry.path,
                object.path_id
            ),
        },
        Origin::Unity(entry) => format!("unity:{}:{}", entry.archive.display(), entry.path),
        Origin::Pck(entry) => format!("pck:{}:{}", entry.archive.display(), entry.path),
        Origin::StoredArchive(entry) => {
            format!("stored:{}:{}", entry.archive.display(), entry.path)
        }
        Origin::Mpk(entry) => format!(
            "mpk:{}:{:016x}:{}",
            entry.archive.display(),
            entry.file_id,
            entry.offset
        ),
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
        detail: detail.map(str::to_owned).or_else(|| {
            (format == "SPR")
                .then(|| crate::media::spr_summary(head))
                .flatten()
        }),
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MpkScanReport {
    pub source: PathBuf,
    pub archives: BTreeSet<PathBuf>,
    pub indexed: usize,
    pub models: usize,
    pub images: usize,
    pub unidentified: usize,
}

impl MpkScanReport {
    pub fn contains(&self, asset: &Asset) -> bool {
        matches!(&asset.origin, Origin::Mpk(entry) if self.archives.contains(&entry.archive))
    }

    pub fn visual_assets<'a>(&'a self, assets: &'a [Asset]) -> impl Iterator<Item = &'a Asset> {
        assets.iter().filter(|asset| {
            matches!(asset.group, Group::Model | Group::Image) && self.contains(asset)
        })
    }
}

impl std::fmt::Display for MpkScanReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Quét MPK {} · {} mục đã lập chỉ mục · Nhận diện {} mô hình 3D, {} ảnh hoặc texture · {} mục chưa nhận diện nội dung",
            self.source.display(), self.indexed, self.models, self.images, self.unidentified
        )
    }
}

pub enum ScanItem {
    Asset(Asset),
    Warning(String),
    Info(String),
    SourceFolder(PathBuf),
    MpkReport(MpkScanReport),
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

pub(crate) fn stored_archive_dependency(
    asset: &Asset,
    relative: &str,
    limit: u64,
) -> Result<Vec<u8>> {
    stored_archive::dependency(asset, relative, limit)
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
        let result = (|| -> Result<(Asset, bool)> {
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
            Ok((asset, serialized))
        })();
        match result {
            Ok((asset, true)) => {
                let Origin::Unity(entry) = &asset.origin else {
                    unreachable!()
                };
                let origin = SerializedSource::Bundle {
                    entry: (**entry).clone(),
                    size: asset.size,
                };
                let directory =
                    serialized::Directory::open(bundle.reader(index)?, asset.size, check);
                emit_serialized(asset, origin, directory, emit, check)?;
            }
            Ok((asset, false)) => emit(ScanItem::Asset(asset))?,
            Err(error) => emit(ScanItem::Warning(format!(
                "{} · mục {}: {error:#}",
                path.display(),
                index + 1
            )))?,
        }
    }
    Ok(())
}

fn emit_serialized(
    mut asset: Asset,
    source: SerializedSource,
    directory: Result<serialized::Directory>,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
    check: &impl Fn() -> Result<()>,
) -> Result<()> {
    asset.group = Group::Data;
    asset.format = "UNITY SERIALIZED".to_owned();
    let directory = match directory {
        Ok(directory) => directory,
        Err(error) => {
            check()?;
            let warning = format!("{}: {error:#}", asset.origin.display());
            asset.detail = Some(format!(
                "Không đọc được danh mục đối tượng Unity: {error:#}. Có thể lưu nguyên tệp."
            ));
            emit(ScanItem::Asset(asset))?;
            return emit(ScanItem::Warning(warning));
        }
    };
    asset.detail = Some(format!(
        "Unity {} · SerializedFile format {} · nền tảng {} · {} đối tượng",
        if directory.engine.is_empty() {
            "không rõ phiên bản"
        } else {
            &directory.engine
        },
        directory.version,
        directory.platform,
        directory.objects.len()
    ));
    let stamp = asset.modified_ns;
    emit(ScanItem::Asset(asset))?;
    for object in directory.objects {
        check()?;
        let (kind, group) = match object.class_id {
            1 => ("GameObject", Group::Data),
            21 => ("Material", Group::Data),
            28 => ("Texture2D", Group::Image),
            43 => ("Mesh", Group::Model),
            48 => ("Shader", Group::Data),
            74 => ("AnimationClip", Group::Animation),
            83 => ("AudioClip", Group::Audio),
            95 => ("Animator", Group::Animation),
            114 => ("MonoBehaviour", Group::Data),
            213 => ("Sprite", Group::Image),
            _ => ("Object", Group::Data),
        };
        let origin = Origin::UnityObject(Box::new(UnityObjectOrigin {
            source: source.clone(),
            path_id: object.path_id,
            class_id: object.class_id,
            offset: object.offset,
        }));
        let name = format!("{kind}-{}.unityobj", object.path_id);
        let mut asset = identified(origin, &name, object.size, &[]);
        asset.group = group;
        asset.format = format!("UNITY {}", kind.to_ascii_uppercase());
        asset.modified_ns = stamp;
        asset.detail = Some(format!(
            "{kind} · Class ID {} · Path ID {} · Xuất dữ liệu nhị phân gốc của đối tượng",
            object.class_id, object.path_id
        ));
        emit(ScanItem::Asset(asset))?;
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

pub(crate) fn inspect(path: &Path) -> Result<Asset> {
    let mut file = open_file(path)?;
    let metadata = file.metadata()?;
    let size = metadata.len();
    let head = prefix(&mut file)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut asset = identified(Origin::File(path.to_owned()), &name, size, &head);
    if asset.group == Group::Unknown
        && pck::embedded_range(&mut file, size)
            .ok()
            .flatten()
            .is_some()
    {
        asset.group = Group::Archive;
        asset.format = "PCK".to_owned();
        asset.detail = Some("Gói Godot PCK nhúng trong tệp thực thi.".into());
    }
    if serialized::recognizable(&head, size)
        || (asset.group == Group::Unknown && suffix(&name) == "assets")
    {
        asset.group = Group::Data;
        asset.format = "UNITY SERIALIZED".to_owned();
    }
    if let Some(format) = match suffix(&name).as_str() {
        "mpk" => Some("MPK"),
        "mpkinfo" => Some("MPKINFO"),
        _ => None,
    } {
        asset.group = Group::Archive;
        asset.format = format.to_owned();
        asset.detail = Some("Gói Messiah. Cần MPKINFO v3 và phần .mpk cùng thư mục.".into());
    }
    let vpk_index = asset.group == Group::Archive && asset.format == "VPK";
    if !vpk_index && suffix(&name) == "vpk" {
        if let Some(index) = stored_archive::part_index(&name) {
            let known_part =
                stored_archive::companion_index(path).is_some_and(|index| index.is_file());
            if known_part || asset.group == Group::Unknown {
                asset.group = Group::Archive;
                asset.format = "VPK PART".into();
                asset.detail = Some(format!(
                    "Phần dữ liệu VPK số {index}. Mở tệp *_dir.vpk để tra danh mục."
                ));
            }
        }
    }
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
    emit: impl FnMut(ScanItem) -> Result<()>,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    scan_inputs(inputs, false, emit, check)
}

pub(crate) fn scan_game(
    inputs: &[PathBuf],
    emit: impl FnMut(ScanItem) -> Result<()>,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    scan_inputs(inputs, true, emit, check)
}

fn scan_inputs(
    inputs: &[PathBuf],
    game: bool,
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
        if !game || !path.is_dir() {
            scan_path(&path, None, &mut emit, &check)?;
            continue;
        }

        let mut folders = GameFolders::default();
        for entry in WalkDir::new(&path)
            .follow_links(false)
            .into_iter()
            .filter_entry(include_game_entry)
        {
            check()?;
            // The scan below reports directory walk errors once.
            if let Ok(entry) = entry {
                if entry.file_type().is_dir() && is_unity_data(entry.path()) {
                    folders.data.insert(entry.into_path());
                }
            }
        }
        folders.installs.extend(
            folders
                .data
                .iter()
                .filter(|dir| *dir != &path)
                .filter_map(|dir| dir.parent().map(Path::to_owned)),
        );

        emit(ScanItem::Info(format!(
            "Quét thư mục game: {}",
            path.display()
        )))?;
        let mut data_roots: Vec<_> = folders.data.iter().collect();
        data_roots.sort_unstable();
        for root in data_roots {
            emit(ScanItem::Info(format!(
                "Tìm thấy thư mục dữ liệu Unity: {}",
                root.display()
            )))?;
        }
        let count = scan_path(&path, Some(&folders), &mut emit, &check)?;
        if count == 0 {
            emit(ScanItem::Warning(format!(
                "Không tìm thấy dữ liệu nhận diện được trong {}. Có thể tắt Tự tìm dữ liệu game trong Cài đặt để xem mọi tệp.",
                path.display()
            )))?;
        } else {
            emit(ScanItem::SourceFolder(path))?;
        }
    }
    Ok(())
}

fn is_unity_data(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        name.to_string_lossy()
            .to_ascii_lowercase()
            .ends_with("_data")
    }) && fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
        && (path.join("StreamingAssets").is_dir()
            || [
                "globalgamemanagers",
                "globalgamemanagers.assets",
                "resources.assets",
                "data.unity3d",
            ]
            .iter()
            .any(|marker| path.join(marker).is_file()))
}

#[derive(Default)]
struct GameFolders {
    data: HashSet<PathBuf>,
    installs: HashSet<PathBuf>,
}

impl GameFolders {
    fn unity_install<'a>(&self, file: &'a Path) -> Option<&'a Path> {
        file.ancestors()
            .skip(1)
            .find(|parent| self.installs.contains(*parent))
    }

    fn packs_only(&self, file: &Path) -> bool {
        for parent in file.ancestors().skip(1) {
            if self.data.contains(parent) {
                return false;
            }
            if self.installs.contains(parent) {
                return true;
            }
        }
        false
    }
}

fn include_game_entry(entry: &walkdir::DirEntry) -> bool {
    if entry.depth() == 0 || !entry.file_type().is_dir() {
        return true;
    }
    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
    !(name.starts_with("gameassets-")
        || (matches!(name.as_str(), "managed" | "plugins" | "il2cpp_data")
            && entry.path().parent().is_some_and(is_unity_data)))
}

fn is_macos_metadata(entry: &walkdir::DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    name == "__MACOSX" || name.starts_with("._")
}

fn scan_path(
    path: &Path,
    game: Option<&GameFolders>,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
    check: &impl Fn() -> Result<()>,
) -> Result<usize> {
    let entries = WalkDir::new(path).follow_links(false).into_iter();
    let mut count = 0;
    let mut reported_folders = HashSet::new();
    let mut mpk_folders = HashMap::new();
    for item in entries.filter_entry(|entry| {
        !is_macos_metadata(entry) && (game.is_none() || include_game_entry(entry))
    }) {
        check()?;
        let item = match item {
            Ok(item) if item.file_type().is_file() => item,
            Ok(_) => continue,
            Err(error) => {
                emit(ScanItem::Warning(error.to_string()))?;
                continue;
            }
        };
        let ext = suffix(&item.file_name().to_string_lossy());
        if game.is_some() && matches!(ext.as_str(), "dll" | "pdb") {
            continue;
        }
        if game.is_some() && ext == "exe" {
            let has_pck = open_file(item.path())
                .and_then(|mut f| {
                    let len = f.metadata()?.len();
                    Ok(pck::embedded_range(&mut f, len)?.is_some())
                })
                .unwrap_or(false);
            if !has_pck {
                continue;
            }
        }
        let asset = match inspect(item.path()) {
            Ok(asset) => asset,
            Err(error) => {
                emit(ScanItem::Warning(format!(
                    "{}: {error:#}",
                    item.path().display()
                )))?;
                continue;
            }
        };
        if let Some(folders) = game {
            // Keep recognized containers even outside Unity's data directory.
            // Unknown files with common container extensions are candidates only.
            let candidate = asset.group == Group::Unknown
                && matches!(
                    asset.format.as_str(),
                    "PAK" | "UCAS" | "UTOC" | "BND" | "BHD" | "BDT" | "CPK" | "ARC" | "WAD"
                );
            if !candidate
                && (asset.group == Group::Unknown
                    || (folders.packs_only(item.path())
                        && asset.group != Group::Archive
                        && asset.format != "UNITY SERIALIZED"))
            {
                continue;
            }
            if candidate {
                emit(ScanItem::Info(format!(
                    "Gói dữ liệu tiềm năng (chưa xác minh định dạng): {}",
                    item.path().display()
                )))?;
            }
            let folder = folders.unity_install(item.path()).or_else(|| {
                if matches!(
                    asset.format.as_str(),
                    "PCK" | "MPK" | "MPKINFO" | "VPK" | "QUAKE PAK"
                ) {
                    item.path().parent()
                } else {
                    None
                }
            });
            if let Some(folder) = folder {
                if !reported_folders.contains(folder) {
                    reported_folders.insert(folder.to_owned());
                    emit(ScanItem::SourceFolder(folder.to_owned()))?;
                }
            }
        }
        count += 1;
        match asset {
            asset if matches!(asset.format.as_str(), "MPKINFO" | "MPK") => {
                let index = asset.format == "MPKINFO";
                emit(ScanItem::Asset(asset))?;
                let parent = item.path().parent().context("Thiếu thư mục gói MPK")?;
                let sets = match mpk_folders.entry(parent.to_owned()) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => entry.insert(mpk::PackSets::open(parent, emit, check)?),
                };
                if index {
                    sets.scan_index(item.path(), emit, check)?;
                } else {
                    // The directory walk opens the matching index once for the whole set.
                    sets.scan_archive(item.path(), item.depth() == 0, emit, check)?;
                }
            }
            asset if asset.group == Group::Archive && asset.format == "PCK" => {
                scan_pck(item.path(), asset, emit, check)?;
            }
            asset if asset.group == Group::Archive && asset.format == "UNITYFS" => {
                scan_unity(item.path(), asset, emit, check)?;
            }
            asset
                if asset.group == Group::Archive
                    && matches!(asset.format.as_str(), "VPK" | "QUAKE PAK") =>
            {
                stored_archive::scan(item.path(), asset, emit, check)?;
            }
            asset if asset.format == "VPK PART" && item.depth() == 0 => {
                emit(ScanItem::Asset(asset))?;
                if let Some(index) = stored_archive::companion_index(item.path()) {
                    match inspect(&index) {
                        Ok(container)
                            if container.group == Group::Archive && container.format == "VPK" =>
                        {
                            stored_archive::scan(&index, container, emit, check)?;
                        }
                        _ => emit(ScanItem::Warning(format!(
                            "Thiếu chỉ mục VPK tương thích: {}",
                            index.display()
                        )))?,
                    }
                }
            }
            asset if asset.format == "UNITY SERIALIZED" => {
                let origin = SerializedSource::File {
                    path: item.path().to_owned(),
                    size: asset.size,
                };
                let directory = open_stamped(item.path(), asset.size, asset.modified_ns)
                    .and_then(|file| serialized::Directory::open(file, asset.size, check));
                emit_serialized(asset, origin, directory, emit, check)?;
            }
            asset => {
                let archive = asset.group == Group::Archive && asset.format == "ZIP";
                emit(ScanItem::Asset(asset))?;
                if archive {
                    scan_archive(item.path(), emit, check)?;
                }
            }
        }
    }
    Ok(count)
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
        Origin::Mpk(entry) => mpk::read_entry(entry, asset.size, asset.modified_ns, run),
        Origin::StoredArchive(entry) => {
            stored_archive::read(entry, asset.size, asset.modified_ns, run)
        }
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
            let mut bundle = open_unity_entry(entry, asset.size, asset.modified_ns)?;
            run(&mut bundle.reader(entry.index)?)
        }
        Origin::UnityObject(object) => match &object.source {
            SerializedSource::File { path, size } => {
                ensure!(
                    object.offset <= *size && asset.size <= size - object.offset,
                    "Đối tượng Unity vượt phạm vi tệp"
                );
                let mut file = open_stamped(path, *size, asset.modified_ns)?;
                file.seek(SeekFrom::Start(object.offset))?;
                run(&mut file.take(asset.size))
            }
            SerializedSource::Bundle { entry, size } => {
                let mut bundle = open_unity_entry(entry, *size, asset.modified_ns)?;
                run(&mut bundle.reader_range(entry.index, object.offset, asset.size)?)
            }
        },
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

fn open_unity_entry(entry: &UnityOrigin, size: u64, stamp: Option<u64>) -> Result<unity::Bundle> {
    let file = open_stamped(&entry.archive, entry.archive_size, stamp)?;
    let bundle = unity::Bundle::open(file, entry.archive_size)?;
    ensure!(
        unity::safe_path(&entry.path)
            && bundle
                .entries
                .get(entry.index)
                .is_some_and(|item| item.path == entry.path && item.size == size),
        "Mục UnityFS đã thay đổi. Hãy quét lại"
    );
    Ok(bundle)
}

pub(crate) fn unity_desktop_revision(asset: &Asset) -> Result<String> {
    let Origin::UnityObject(object) = &asset.origin else {
        return Err(anyhow!("Nguồn không phải đối tượng Unity"));
    };
    match &object.source {
        SerializedSource::File { path, size } => {
            let file = open_stamped(path, *size, asset.modified_ns)?;
            serialized::desktop_revision(file, *size)
        }
        SerializedSource::Bundle { entry, size } => {
            let mut bundle = open_unity_entry(entry, *size, asset.modified_ns)?;
            serialized::desktop_revision(bundle.reader(entry.index)?, *size)
        }
    }
}

pub(crate) fn unity_mesh_rig(asset: &Asset, joint_count: usize) -> Result<Option<UnityRig>> {
    with_unity_scene(asset, |directory, id, read| {
        unity_rig::find(directory, id, joint_count, read)
    })
}

pub(crate) fn unity_mesh_materials(
    asset: &Asset,
    slots: usize,
) -> Result<Vec<Option<SurfaceMaterial>>> {
    let Origin::UnityObject(mesh) = &asset.origin else {
        return Err(anyhow!("Nguồn không phải Mesh Unity"));
    };
    with_unity_scene(asset, |directory, id, read| {
        unity_rig::find_materials(directory, id, slots, mesh, asset.modified_ns, read)
    })
}

fn with_unity_scene<T>(
    asset: &Asset,
    parse: impl FnOnce(
        serialized::Directory,
        i64,
        &mut dyn FnMut(u64, u64) -> Result<Vec<u8>>,
    ) -> Result<T>,
) -> Result<T> {
    let Origin::UnityObject(object) = &asset.origin else {
        return Err(anyhow!("Nguồn không phải đối tượng Unity"));
    };
    let id = object.path_id;
    match &object.source {
        SerializedSource::File { path, size } => {
            let mut file = open_stamped(path, *size, asset.modified_ns)?;
            let directory = serialized::Directory::open(&mut file, *size, &|| Ok(()))?;
            parse(directory, id, &mut |offset, size| {
                file.seek(SeekFrom::Start(offset))?;
                let mut data = vec![0; size as usize];
                file.read_exact(&mut data)?;
                Ok(data)
            })
        }
        SerializedSource::Bundle { entry, size } => {
            let mut bundle = open_unity_entry(entry, *size, asset.modified_ns)?;
            let directory =
                serialized::Directory::open(bundle.reader(entry.index)?, *size, &|| Ok(()))?;
            parse(directory, id, &mut |offset, size| {
                let mut data = vec![0; size as usize];
                bundle
                    .reader_range(entry.index, offset, size)?
                    .read_exact(&mut data)?;
                Ok(data)
            })
        }
    }
}

pub(crate) fn unity_resource_stream(
    asset: &Asset,
    name: &str,
    offset: u64,
    size: u64,
    limit: u64,
) -> Result<Vec<u8>> {
    let Origin::UnityObject(object) = &asset.origin else {
        return Err(anyhow!("Nguồn không phải đối tượng Unity"));
    };
    ensure!(size <= limit, "Dữ liệu tài nguyên Unity vượt giới hạn đọc");
    let archived = name.strip_prefix("archive:/");
    let path = archived.unwrap_or(name);
    ensure!(
        unity::safe_path(path),
        "Đường dẫn dữ liệu tài nguyên Unity không an toàn"
    );
    ensure!(
        suffix(path) == "ress" || suffix(path) == "resource",
        "Unity chỉ đọc tệp dữ liệu .resS hoặc .resource"
    );
    let mut data = Vec::new();
    match &object.source {
        SerializedSource::File {
            path: source,
            size: source_size,
        } => {
            open_stamped(source, *source_size, asset.modified_ns)?;
            ensure!(archived.is_none(), "Tệp rời Unity không có gói chứa {name}");
            let parent = source
                .parent()
                .context("Không tìm thấy thư mục nguồn Unity")?
                .canonicalize()?;
            let target = parent
                .join(path)
                .canonicalize()
                .with_context(|| format!("Thiếu tệp dữ liệu tài nguyên {name}"))?;
            ensure!(
                target.starts_with(parent),
                "Tệp dữ liệu tài nguyên nằm ngoài thư mục nguồn"
            );
            let mut file = open_file(&target)?;
            let length = file.metadata()?.len();
            ensure!(
                offset <= length && size <= length - offset,
                "Dữ liệu tài nguyên vượt phạm vi tệp"
            );
            file.seek(SeekFrom::Start(offset))?;
            file.take(size).read_to_end(&mut data)?;
        }
        SerializedSource::Bundle {
            entry,
            size: entry_size,
        } => {
            let mut bundle = open_unity_entry(entry, *entry_size, asset.modified_ns)?;
            let parent = entry.path.rsplit_once('/').map(|(parent, _)| parent);
            let sibling = parent.map(|parent| format!("{parent}/{path}"));
            let basename = path.rsplit('/').next().unwrap_or(path);
            let sibling_basename = parent.map(|parent| format!("{parent}/{basename}"));
            let mut matches = bundle.entries.iter().enumerate().filter(|(_, item)| {
                item.path == path
                    || sibling.as_ref() == Some(&item.path)
                    || (archived.is_some()
                        && (item.path == basename || sibling_basename.as_ref() == Some(&item.path)))
            });
            let index = matches
                .next()
                .with_context(|| format!("Thiếu dữ liệu tài nguyên {name} trong UnityFS"))?
                .0;
            ensure!(
                matches.next().is_none(),
                "Tệp dữ liệu tài nguyên trùng đường dẫn trong UnityFS"
            );
            bundle
                .reader_range(index, offset, size)?
                .read_to_end(&mut data)?;
        }
    }
    ensure!(
        data.len() as u64 == size,
        "Dữ liệu tài nguyên Unity bị cắt ngắn"
    );
    Ok(data)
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

#[cfg(test)]
mod game_scan_tests {
    use super::*;

    #[test]
    fn pack_signature_alone_does_not_confirm_quake() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("unknown.pak");
        let fixture = b"PACK\x00\x00\x00\x00\x03\x00\x00\x00";
        fs::write(&file, fixture)?;
        let mut assets = Vec::new();
        let mut warnings = 0;
        scan(
            &[file],
            |item| {
                match item {
                    ScanItem::Asset(asset) => assets.push(asset),
                    ScanItem::Warning(_) => warnings += 1,
                    _ => (),
                }
                Ok(())
            },
            || Ok(()),
        )?;
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].group, Group::Unknown);
        assert_eq!(assets[0].format, "PAK");
        assert_eq!(warnings, 1);
        assert_eq!(bytes(&assets[0], 1024)?, fixture);
        Ok(())
    }

    #[test]
    fn indexed_pack_reads_original_raw_entry_and_skips_unknown_compression() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("indexed.pak");
        let payload = b"original synthetic fixture";
        let mut fixture = b"PACK".to_vec();
        for word in [2_u32, 32 + payload.len() as u32 + 1, 32] {
            fixture.extend(word.to_le_bytes());
        }
        fixture.resize(32, 0);
        fixture.extend(payload);
        fixture.push(0);
        for word in [
            1_u32,
            32,
            payload.len() as u32,
            payload.len() as u32,
            2,
            32 + payload.len() as u32,
            10,
            0x1000_0001,
        ] {
            fixture.extend(word.to_le_bytes());
        }
        fs::write(&file, fixture)?;
        let mut assets = Vec::new();
        scan(
            &[file],
            |item| {
                if let ScanItem::Asset(asset) = item {
                    assets.push(asset);
                }
                Ok(())
            },
            || Ok(()),
        )?;
        assert_eq!(assets.len(), 2);
        assert_eq!(assets[0].format, "PACK INDEX16");
        assert_eq!(assets[1].name, "00000001.bin");
        assert_eq!(bytes(&assets[1], 1024)?, payload);
        Ok(())
    }

    #[test]
    fn indexed_pack_with_quake_like_header_is_not_misclassified() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("ambiguous.pak");
        let mut fixture = b"PACK".to_vec();
        for word in [12_u32, 64, 32] {
            fixture.extend(word.to_le_bytes());
        }
        fixture.resize(64, 0);
        for id in 0..12_u32 {
            for word in [id, 32, 1, 1] {
                fixture.extend(word.to_le_bytes());
            }
        }
        fs::write(&file, fixture)?;
        let mut assets = Vec::new();
        scan(
            &[file],
            |item| {
                if let ScanItem::Asset(asset) = item {
                    assets.push(asset);
                }
                Ok(())
            },
            || Ok(()),
        )?;
        assert_eq!(assets[0].format, "PACK INDEX16");
        assert_eq!(assets.len(), 13);
        Ok(())
    }

    #[test]
    fn smart_scan_retains_unverified_container_candidates() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir_all(root.join("Sample_Data/StreamingAssets"))?;
        fs::create_dir_all(root.join("Other"))?;
        fs::write(root.join("Other/sample.pak"), b"opaque fixture")?;
        fs::write(root.join("Other/sample.7z"), b"7z\xbc\xaf\x27\x1c")?;
        fs::write(root.join("Other/readme.txt"), b"unrelated")?;
        let mut assets = Vec::new();
        scan_game(
            &[root.to_owned()],
            |item| {
                if let ScanItem::Asset(asset) = item {
                    assets.push(asset);
                }
                Ok(())
            },
            || Ok(()),
        )?;
        assert_eq!(assets.len(), 2);
        let candidate = assets
            .iter()
            .find(|asset| asset.name == "sample.pak")
            .unwrap();
        assert_eq!(candidate.group, Group::Unknown);
        assert_eq!(bytes(candidate, 1024)?, b"opaque fixture");
        assert!(assets.iter().any(|asset| asset.format == "7Z"));
        Ok(())
    }
}
