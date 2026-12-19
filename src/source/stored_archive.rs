use super::{
    identified, modified_ns, open_file, open_stamped, prefix, unity, ScanItem, MAX_ZIP_ENTRY,
};
use crate::catalog::{Asset, Origin, StoredArchiveOrigin, VpkPart};
use anyhow::{bail, ensure, Context, Result};
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MAX_DIRECTORY: u64 = 64 * 1024 * 1024;
const MAX_PACK_DECOMPRESSED: u64 = 64 * 1024 * 1024;
const MAX_RECORDS: usize = 200_000;
const INLINE: u16 = 0x7fff;
const PACK_UCL_OLD: u8 = 0x01;
const PACK_UCL: u8 = 0x20;

struct Record {
    path: String,
    invalid_name: bool,
    offset: u64,
    size: u64,
    preload_offset: u64,
    preload_size: u16,
    crc32: Option<u32>,
    part: Option<u16>,
    stored_size: Option<u64>,
    compression: Option<u8>,
}

enum DataSection {
    Quake {
        directory: std::ops::Range<u64>,
        size: u64,
    },
    Valve {
        data: std::ops::Range<u64>,
    },
}

impl DataSection {
    fn offset(&self, offset: u64, length: u64) -> Result<u64> {
        match self {
            Self::Quake { directory, size } => {
                let end = range_end(offset, length, *size)?;
                ensure!(
                    length == 0
                        || (offset >= 12 && (end <= directory.start || offset >= directory.end)),
                    "Mục PAK chồng lên header hoặc danh mục"
                );
                Ok(offset)
            }
            Self::Valve { data } => {
                if length == 0 {
                    return Ok(data.start);
                }
                range_end(offset, length, data.end - data.start)?;
                Ok(data.start + offset)
            }
        }
    }
}

struct Directory {
    records: Vec<Record>,
    data: DataSection,
    format: String,
    skipped: usize,
    compression_flags: BTreeMap<u8, usize>,
}

pub(super) fn part_index(name: &str) -> Option<u16> {
    let (stem, _) = name.rsplit_once('.')?;
    let (base, number) = stem.rsplit_once('_')?;
    if !base.is_empty() && number.len() >= 3 && number.bytes().all(|b| b.is_ascii_digit()) {
        number.parse().ok()
    } else {
        None
    }
}

pub(super) fn companion_index(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?;
    let (base, _) = stem.rsplit_once('_')?;
    let ext = path.extension()?.to_str()?;
    Some(path.with_file_name(format!("{base}_dir.{ext}")))
}

fn part_path(index: &Path, number: u16) -> Result<PathBuf> {
    let stem = index
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Tên tệp chỉ mục VPK không hợp lệ")?;
    let (base, kind) = stem
        .rsplit_once('_')
        .context("Gói nhiều phần cần tên *_dir.vpk")?;
    ensure!(
        kind.eq_ignore_ascii_case("dir") && !base.is_empty(),
        "Gói nhiều phần cần tên *_dir.vpk"
    );
    let extension = index.extension().and_then(|s| s.to_str()).unwrap_or("vpk");
    Ok(index.with_file_name(format!("{base}_{number:03}.{extension}")))
}

