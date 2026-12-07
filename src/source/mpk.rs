use super::{
    detect, identified, modified_ns, open_file, open_stamped, suffix, MpkScanReport, ScanItem,
};
use crate::catalog::{Group, MpkOrigin, Origin};
use anyhow::{ensure, Context, Result};
use md5::{Digest, Md5};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const RECORD_SIZE: usize = 20;
const MAX_RECORDS: usize = 5_000_000;
const HEAD_SIZE: usize = 40;
const MAX_SCAN_ENTRIES: usize = 100_000;
const MAX_COMPRESSED_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DECODE_SCAN_BYTES: u64 = 512 * 1024 * 1024;
const BLOCK_HEADER_SIZE: usize = 8;

#[derive(Clone, Copy)]
enum Compression {
    Lz4,
    Zstandard,
    StandardFrame,
}

impl Compression {
    fn detect(head: &[u8]) -> Option<Self> {
        match head.get(..4)? {
            b"ZZZ4" => Some(Self::Lz4),
            b"ZSTD" => Some(Self::Zstandard),
            b"\x28\xb5\x2f\xfd" => Some(Self::StandardFrame),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Lz4 => "ZZZ4",
            Self::Zstandard => "ZSTD",
            Self::StandardFrame => "Zstandard",
        }
    }
}

struct ScanBudget {
    entries: usize,
    probe_bytes: u64,
    models: usize,
    images: usize,
    unidentified: usize,
}

impl Default for ScanBudget {
    fn default() -> Self {
        Self {
            entries: MAX_SCAN_ENTRIES,
            probe_bytes: MAX_DECODE_SCAN_BYTES,
            models: 0,
            images: 0,
            unidentified: 0,
        }
    }
}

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

#[derive(Default)]
pub(super) struct PackSets {
    by_archive: HashMap<PathBuf, (PathBuf, u32)>,
    by_index: HashMap<PathBuf, Vec<(u32, PathBuf)>>,
}

impl PackSets {
    pub(super) fn open(
        folder: &Path,
        emit: &mut impl FnMut(ScanItem) -> Result<()>,
        check: &impl Fn() -> Result<()>,
    ) -> Result<Self> {
        let mut sets = Self::default();
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) => {
                emit(ScanItem::Warning(format!("{}: {error}", folder.display())))?;
                return Ok(sets);
            }
        };
        let mut indexes = Vec::new();
        let mut archives = Vec::new();
        for entry in entries {
            check()?;
            let path = match entry.and_then(|entry| Ok((entry.file_type()?, entry.path()))) {
                Ok((kind, path)) if kind.is_file() => path,
                Ok(_) => continue,
                Err(error) => {
                    emit(ScanItem::Warning(format!("{}: {error}", folder.display())))?;
                    continue;
                }
            };
            match suffix(&path.file_name().unwrap_or_default().to_string_lossy()).as_str() {
                "mpkinfo" => indexes.push(path),
                "mpk" => archives.push(path),
                _ => {}
            }
        }
        indexes.sort_unstable();
        let mut by_stem = HashMap::new();
        for index in &indexes {
            by_stem.entry(stem(index)).or_insert(index);
        }
        for archive in archives {
            check()?;
            let name = stem(&archive);
            let selected = by_stem.get(&name).map(|&index| (index, 0)).or_else(|| {
                // Try the longest matching index first, allowing digits in its stem.
                (1..name.len())
                    .rev()
                    .take_while(|&at| name.as_bytes()[at].is_ascii_digit())
                    .find_map(|at| {
                        let index = by_stem.get(&name[..at])?;
                        let suffix = &name[at..];
                        let number = suffix.parse().ok()?;
                        (number != 0).then_some((*index, number))
                    })
            });
            if let Some((index, number)) = selected {
                sets.by_archive
                    .insert(archive.clone(), (index.clone(), number));
                sets.by_index
                    .entry(index.clone())
                    .or_default()
                    .push((number, archive));
            }
        }
        for archives in sets.by_index.values_mut() {
            archives.sort_unstable();
        }
        Ok(sets)
    }

    pub(super) fn scan_index(
        &self,
        index: &Path,
        emit: &mut impl FnMut(ScanItem) -> Result<()>,
        check: &impl Fn() -> Result<()>,
    ) -> Result<()> {
        let archives = self.by_index.get(index).map_or(&[][..], Vec::as_slice);
        scan(index, archives, false, emit, check)
    }

    pub(super) fn scan_archive(
        &self,
        archive: &Path,
        expand: bool,
        emit: &mut impl FnMut(ScanItem) -> Result<()>,
        check: &impl Fn() -> Result<()>,
    ) -> Result<()> {
        let Some((index, number)) = self.by_archive.get(archive) else {
            return emit(ScanItem::Warning(format!(
                "{}: Thiếu tệp .mpkinfo cùng bộ với gói MPK",
                archive.display()
            )));
        };
        if expand {
            scan(index, &[(*number, archive.to_owned())], true, emit, check)?;
        }
        Ok(())
    }
}

