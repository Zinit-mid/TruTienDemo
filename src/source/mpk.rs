use super::{detect, identified, modified_ns, open_file, suffix, ScanItem};
use crate::catalog::{Group, MpkOrigin, Origin};
use anyhow::{ensure, Context, Result};
use md5::{Digest, Md5};
use std::collections::HashMap;
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

const RECORD_SIZE: usize = 20;
const MAX_RECORDS: usize = 5_000_000;
const HEAD_SIZE: usize = 32;
const MAX_SCAN_ENTRIES: usize = 100_000;

#[derive(Clone, Copy)]
struct Entry {
    id: u64,
    offset: u64,
    size: u64,
}

fn read_index(
    path: &Path,
    selected: Option<u32>,
    check: &impl Fn() -> Result<()>,
) -> Result<HashMap<u32, Vec<Entry>>> {
    let file = open_file(path)?;
    let length = file.metadata()?.len();
    ensure!(
        (8..=(24 + MAX_RECORDS * RECORD_SIZE) as u64).contains(&length),
        "Kích thước MPKINFO ngoài giới hạn"
    );
    let mut bytes = Vec::new();
    file.take(length).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == length, "MPKINFO bị cắt ngắn");
    ensure!(word(&bytes, 0) == 3, "Chỉ hỗ trợ MPKINFO phiên bản 3");
    let count = word(&bytes, 4) as usize;
    ensure!(count <= MAX_RECORDS, "MPKINFO vượt giới hạn số mục");
    let body_end = 8 + count * RECORD_SIZE;
    // Published v3 layouts place the shard field at opposite ends of a record.
    let (records, pack_at, id_at) = if bytes.len() == body_end
        || (bytes.len() == body_end + 16
            && Md5::digest(&bytes[..body_end])[..] == bytes[body_end..])
    {
        (&bytes[8..body_end], 16, 0)
    } else if bytes.len() == body_end + 16 && bytes[8..24].iter().all(|&byte| byte == 0) {
        (&bytes[24..], 0, 4)
    } else {
        anyhow::bail!("Bố cục hoặc kích thước MPKINFO v3 chưa hỗ trợ");
    };
    let mut packs = HashMap::<u32, Vec<Entry>>::new();
    for (index, record) in records.as_chunks::<RECORD_SIZE>().0.iter().enumerate() {
        if index.is_multiple_of(4096) {
            check()?;
        }
        let pack = word(record, pack_at) >> 1;
        let size = u64::from(word(record, id_at + 12));
        if size == 0 || selected.is_some_and(|selected| selected != pack) {
            continue;
        }
        packs.entry(pack).or_default().push(Entry {
            id: u64::from(word(record, id_at)) | (u64::from(word(record, id_at + 4)) << 32),
            offset: u64::from(word(record, id_at + 8)),
            size,
        });
    }
    Ok(packs)
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn pack_number(index: &str, archive: &str) -> Option<u32> {
    let part = archive.strip_prefix(index)?;
    if part.is_empty() {
        return Some(0);
    }
    if part.starts_with('0') || !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

pub(super) fn matching_index(archive: &Path) -> Result<(PathBuf, u32)> {
    let base = stem(archive);
    let parent = archive.parent().context("Thiếu thư mục MPK")?;
    let mut selected = None;
    for item in fs::read_dir(parent)? {
        let item = item?;
        let path = item.path();
        if !item.file_type()?.is_file() || suffix(&item.file_name().to_string_lossy()) != "mpkinfo"
        {
            continue;
        }
        let name = stem(&path);
        let Some(pack) = pack_number(&name, &base) else {
            continue;
        };
        if selected
            .as_ref()
            .is_none_or(|(_, _, length)| name.len() > *length)
        {
            selected = Some((path, pack, name.len()));
        }
    }
    selected
        .map(|(path, pack, _)| (path, pack))
        .context("Thiếu tệp .mpkinfo cùng bộ với gói MPK")
}

pub(super) fn scan(
    path: &Path,
    selection: Option<(u32, &Path)>,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
    check: &impl Fn() -> Result<()>,
) -> Result<()> {
    let mut packs = match read_index(path, selection.map(|(number, _)| number), check) {
        Ok(packs) => packs,
        Err(error) => {
            check()?;
            emit(ScanItem::Warning(format!("{}: {error:#}", path.display())))?;
            return Ok(());
        }
    };
    let mut remaining = MAX_SCAN_ENTRIES;
    if let Some((number, archive)) = selection {
        if let Some(entries) = packs.remove(&number) {
            scan_pack(archive, entries, &mut remaining, emit, check)?;
        } else {
            emit(ScanItem::Warning(format!(
                "{}: MPKINFO không có mục cho gói này",
                archive.display()
            )))?;
        }
        return report_limit(archive, remaining, emit);
    }

    let parent = path.parent().context("Thiếu thư mục MPKINFO")?;
    let base = stem(path);
    let mut archives = Vec::new();
    for item in fs::read_dir(parent)? {
        check()?;
        let item = item?;
        let archive = item.path();
        if !item.file_type()?.is_file() || suffix(&item.file_name().to_string_lossy()) != "mpk" {
            continue;
        }
        if let Some(number) = pack_number(&base, &stem(&archive)) {
            archives.push((number, archive));
        }
    }
    archives.sort_unstable();
    for (number, archive) in archives {
        if let Some(entries) = packs.remove(&number) {
            scan_pack(&archive, entries, &mut remaining, emit, check)?;
            if remaining == 0 {
                return report_limit(path, remaining, emit);
            }
        }
    }
    let missing = packs.len();
    if missing != 0 {
        emit(ScanItem::Warning(format!(
            "{}: thiếu {missing} phần .mpk được tham chiếu",
            path.display()
        )))?;
    }
    Ok(())
}

fn report_limit(
    path: &Path,
    remaining: usize,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
) -> Result<()> {
    if remaining == 0 {
        emit(ScanItem::Warning(format!(
            "{}: đã tới giới hạn {MAX_SCAN_ENTRIES} mục cho lượt mở",
            path.display()
        )))?;
    }
    Ok(())
}

fn scan_pack(
    archive: &Path,
    mut entries: Vec<Entry>,
    remaining: &mut usize,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
    check: &impl Fn() -> Result<()>,
) -> Result<()> {
    let (file, metadata) = match open_file(archive).and_then(|file| Ok((file.metadata()?, file))) {
        Ok((metadata, file)) => (file, metadata),
        Err(error) => {
            emit(ScanItem::Warning(format!(
                "{}: {error:#}",
                archive.display()
            )))?;
            return Ok(());
        }
    };
    let archive_size = metadata.len();
    let stamp = modified_ns(&metadata);
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut pack_head = [0; 4];
    let wrapped_pack = archive_size >= 4 && {
        reader.read_exact(&mut pack_head)?;
        reader.seek_relative(-4)?;
        &pack_head == b"EZST"
    };
    entries.sort_unstable_by_key(|entry| (entry.offset, entry.id, entry.size));
    let mut rejected = 0usize;
    let mut unknown = 0usize;
    let mut previous = None;
    let mut position = 0;
    for entry in entries {
        check()?;
        if *remaining == 0 {
            break;
        }
        let key = (entry.offset, entry.id);
        if entry.offset > archive_size
            || entry.size > archive_size - entry.offset
            || previous == Some(key)
        {
            rejected += 1;
            continue;
        }
        previous = Some(key);
        reader.seek_relative(entry.offset as i64 - position as i64)?;
        let mut head = [0; HEAD_SIZE];
        let head = &mut head[..entry.size.min(HEAD_SIZE as u64) as usize];
        reader.read_exact(head)?;
        position = entry.offset + head.len() as u64;
        let ext = match head {
            [b'E', b'Z', b'S', b'T', ..] => "ezst",
            [b'Z', b'Z', b'Z', b'4', ..] => "zzz4",
            [b'B', b'K', b'H', b'D', ..] => "bnk",
            _ => detect(head, "").1,
        };
        // EZST block packs can contain virtual ranges. Only expose recognizable headers.
        if wrapped_pack && ext.is_empty() {
            unknown += 1;
            continue;
        }
        let extension = if ext.is_empty() {
            "bin".to_owned()
        } else {
            ext.to_ascii_lowercase()
        };
        let name = format!("{:016x}.{extension}", entry.id);
        let origin = Origin::Mpk(Box::new(MpkOrigin {
            archive: archive.to_owned(),
            archive_size,
            offset: entry.offset,
            file_id: entry.id,
        }));
        let mut asset = identified(origin, &name, entry.size, head);
        if ext == "bnk" {
            asset.group = Group::Audio;
        }
        if matches!(ext, "ezst" | "zzz4") {
            asset.detail =
                Some("Khối dữ liệu Messiah. Có thể xuất byte lưu trữ nguyên bản.".into());
        }
        asset.modified_ns = stamp;
        emit(ScanItem::Asset(asset))?;
        *remaining -= 1;
    }
    if unknown != 0 {
        emit(ScanItem::Warning(format!(
            "{}: bỏ qua {unknown} mục chưa xác minh được vị trí trong gói EZST",
            archive.display()
        )))?;
    }
    if rejected != 0 {
        emit(ScanItem::Warning(format!(
            "{}: bỏ qua {rejected} mục trùng hoặc vượt phạm vi gói",
            archive.display()
        )))?;
    }
    Ok(())
}