pub(super) fn scan(
    path: &Path,
    mut container: Asset,
    emit: &mut impl FnMut(ScanItem) -> Result<()>,
    check: &impl Fn() -> Result<()>,
) -> Result<()> {
    let length = container.size;
    let stamp = container.modified_ns;
    let valve = container.format == "VPK";
    let opened = (|| -> Result<_> {
        let mut file = open_stamped(path, length, stamp)?;
        let directory = if valve {
            valve_directory(&mut file, length, check)?
        } else {
            match indexed_pack_directory(&mut file, length, check) {
                Ok(directory) => directory,
                Err(_) => {
                    check()?;
                    file.seek(SeekFrom::Start(0))?;
                    quake_directory(&mut file, length, check)?
                }
            }
        };
        Ok((file, directory))
    })();
    let (mut file, directory) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            check()?;
            if !valve {
                container.group = crate::catalog::Group::Unknown;
                container.format = "PAK".to_owned();
                container.detail = Some(format!(
                    "Có chữ ký PACK nhưng chưa xác minh được định dạng Quake PAK: {error:#}. Có thể là định dạng riêng của engine hoặc tệp lỗi. Chưa thể xem nội dung."
                ));
            } else {
                container.detail = Some(format!("Không đọc được danh mục: {error:#}"));
            }
            emit(ScanItem::Asset(container))?;
            return emit(ScanItem::Warning(format!("{}: {error:#}", path.display())));
        }
    };
    if directory.format == "PACK INDEX16" {
        container.format = directory.format.clone();
    }
    container.detail = Some(format!(
        "{} · {} mục đọc trực tiếp · {} mục nén chưa hỗ trợ",
        directory.format,
        directory.records.len(),
        directory.skipped
    ));
    if !directory.compression_flags.is_empty() {
        let flags = directory
            .compression_flags
            .iter()
            .map(|(flag, count)| format!("0x{flag:02X}: {count}"))
            .collect::<Vec<_>>()
            .join(", ");
        if let Some(detail) = &mut container.detail {
            detail.push_str(&format!(" · Cờ nén chưa hỗ trợ: {flags}"));
        }
        emit(ScanItem::Warning(format!(
            "{}: Cờ nén PACK chưa hỗ trợ: {flags}",
            path.display()
        )))?;
    }
    emit(ScanItem::Asset(container))?;
    let mut names = HashSet::new();
    for record in directory.records {
        check()?;
        let location = format!("{} → {}", path.display(), record.path);
        match inspect_record(
            path,
            length,
            stamp,
            &directory.data,
            record,
            &mut file,
            &mut names,
        ) {
            Ok(mut asset) => {
                if asset.detail.as_deref() == Some("Tệp bên trong Quake PAK") {
                    asset.detail = Some(format!("Tệp bên trong {}", directory.format));
                }
                emit(ScanItem::Asset(asset))?;
            }
            Err(error) => emit(ScanItem::Warning(format!("{location}: {error:#}")))?,
        }
    }
    Ok(())
}

fn inspect_record(
    archive: &Path,
    archive_size: u64,
    stamp: Option<u64>,
    section: &DataSection,
    record: Record,
    file: &mut File,
    seen: &mut HashSet<String>,
) -> Result<Asset> {
    ensure!(
        !record.invalid_name && unity::safe_path(&record.path) && !record.path.contains('\u{fffd}'),
        "Đường dẫn mục không hợp lệ"
    );
    let size = record.size + u64::from(record.preload_size);
    ensure!(size <= MAX_ZIP_ENTRY, "Mục vượt giới hạn 4 GiB");
    let key = record.path.to_ascii_lowercase();
    ensure!(!seen.contains(&key), "Trùng đường dẫn trong gói");

    let mut head = Vec::new();
    if record.preload_size != 0 {
        file.seek(SeekFrom::Start(record.preload_offset))?;
        head = prefix(&mut file.take(u64::from(record.preload_size)))?;
    }
    let (offset, part) = if let Some(index) = record.part.filter(|_| record.size != 0) {
        let path = part_path(archive, index)?;
        let mut data = open_file(&path)
            .with_context(|| format!("Thiếu hoặc không đọc được phần {}", path.display()))?;
        let meta = data.metadata()?;
        range_end(record.offset, record.size, meta.len())?;
        extend_prefix(&mut data, record.offset, record.size, &mut head)?;
        (
            record.offset,
            Some(VpkPart {
                index,
                size: meta.len(),
                modified_ns: modified_ns(&meta),
            }),
        )
    } else if let Some(flag) = record.compression {
        let stored = record
            .stored_size
            .context("Thiếu kích thước nén của mục PACK")?;
        let offset = section.offset(record.offset, stored)?;
        if stored <= MAX_PACK_DECOMPRESSED && record.size <= MAX_PACK_DECOMPRESSED {
            file.seek(SeekFrom::Start(offset))?;
            let mut compressed = vec![0u8; stored as usize];
            file.read_exact(&mut compressed)?;
            if matches!(flag, PACK_UCL_OLD | PACK_UCL) {
                if let Ok(decompressed) = ucl_nrv2b_decompress_8(
                    &compressed,
                    record.size as usize,
                    Some(super::HEADER_SIZE),
                ) {
                    head = decompressed;
                }
            }
        }
        (offset, None)
    } else {
        let offset = section.offset(record.offset, record.size)?;
        extend_prefix(file, offset, record.size, &mut head)?;
        (offset, None)
    };
    let name = record.path.rsplit('/').next().unwrap_or("tệp").to_owned();
    seen.insert(key);
    let format = if record.crc32.is_some() {
        "Valve VPK"
    } else if record.compression.is_some() {
        "PACK INDEX16"
    } else {
        "Quake PAK"
    };
    let origin = Origin::StoredArchive(Box::new(StoredArchiveOrigin {
        archive: archive.to_owned(),
        archive_size,
        path: record.path,
        offset,
        preload_offset: record.preload_offset,
        preload_size: record.preload_size,
        crc32: record.crc32,
        part,
        stored_size: record.stored_size,
        compression: record.compression,
    }));
    let mut asset = identified(origin, &name, size, &head);
    asset.modified_ns = stamp;
    if asset.group == crate::catalog::Group::Unknown && record.compression.is_some() {
        let stem = archive
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if stem.starts_with("map_") || stem == "map" {
            asset.group = crate::catalog::Group::Map;
        } else if stem.starts_with("audio") || stem.starts_with("sound") {
            asset.group = crate::catalog::Group::Audio;
        } else if matches!(
            stem.as_str(),
            "setting" | "script" | "task_publish" | "l10n" | "misc"
        ) {
            asset.group = crate::catalog::Group::Data;
        }
    }
    if asset.detail.is_none() {
        asset.detail = Some(format!("Tệp bên trong {format}"));
    }
    Ok(asset)
}