fn scan(
    path: &Path,
    archives: &[(u32, PathBuf)],
    single: bool,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
    check: &impl Fn() -> Result<()>,
) -> Result<()> {
    let selected = archives.first().filter(|_| single);
    let source = selected.map_or(path, |(_, archive)| archive.as_path());
    let mut packs = match read_index(path, selected.map(|(number, _)| *number), check) {
        Ok(packs) => packs,
        Err(error) => {
            check()?;
            emit(ScanItem::Warning(format!("{}: {error:#}", path.display())))?;
            return Ok(());
        }
    };
    let mut budget = ScanBudget::default();
    let mut indexed_archives = BTreeSet::new();
    for (number, archive) in archives {
        if let Some(entries) = packs.remove(number) {
            let before = budget.entries;
            scan_pack(archive, entries, &mut budget, emit, check)?;
            if budget.entries < before {
                indexed_archives.insert(archive.clone());
            }
            if budget.entries == 0 {
                emit(ScanItem::Warning(format!(
                    "{}: đã tới giới hạn {MAX_SCAN_ENTRIES} mục cho lượt mở",
                    source.display()
                )))?;
                break;
            }
        } else if single {
            return emit(ScanItem::Warning(format!(
                "{}: MPKINFO không có mục cho gói này",
                archive.display()
            )));
        }
    }
    let missing = packs.len();
    if missing != 0 && budget.entries != 0 {
        emit(ScanItem::Warning(format!(
            "{}: thiếu {missing} phần .mpk được tham chiếu",
            path.display()
        )))?;
    }
    emit(ScanItem::MpkReport(MpkScanReport {
        source: source.to_owned(),
        archives: indexed_archives,
        indexed: MAX_SCAN_ENTRIES - budget.entries,
        models: budget.models,
        images: budget.images,
        unidentified: budget.unidentified,
    }))
}

