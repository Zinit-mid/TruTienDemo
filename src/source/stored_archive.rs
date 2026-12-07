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
const MAX_RECORDS: usize = 200_000;
const INLINE: u16 = 0x7fff;

struct Record {
    path: String,
    invalid_name: bool,
    offset: u64,
    size: u64,
    preload_offset: u64,
    preload_size: u16,
    crc32: Option<u32>,
    part: Option<u16>,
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
    } else {
        let offset = section.offset(record.offset, record.size)?;
        extend_prefix(file, offset, record.size, &mut head)?;
        (offset, None)
    };
    let name = record.path.rsplit('/').next().unwrap_or("tệp").to_owned();
    seen.insert(key);
    let format = if record.crc32.is_some() {
        "Valve VPK"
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
    }));
    let mut asset = identified(origin, &name, size, &head);
    asset.modified_ns = stamp;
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

pub(super) fn read(
    entry: &StoredArchiveOrigin,
    size: u64,
    stamp: Option<u64>,
    run: impl FnOnce(&mut dyn Read) -> Result<()>,
) -> Result<()> {
    ensure!(size <= MAX_ZIP_ENTRY, "Mục vượt giới hạn 4 GiB");
    let mut index = open_stamped(&entry.archive, entry.archive_size, stamp)?;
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
        if flags >> 24 != 0 || stored != length {
            skipped += 1;
            *compression_flags.entry((flags >> 24) as u8).or_insert(0) += 1;
            continue;
        }
        records.push(Record {
            path: format!("{id:08x}.bin"),
            invalid_name: false,
            offset,
            size: stored,
            preload_offset: 0,
            preload_size: 0,
            crc32: None,
            part: None,
        });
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