fn extend_prefix(file: &mut File, offset: u64, length: u64, head: &mut Vec<u8>) -> Result<()> {
    let remaining = super::HEADER_SIZE.saturating_sub(head.len()) as u64;
    if remaining != 0 && length != 0 {
        file.seek(SeekFrom::Start(offset))?;
        file.take(remaining.min(length)).read_to_end(head)?;
    }
    Ok(())
}

pub(super) fn dependency(asset: &Asset, relative: &str, limit: u64) -> Result<Vec<u8>> {
    let Origin::StoredArchive(entry) = &asset.origin else {
        return Err(anyhow::anyhow!("Nguồn không phải mục PAK/VPK"));
    };
    let normalized = entry.path.replace('\\', "/");
    let prefix = normalized.rsplit_once('/').map_or("", |(parent, _)| parent);
    let target = if prefix.is_empty() {
        relative.to_owned()
    } else {
        format!("{prefix}/{relative}")
    };
    let mut file = open_stamped(&entry.archive, entry.archive_size, asset.modified_ns)?;
    let no_cancel = || Ok(());
    let directory = if entry.crc32.is_some() {
        valve_directory(&mut file, entry.archive_size, &no_cancel)?
    } else if entry.compression.is_some() {
        indexed_pack_directory(&mut file, entry.archive_size, &no_cancel)?
    } else {
        quake_directory(&mut file, entry.archive_size, &no_cancel)?
    };
    let record = directory
        .records
        .into_iter()
        .find(|record| record.path == target || record.path.eq_ignore_ascii_case(&target))
        .ok_or_else(|| anyhow::anyhow!("Thiếu tệp phụ {target} trong gói"))?;
    let size = u64::from(record.preload_size)
        .checked_add(record.size)
        .context("Kích thước mục không hợp lệ")?;
    let (offset, part) = if let Some(index) = record.part {
        let part_file = part_path(&entry.archive, index)?;
        let meta = std::fs::metadata(&part_file)
            .with_context(|| format!("Thiếu tệp dữ liệu VPK {}", part_file.display()))?;
        range_end(record.offset, record.size, meta.len())?;
        (
            record.offset,
            Some(VpkPart {
                index,
                size: meta.len(),
                modified_ns: modified_ns(&meta),
            }),
        )
    } else if record.compression.is_some() {
        let stored = record
            .stored_size
            .context("Thiếu kích thước nén của mục PACK")?;
        (directory.data.offset(record.offset, stored)?, None)
    } else {
        (directory.data.offset(record.offset, record.size)?, None)
    };
    let dep = Asset {
        name: record.path.rsplit('/').next().unwrap_or("tệp").to_owned(),
        origin: Origin::StoredArchive(Box::new(StoredArchiveOrigin {
            archive: entry.archive.clone(),
            archive_size: entry.archive_size,
            path: record.path,
            offset,
            preload_offset: record.preload_offset,
            preload_size: record.preload_size,
            crc32: record.crc32,
            part,
            stored_size: record.stored_size,
            compression: record.compression,
        })),
        size,
        ..asset.clone()
    };
    super::bytes(&dep, limit)
}