fn scan_pack(
    archive: &Path,
    mut entries: Vec<Entry>,
    budget: &mut ScanBudget,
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
    let wrapped_pack = if archive_size >= 4 {
        if let Err(error) = reader.read_exact(&mut pack_head) {
            emit(ScanItem::Warning(format!(
                "{}: không đọc được gói: {error}",
                archive.display()
            )))?;
            return Ok(());
        }
        &pack_head == b"EZST"
    } else {
        false
    };
    entries.sort_unstable_by_key(|entry| (entry.offset, entry.id, entry.size));
    let mut rejected = 0usize;
    let mut unknown = 0usize;
    let mut undecoded = 0usize;
    let mut unreadable = 0usize;
    let mut previous = None;
    // None after a failed read, so the next entry seeks from the start of the file.
    let mut position = Some(if archive_size >= 4 { 4 } else { 0 });
    for entry in entries {
        check()?;
        if budget.entries == 0 {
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
        let mut head = [0; HEAD_SIZE];
        let head = &mut head[..entry.size.min(HEAD_SIZE as u64) as usize];
        let read = match position {
            Some(position) => reader.seek_relative(entry.offset as i64 - position as i64),
            None => reader.seek(SeekFrom::Start(entry.offset)).map(drop),
        }
        .and_then(|()| reader.read_exact(head));
        if read.is_err() {
            position = None;
            unreadable += 1;
            continue;
        }
        position = Some(entry.offset + head.len() as u64);

        let compression = Compression::detect(head);
        let decoded = if compression.is_some() {
            let probe = probe_compressed(&mut reader, entry, head, budget);
            if probe.moved {
                position = None;
            }
            if probe.decoded.is_none() {
                undecoded += 1;
            }
            probe.decoded
        } else {
            None
        };
        let (head, size, stored_size) = if let Some((inner, size)) = &decoded {
            (&inner[..], *size, Some(entry.size))
        } else {
            (&head[..], entry.size, None)
        };
        let ext = match head {
            [b'E', b'Z', b'S', b'T', ..] => "ezst",
            [b'Z', b'Z', b'Z', b'4', ..] => "zzz4",
            [b'Z', b'S', b'T', b'D', ..] => "zstd",
            [0x28, 0xb5, 0x2f, 0xfd, ..] => "zstd",
            [b'B', b'K', b'H', b'D', ..] => "bnk",
            _ => detect(head, "").1,
        };
        // EZST block packs can contain virtual ranges. Only expose recognizable headers.
        if wrapped_pack && stored_size.is_none() && ext.is_empty() {
            unknown += 1;
            continue;
        }
        let extension = match ext {
            "" => "bin".to_owned(),
            "MESSIAH TEXTURE" => "texture".to_owned(),
            "MESSIAH MESH" => "mesh".to_owned(),
            _ => ext.to_ascii_lowercase(),
        };
        let name = format!("{:016x}.{extension}", entry.id);
        let origin = Origin::Mpk(Box::new(MpkOrigin {
            archive: archive.to_owned(),
            archive_size,
            offset: entry.offset,
            file_id: entry.id,
            stored_size,
        }));
        let mut asset = identified(origin, &name, size, head);
        if ext == "bnk" {
            asset.group = Group::Audio;
        }
        if let Some(codec) = compression.filter(|_| stored_size.is_some()) {
            asset.detail = Some(format!(
                "Mục MPK đã giải nén từ {}. Xuất theo định dạng của dữ liệu bên trong.",
                codec.name()
            ));
        } else if matches!(ext, "ezst" | "zzz4" | "zstd") {
            asset.detail =
                Some("Khối dữ liệu Messiah. Có thể xuất byte lưu trữ nguyên bản.".into());
        }
        asset.modified_ns = stamp;
        match asset.group {
            Group::Model => budget.models += 1,
            Group::Image => budget.images += 1,
            _ if matches!(ext, "" | "ezst" | "zzz4" | "zstd") => budget.unidentified += 1,
            _ => {}
        }
        emit(ScanItem::Asset(asset))?;
        budget.entries -= 1;
    }
    if undecoded != 0 {
        emit(ScanItem::Warning(format!(
            "{}: giữ nguyên {undecoded} mục ZZZ4/ZSTD/Zstandard hỏng hoặc vượt giới hạn giải nén",
            archive.display()
        )))?;
    }
    if unknown != 0 {
        emit(ScanItem::Warning(format!(
            "{}: bỏ qua {unknown} mục chưa xác minh được vị trí trong gói EZST",
            archive.display()
        )))?;
    }
    if unreadable != 0 {
        emit(ScanItem::Warning(format!(
            "{}: bỏ qua {unreadable} mục không đọc được từ đĩa",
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

fn decoded_size(head: &[u8], stored_size: u64) -> Result<usize> {
    ensure!(
        head.len() >= BLOCK_HEADER_SIZE,
        "Đầu khối nén MPK bị cắt ngắn"
    );
    let codec = Compression::detect(head).context("Kiểu khối nén MPK chưa hỗ trợ")?;
    let size = if matches!(codec, Compression::StandardFrame) {
        let descriptor = head[4];
        ensure!(descriptor & 3 == 0, "Khung Zstandard yêu cầu từ điển");
        let single = descriptor & 0x20 != 0;
        let flag = descriptor >> 6;
        ensure!(
            single || flag != 0,
            "Khung Zstandard thiếu kích thước khai báo"
        );
        let at = if single { 5 } else { 6 };
        let n = 1usize << flag;
        let field = head
            .get(at..at + n)
            .context("Đầu khung Zstandard bị cắt ngắn")?;
        let mut bytes = [0; 8];
        bytes[..n].copy_from_slice(field);
        let size = u64::from_le_bytes(bytes)
            .checked_add(if n == 2 { 256 } else { 0 })
            .context("Kích thước khung vượt giới hạn")?;
        usize::try_from(size)?
    } else {
        word(head, 4) as usize
    };
    ensure!(
        (9..=MAX_COMPRESSED_ENTRY_BYTES).contains(&stored_size)
            && (1..=MAX_COMPRESSED_ENTRY_BYTES).contains(&(size as u64)),
        "Kích thước khối nén MPK vượt giới hạn hoặc rỗng"
    );
    Ok(size)
}

fn decode_entry(input: impl Read, stored_size: u64, expected: usize) -> Result<Vec<u8>> {
    let mut decoded = Vec::with_capacity(expected);
    decode_entry_with(input, stored_size, expected, |chunk| {
        decoded.extend_from_slice(chunk)
    })?;
    Ok(decoded)
}

/// Decodes a ZZZ4/ZSTD entry and streams the output to `sink`. ZSTD is decoded without
/// buffering the block; LZ4 blocks need the whole input and output in memory.
fn decode_entry_with(
    mut input: impl Read,
    stored_size: u64,
    expected: usize,
    mut sink: impl FnMut(&[u8]),
) -> Result<()> {
    ensure!(
        (9..=MAX_COMPRESSED_ENTRY_BYTES).contains(&stored_size)
            && (1..=MAX_COMPRESSED_ENTRY_BYTES).contains(&(expected as u64)),
        "Kích thước khối nén MPK vượt giới hạn"
    );
    let mut header = [0; BLOCK_HEADER_SIZE];
    input.read_exact(&mut header)?;
    let codec = Compression::detect(&header).context("Kiểu khối nén MPK đã thay đổi")?;
    if matches!(codec, Compression::StandardFrame) {
        let mut body = input.take(stored_size - BLOCK_HEADER_SIZE as u64);
        crate::zstd_frame::decode_with(
            header.as_slice().chain(&mut body),
            expected,
            MAX_COMPRESSED_ENTRY_BYTES,
            sink,
        )?;
        ensure!(body.limit() == 0, "Khung Zstandard bị cắt ngắn");
        return Ok(());
    }
    ensure!(
        decoded_size(&header, stored_size)? == expected,
        "Kích thước khối nén MPK đã thay đổi"
    );
    let mut body = input.take(stored_size - BLOCK_HEADER_SIZE as u64);
    match codec {
        Compression::Lz4 => {
            let mut compressed = Vec::with_capacity(stored_size as usize - BLOCK_HEADER_SIZE);
            body.read_to_end(&mut compressed)?;
            ensure!(
                compressed.len() as u64 == stored_size - BLOCK_HEADER_SIZE as u64,
                "Khối ZZZ4 bị cắt ngắn"
            );
            let mut decoded = vec![0; expected];
            let written = lz4_flex::block::decompress_into(&compressed, &mut decoded)
                .context("Dữ liệu LZ4 bên trong ZZZ4 không hợp lệ")?;
            ensure!(
                written == expected,
                "Kích thước sau khi giải nén ZZZ4 không khớp"
            );
            sink(&decoded);
            Ok(())
        }
        Compression::StandardFrame => unreachable!(),
        Compression::Zstandard => {
            crate::messiah_zstd::decode_with(header.as_slice().chain(&mut body), expected, sink)?;
            ensure!(body.limit() == 0, "Khối ZSTD ngắn hơn kích thước lưu");
            Ok(())
        }
    }
}

struct Probe {
    /// First bytes of the decoded data and its full size.
    decoded: Option<(Vec<u8>, u64)>,
    /// The reader is no longer right after the entry head.
    moved: bool,
}

/// Checks the whole compressed entry but keeps only the head of its output.
fn probe_compressed(
    reader: &mut (impl Read + Seek),
    entry: Entry,
    head: &[u8],
    budget: &mut ScanBudget,
) -> Probe {
    let skipped = Probe {
        decoded: None,
        moved: false,
    };
    let Ok(expected) = decoded_size(head, entry.size) else {
        return skipped;
    };
    let Some(remaining) = budget.probe_bytes.checked_sub(entry.size + expected as u64) else {
        return skipped;
    };
    budget.probe_bytes = remaining;
    let mut inner = Vec::with_capacity(HEAD_SIZE);
    let decoded = reader
        .seek(SeekFrom::Start(entry.offset))
        .map_err(anyhow::Error::from)
        .and_then(|_| {
            decode_entry_with(&mut *reader, entry.size, expected, |chunk| {
                let wanted = HEAD_SIZE - inner.len();
                inner.extend_from_slice(&chunk[..chunk.len().min(wanted)]);
            })
        })
        .is_ok();
    Probe {
        decoded: decoded.then_some((inner, expected as u64)),
        moved: true,
    }
}

pub(super) fn read_entry(
    entry: &MpkOrigin,
    size: u64,
    stamp: Option<u64>,
    run: impl FnOnce(&mut dyn Read) -> Result<()>,
) -> Result<()> {
    let stored_size = entry.stored_size.unwrap_or(size);
    ensure!(
        entry.offset <= entry.archive_size && stored_size <= entry.archive_size - entry.offset,
        "Mục MPK vượt phạm vi gói"
    );
    let mut file = open_stamped(&entry.archive, entry.archive_size, stamp)?;
    file.seek(SeekFrom::Start(entry.offset))?;
    let mut input = file.take(stored_size);
    if entry.stored_size.is_some() {
        ensure!(
            size <= MAX_COMPRESSED_ENTRY_BYTES,
            "Mục MPK vượt giới hạn giải nén"
        );
        let decoded = decode_entry(input, stored_size, size as usize)?;
        run(&mut decoded.as_slice())
    } else {
        run(&mut input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_zstd_frame_decodes() -> Result<()> {
        // Single segment, three-byte raw final block.
        let frame = [
            0x28, 0xb5, 0x2f, 0xfd, 0x20, 3, 0x19, 0, 0, b'a', b'b', b'c',
        ];
        assert_eq!(decoded_size(&frame, frame.len() as u64)?, 3);
        assert_eq!(
            decode_entry(frame.as_slice(), frame.len() as u64, 3)?,
            b"abc"
        );
        assert!(decode_entry(frame.as_slice(), frame.len() as u64, 4).is_err());
        assert!(decode_entry(&frame[..11], 12, 3).is_err());
        Ok(())
    }

    #[test]
    fn padded_shard_names_match_index() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let index = temp.path().join("assets.mpkinfo");
        let archive = temp.path().join("assets001.mpk");
        fs::write(&index, [])?;
        fs::write(&archive, [])?;
        let sets = PackSets::open(temp.path(), &mut |_| Ok(()), &|| Ok(()))?;
        assert_eq!(sets.by_archive.get(&archive), Some(&(index, 1)));
        Ok(())
    }
}