pub(super) fn read(
    entry: &StoredArchiveOrigin,
    size: u64,
    stamp: Option<u64>,
    run: impl FnOnce(&mut dyn Read) -> Result<()>,
) -> Result<()> {
    ensure!(size <= MAX_ZIP_ENTRY, "Mục vượt giới hạn 4 GiB");
    let mut index = open_stamped(&entry.archive, entry.archive_size, stamp)?;
    if let Some(flag) = entry.compression {
        ensure!(
            matches!(flag, PACK_UCL_OLD | PACK_UCL),
            "Cờ nén PACK chưa hỗ trợ: 0x{flag:02x}"
        );
        ensure!(
            size <= MAX_PACK_DECOMPRESSED,
            "Mục nén PACK vượt giới hạn 64 MiB"
        );
        let stored = entry
            .stored_size
            .context("Thiếu kích thước nén của mục PACK")?;
        ensure!(
            stored <= MAX_PACK_DECOMPRESSED,
            "Dữ liệu nén PACK vượt giới hạn 64 MiB"
        );
        range_end(entry.offset, stored, entry.archive_size)?;
        index.seek(SeekFrom::Start(entry.offset))?;
        let mut compressed = vec![0u8; stored as usize];
        index.read_exact(&mut compressed)?;
        let decompressed = ucl_nrv2b_decompress_8(&compressed, size as usize, None)?;
        let mut reader = Cursor::new(decompressed);
        return run(&mut reader);
    }
    let preload_size = u64::from(entry.preload_size);
    let data_size = size
        .checked_sub(preload_size)
        .context("Kích thước mục không hợp lệ")?;
    let mut preload = Vec::new();
    if preload_size != 0 {
        range_end(entry.preload_offset, preload_size, entry.archive_size)?;
        index.seek(SeekFrom::Start(entry.preload_offset))?;
        preload.resize(usize::from(entry.preload_size), 0);
        index.read_exact(&mut preload)?;
    }
    let (mut data, length) = if let Some(part) = &entry.part {
        (
            open_stamped(
                &part_path(&entry.archive, part.index)?,
                part.size,
                part.modified_ns,
            )?,
            part.size,
        )
    } else {
        (index, entry.archive_size)
    };
    range_end(entry.offset, data_size, length)?;
    data.seek(SeekFrom::Start(entry.offset))?;
    let mut reader = EntryReader {
        input: Cursor::new(preload).chain(data.take(data_size)),
        remaining: size,
        crc: entry.crc32.map(|_| crc32fast::Hasher::new()),
    };
    run(&mut reader)?;
    if let (0, Some(expected), Some(crc)) = (reader.remaining, entry.crc32, reader.crc) {
        ensure!(crc.finalize() == expected, "CRC-32 của mục VPK không khớp");
    }
    Ok(())
}

struct EntryReader<R> {
    input: R,
    remaining: u64,
    crc: Option<crc32fast::Hasher>,
}

impl<R: Read> Read for EntryReader<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.input.read(bytes)?;
        if count == 0 && !bytes.is_empty() && self.remaining != 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Tệp trong gói bị cắt ngắn",
            ));
        }
        self.remaining -= count as u64;
        if let Some(crc) = &mut self.crc {
            crc.update(&bytes[..count]);
        }
        Ok(count)
    }
}

fn range_end(offset: u64, length: u64, limit: u64) -> Result<u64> {
    offset
        .checked_add(length)
        .filter(|end| *end <= limit)
        .context("Mục nằm ngoài vùng dữ liệu của gói")
}

fn quake_directory(
    file: &mut File,
    size: u64,
    check: &impl Fn() -> Result<()>,
) -> Result<Directory> {
    ensure!(&take::<4>(file)? == b"PACK", "Sai chữ ký Quake PAK");
    let offset = u64::from(word(file)?);
    let length = u64::from(word(file)?);
    let count = length / 64;
    ensure!(
        offset >= 12 && length % 64 == 0 && count <= MAX_RECORDS as u64,
        "Danh mục Quake PAK không hợp lệ"
    );
    let end = range_end(offset, length, size)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut input = io::BufReader::new(file);
    let mut records = Vec::with_capacity(count as usize);
    for _ in 0..count {
        check()?;
        let name = take::<56>(&mut input)?;
        let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
        let path = String::from_utf8_lossy(name).into_owned();
        let offset = u64::from(word(&mut input)?);
        let size = u64::from(word(&mut input)?);
        records.push(Record {
            path,
            invalid_name: false,
            offset,
            size,
            preload_offset: 0,
            preload_size: 0,
            crc32: None,
            part: None,
            stored_size: None,
            compression: None,
        });
    }
    Ok(Directory {
        records,
        data: DataSection::Quake {
            directory: offset..end,
            size,
        },
        format: "Quake PAK".into(),
        skipped: 0,
        compression_flags: BTreeMap::new(),
    })
}

// Recognize the bounded 32-byte header / 16-byte index variant.
// Unknown compression modes are never treated as raw payloads.
fn indexed_pack_directory(
    file: &mut File,
    size: u64,
    check: &impl Fn() -> Result<()>,
) -> Result<Directory> {
    ensure!(&take::<4>(file)? == b"PACK", "Sai chữ ký PACK");
    let count = u64::from(word(file)?);
    let index = u64::from(word(file)?);
    let start = u64::from(word(file)?);
    ensure!(
        count > 0
            && count <= MAX_RECORDS as u64
            && start == 32
            && index >= start
            && index.checked_add(count * 16) == Some(size),
        "Danh mục PACK chưa được hỗ trợ"
    );
    file.seek(SeekFrom::Start(index))?;
    let mut input = io::BufReader::new(file);
    let mut records = Vec::new();
    let mut ids = HashSet::new();
    let mut skipped = 0;
    let mut compression_flags = BTreeMap::new();
    for _ in 0..count {
        check()?;
        let id = word(&mut input)?;
        let offset = u64::from(word(&mut input)?);
        let length = u64::from(word(&mut input)?);
        let flags = word(&mut input)?;
        let stored = u64::from(flags & 0x00ff_ffff);
        ensure!(ids.insert(id), "Mã mục PACK trùng");
        ensure!(offset >= start, "Mục PACK chồng lên header");
        range_end(offset, stored, index)?;
        let flag = (flags >> 24) as u8;
        if flag == 0 && stored == length {
            records.push(Record {
                path: format!("{id:08x}.bin"),
                invalid_name: false,
                offset,
                size: stored,
                preload_offset: 0,
                preload_size: 0,
                crc32: None,
                part: None,
                stored_size: None,
                compression: None,
            });
        } else if matches!(flag, PACK_UCL_OLD | PACK_UCL) && length <= MAX_PACK_DECOMPRESSED {
            records.push(Record {
                path: format!("{id:08x}.bin"),
                invalid_name: false,
                offset,
                size: length,
                preload_offset: 0,
                preload_size: 0,
                crc32: None,
                part: None,
                stored_size: Some(stored),
                compression: Some(flag),
            });
        } else {
            skipped += 1;
            *compression_flags.entry(flag).or_insert(0) += 1;
        }
    }
    Ok(Directory {
        records,
        data: DataSection::Quake {
            directory: index..size,
            size,
        },
        format: "PACK INDEX16".into(),
        skipped,
        compression_flags,
    })
}

fn valve_directory(
    file: &mut File,
    size: u64,
    check: &impl Fn() -> Result<()>,
) -> Result<Directory> {
    ensure!(
        take::<4>(file)? == [0x34, 0x12, 0xaa, 0x55],
        "Sai chữ ký Valve VPK"
    );
    let version = word(file)?;
    let length = u64::from(word(file)?);
    ensure!(
        (1..=MAX_DIRECTORY).contains(&length),
        "Kích thước danh mục VPK không hợp lệ"
    );
    let (header, data_end) = match version {
        1 => (12, size),
        2 => {
            let data = u64::from(word(file)?);
            let tail: u64 = (0..3)
                .map(|_| word(file).map(u64::from))
                .sum::<Result<_>>()?;
            let end = range_end(28 + length, data, size)?;
            range_end(end, tail, size)?;
            (28, end)
        }
        _ => bail!("VPK phiên bản {version} chưa được hỗ trợ"),
    };
    let start = range_end(header, length, size)?;
    let mut bytes = vec![0; length as usize];
    file.read_exact(&mut bytes)?;
    let mut tree = Cursor::new(bytes.as_slice());
    let mut records = Vec::new();
    let mut path_bytes = 0_u64;
    while let Some(extension) = tree_name(&mut tree)? {
        check()?;
        while let Some(folder) = tree_name(&mut tree)? {
            check()?;
            while let Some(name) = tree_name(&mut tree)? {
                check()?;
                ensure!(records.len() < MAX_RECORDS, "Số mục VPK vượt giới hạn");
                let crc32 = word(&mut tree)?;
                let preload_size = u16::from_le_bytes(take(&mut tree)?);
                let index = u16::from_le_bytes(take(&mut tree)?);
                let offset = u64::from(word(&mut tree)?);
                let size = u64::from(word(&mut tree)?);
                ensure!(
                    take::<2>(&mut tree)? == [0xff, 0xff],
                    "Mục VPK thiếu dấu kết thúc"
                );
                let preload = tree.position();
                tree.set_position(range_end(preload, u64::from(preload_size), length)?);
                let invalid_name = name.contains('/') || extension.contains('/');
                let name = if extension == " " {
                    name.into_owned()
                } else {
                    format!("{name}.{extension}")
                };
                let path = if folder == " " {
                    name
                } else {
                    format!("{folder}/{name}")
                };
                path_bytes += path.len() as u64;
                ensure!(
                    path_bytes <= MAX_DIRECTORY,
                    "Dung lượng đường dẫn VPK vượt giới hạn"
                );
                records.push(Record {
                    path,
                    invalid_name,
                    offset,
                    size,
                    preload_offset: header + preload,
                    preload_size,
                    crc32: Some(crc32),
                    part: (index != INLINE).then_some(index),
                    stored_size: None,
                    compression: None,
                });
            }
        }
    }
    ensure!(tree.position() == length, "Danh mục VPK có dữ liệu thừa");
    Ok(Directory {
        records,
        data: DataSection::Valve {
            data: start..data_end,
        },
        format: format!("Valve VPK v{version}"),
        skipped: 0,
        compression_flags: BTreeMap::new(),
    })
}

fn tree_name<'a>(tree: &mut Cursor<&'a [u8]>) -> Result<Option<std::borrow::Cow<'a, str>>> {
    let start = tree.position() as usize;
    let rest = &tree.get_ref()[start..];
    let length = rest
        .iter()
        .take(4097)
        .position(|byte| *byte == 0)
        .context("Tên mục VPK thiếu byte kết thúc hoặc quá dài")?;
    tree.set_position((start + length + 1) as u64);
    Ok((length != 0).then(|| String::from_utf8_lossy(&rest[..length])))
}

fn word(input: &mut impl Read) -> Result<u32> {
    Ok(u32::from_le_bytes(take(input)?))
}

fn take<const N: usize>(input: &mut impl Read) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    input
        .read_exact(&mut bytes)
        .context("Danh mục gói kết thúc sớm")?;
    Ok(bytes)
}

fn getbit_8(src: &[u8], ilen: &mut usize, bb: &mut u32) -> Result<u32> {
    if (*bb & 0x7f) == 0 {
        let byte = *src
            .get(*ilen)
            .context("Dữ liệu nén UCL NRV2B bị cắt ngắn")?;
        *ilen += 1;
        *bb = (u32::from(byte) << 1) | 1;
    } else {
        *bb <<= 1;
    }
    Ok((*bb >> 8) & 1)
}

fn ucl_nrv2b_decompress_8(
    src: &[u8],
    expected_len: usize,
    limit: Option<usize>,
) -> Result<Vec<u8>> {
    let mut bb: u32 = 0;
    let mut ilen: usize = 0;
    let mut last_m_off: usize = 1;
    let capacity = limit.map_or(expected_len, |l| l.min(expected_len));
    let mut out = Vec::with_capacity(capacity);

    loop {
        while getbit_8(src, &mut ilen, &mut bb)? != 0 {
            let byte = *src.get(ilen).context("Dữ liệu nén UCL NRV2B bị cắt ngắn")?;
            ilen += 1;
            ensure!(
                out.len() < expected_len,
                "Dữ liệu giải nén UCL NRV2B vượt kích thước khai báo"
            );
            out.push(byte);
            if limit.is_some_and(|l| out.len() >= l) {
                return Ok(out);
            }
        }

        let mut m_off: usize = 1;
        loop {
            let bit = getbit_8(src, &mut ilen, &mut bb)? as usize;
            m_off = m_off
                .checked_mul(2)
                .and_then(|v| v.checked_add(bit))
                .context("Độ lệch UCL NRV2B tràn số")?;
            if getbit_8(src, &mut ilen, &mut bb)? != 0 {
                break;
            }
        }
        if m_off == 2 {
            m_off = last_m_off;
        } else {
            let byte = *src.get(ilen).context("Dữ liệu nén UCL NRV2B bị cắt ngắn")?;
            ilen += 1;
            let raw = (m_off - 3)
                .checked_mul(256)
                .and_then(|v| v.checked_add(usize::from(byte)))
                .context("Độ lệch UCL NRV2B không hợp lệ")?;
            if raw == u32::MAX as usize {
                break;
            }
            m_off = raw + 1;
            last_m_off = m_off;
        }

        let mut m_len = getbit_8(src, &mut ilen, &mut bb)? as usize;
        m_len = m_len * 2 + getbit_8(src, &mut ilen, &mut bb)? as usize;
        if m_len == 0 {
            m_len += 1;
            loop {
                let bit = getbit_8(src, &mut ilen, &mut bb)? as usize;
                m_len = m_len
                    .checked_mul(2)
                    .and_then(|v| v.checked_add(bit))
                    .context("Độ dài khớp UCL NRV2B tràn số")?;
                if getbit_8(src, &mut ilen, &mut bb)? != 0 {
                    break;
                }
            }
            m_len += 2;
        }
        m_len += usize::from(m_off > 0xd00);
        let copy_len = m_len + 1;
        ensure!(
            m_off > 0 && m_off <= out.len(),
            "Độ lệch tham chiếu UCL NRV2B vượt vùng đệm"
        );
        ensure!(
            out.len()
                .checked_add(copy_len)
                .is_some_and(|end| end <= expected_len),
            "Dữ liệu giải nén UCL NRV2B vượt kích thước khai báo"
        );
        for _ in 0..copy_len {
            let byte = out[out.len() - m_off];
            out.push(byte);
            if limit.is_some_and(|l| out.len() >= l) {
                return Ok(out);
            }
        }
    }

    if limit.is_none() {
        ensure!(
            out.len() == expected_len,
            "Kích thước giải nén UCL NRV2B không khớp ({} != {})",
            out.len(),
            expected_len
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal NRV2B literal+EOF encoder for synthetic unit tests.
    fn encode_nrv2b_literals(data: &[u8]) -> Vec<u8> {
        struct BitWriter {
            out: Vec<u8>,
            bb_pos: Option<usize>,
            bb: u8,
            bits: u8,
        }
        impl BitWriter {
            fn new() -> Self {
                Self {
                    out: Vec::new(),
                    bb_pos: None,
                    bb: 0,
                    bits: 0,
                }
            }
            fn put_bit(&mut self, bit: u8) {
                if self.bb_pos.is_none() {
                    self.bb_pos = Some(self.out.len());
                    self.out.push(0);
                    self.bb = 0;
                    self.bits = 0;
                }
                self.bb = (self.bb << 1) | (bit & 1);
                self.bits += 1;
                if self.bits == 8 {
                    let pos = self.bb_pos.take().unwrap();
                    self.out[pos] = self.bb;
                }
            }
            fn put_byte(&mut self, byte: u8) {
                self.out.push(byte);
            }
            fn finish(mut self) -> Vec<u8> {
                if let Some(pos) = self.bb_pos.take() {
                    self.out[pos] = self.bb << (8 - self.bits);
                }
                self.out
            }
        }

        let mut w = BitWriter::new();
        for &b in data {
            w.put_bit(1);
            w.put_byte(b);
        }
        // EOF marker: 0 bit, then m_off = 0x100_0002 -> (m_off - 3)*256 + 0xff == 0xffff_ffff
        // In NRV2B, m_off = 0x0100_0002 = (1 << 24) + 2; raw = ((1<<24) - 1) * 256 + 255 = 0xffff_ffff.
        w.put_bit(0);
        // Emit 24 bits of m_off = 0x0100_0002 (MSB 1 is implicit, remaining 24 bits: 0..0, 1, 0)
        for i in (0..24).rev() {
            let bit = ((0x0100_0002u32 >> i) & 1) as u8;
            w.put_bit(bit);
            w.put_bit(u8::from(i == 0));
        }
        w.put_byte(0xff);
        w.finish()
    }

    #[test]
    fn ucl_nrv2b_roundtrip_and_errors() {
        let payload = b"Hello PACK INDEX16 UCL NRV2B!";
        let compressed = encode_nrv2b_literals(payload);
        let decoded = ucl_nrv2b_decompress_8(&compressed, payload.len(), None).unwrap();
        assert_eq!(decoded, payload);

        let prefix = ucl_nrv2b_decompress_8(&compressed, payload.len(), Some(5)).unwrap();
        assert_eq!(prefix, b"Hello");

        // Wrong expected length fails
        assert!(ucl_nrv2b_decompress_8(&compressed, payload.len() + 1, None).is_err());
        assert!(ucl_nrv2b_decompress_8(&compressed, payload.len() - 1, None).is_err());

        // Truncated stream fails
        assert!(
            ucl_nrv2b_decompress_8(&compressed[..compressed.len() - 2], payload.len(), None)
                .is_err()
        );
    }

    #[test]
    fn stored_archive_origin_deserializes_legacy_json_without_compression_fields() {
        let legacy = r#"{
            "archive": "test.pak",
            "archive_size": 128,
            "path": "a.bin",
            "offset": 32,
            "preload_offset": 0,
            "preload_size": 0,
            "crc32": null,
            "part": null
        }"#;
        let origin: StoredArchiveOrigin = serde_json::from_str(legacy).unwrap();
        assert_eq!(origin.stored_size, None);
        assert_eq!(origin.compression, None);
    }

    #[test]
    fn pack_index16_reads_raw_and_ucl_0x20_and_skips_unknown_0x10() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let pak_path = temp.path().join("synthetic.pak");

        let raw_payload = b"RAW_ENTRY_BYTES";
        let ucl_payload = b"UCL_0x20_COMPRESSED_ENTRY_PAYLOAD";
        let ucl_compressed = encode_nrv2b_literals(ucl_payload);
        let unknown_payload = b"UNKNOWN_0x10_BYTES";

        let mut buf = Vec::new();
        // 32-byte header: PACK, count=3, index_offset (patched later), data_start=32, 16 zero bytes
        buf.extend_from_slice(b"PACK");
        buf.extend_from_slice(&3u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&32u32.to_le_bytes());
        buf.extend_from_slice(&[0u8; 16]);

        let off1 = buf.len() as u32;
        buf.extend_from_slice(raw_payload);
        let off2 = buf.len() as u32;
        buf.extend_from_slice(&ucl_compressed);
        let off3 = buf.len() as u32;
        buf.extend_from_slice(unknown_payload);

        let index_offset = buf.len() as u32;
        buf[8..12].copy_from_slice(&index_offset.to_le_bytes());

        // Record 1: raw (flag 0x00)
        buf.extend_from_slice(&0x0000_0001u32.to_le_bytes());
        buf.extend_from_slice(&off1.to_le_bytes());
        buf.extend_from_slice(&(raw_payload.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(raw_payload.len() as u32).to_le_bytes());

        // Record 2: UCL NRV2B (flag 0x20)
        buf.extend_from_slice(&0x0000_0002u32.to_le_bytes());
        buf.extend_from_slice(&off2.to_le_bytes());
        buf.extend_from_slice(&(ucl_payload.len() as u32).to_le_bytes());
        buf.extend_from_slice(&((0x20u32 << 24) | (ucl_compressed.len() as u32)).to_le_bytes());

        // Record 3: unknown flag 0x10
        buf.extend_from_slice(&0x0000_0003u32.to_le_bytes());
        buf.extend_from_slice(&off3.to_le_bytes());
        buf.extend_from_slice(&100u32.to_le_bytes());
        buf.extend_from_slice(&((0x10u32 << 24) | (unknown_payload.len() as u32)).to_le_bytes());

        std::fs::write(&pak_path, &buf)?;

        let mut file = File::open(&pak_path)?;
        let dir = indexed_pack_directory(&mut file, buf.len() as u64, &|| Ok(()))?;
        assert_eq!(dir.records.len(), 2);
        assert_eq!(dir.skipped, 1);
        assert_eq!(dir.compression_flags.get(&0x10), Some(&1));

        let mut seen = HashSet::new();
        let mut assets = Vec::new();
        for record in dir.records {
            assets.push(inspect_record(
                &pak_path,
                buf.len() as u64,
                None,
                &dir.data,
                record,
                &mut file,
                &mut seen,
            )?);
        }

        let ucl_asset = assets.iter().find(|a| a.name == "00000002.bin").unwrap();
        let Origin::StoredArchive(origin) = &ucl_asset.origin else {
            panic!("expected StoredArchive origin");
        };
        assert_eq!(origin.compression, Some(0x20));
        assert_eq!(origin.stored_size, Some(ucl_compressed.len() as u64));

        let mut out = Vec::new();
        read(origin, ucl_asset.size, None, |r| {
            r.read_to_end(&mut out)?;
            Ok(())
        })?;
        assert_eq!(out, ucl_payload);

        Ok(())
    }
}
