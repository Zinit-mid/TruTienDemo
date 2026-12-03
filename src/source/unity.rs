use anyhow::{anyhow, bail, ensure, Context, Result};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom};

const COMPRESSION_MASK: u32 = 0x3f;
const COMBINED_DIRECTORY: u32 = 0x40;
const DIRECTORY_AT_END: u32 = 0x80;
const ALIGN_DATA: u32 = 0x200;
const MAX_DIRECTORY: u32 = 16 * 1024 * 1024;
const MAX_BLOCK: u32 = 64 * 1024 * 1024;
const MAX_RECORDS: u32 = 200_000;

pub(super) struct Entry {
    pub path: String,
    pub offset: u64,
    pub size: u64,
    pub flags: u32,
}

struct Block {
    file_offset: u64,
    end: u64,
    stored: u32,
    size: u32,
    compression: Compression,
}

#[derive(Clone, Copy)]
enum Compression {
    None,
    Lz4,
}

impl Compression {
    fn parse(flags: u32) -> Result<Self> {
        match flags & COMPRESSION_MASK {
            0 => Ok(Self::None),
            2 | 3 => Ok(Self::Lz4),
            1 => bail!("Nén LZMA chưa được hỗ trợ"),
            code => bail!("Kiểu nén UnityFS {code} chưa được hỗ trợ"),
        }
    }

    fn decode(self, reader: &mut impl Read, stored: u32, size: u32) -> Result<Vec<u8>> {
        let mut bytes = vec![0; stored as usize];
        reader.read_exact(&mut bytes)?;
        match self {
            Self::None => {
                ensure!(stored == size, "Kích thước UnityFS không khớp");
                Ok(bytes)
            }
            Self::Lz4 => {
                let mut decoded = vec![0; size as usize];
                let written = lz4_flex::block::decompress_into(&bytes, &mut decoded)
                    .context("Khối LZ4 UnityFS không hợp lệ")?;
                ensure!(
                    written == decoded.len(),
                    "Kích thước LZ4 UnityFS không khớp"
                );
                Ok(decoded)
            }
        }
    }
}

pub(super) struct Bundle {
    file: BufReader<File>,
    pub version: u32,
    pub revision: String,
    pub entries: Vec<Entry>,
    blocks: Vec<Block>,
    cached: Option<(usize, Vec<u8>)>,
}

impl Bundle {
    pub fn open(file: File, length: u64) -> Result<Self> {
        let mut file = BufReader::new(file);
        ensure!(cstring(&mut file, 16)? == "UnityFS", "Thiếu chữ ký UnityFS");
        let version = u32::from_be_bytes(read_array(&mut file)?);
        ensure!(
            (6..=8).contains(&version),
            "Chưa hỗ trợ UnityFS format {version}"
        );
        let _player = cstring(&mut file, 128)?;
        let revision = cstring(&mut file, 128)?;
        let declared_size = u64::from_be_bytes(read_array(&mut file)?);
        ensure!(declared_size == length, "Kích thước gói UnityFS không khớp");
        let stored = u32::from_be_bytes(read_array(&mut file)?);
        let size = u32::from_be_bytes(read_array(&mut file)?);
        let flags = u32::from_be_bytes(read_array(&mut file)?);
        ensure!(
            flags & !(COMPRESSION_MASK | COMBINED_DIRECTORY | DIRECTORY_AT_END | ALIGN_DATA) == 0,
            "Cờ UnityFS chưa hỗ trợ hoặc gói được mã hóa ({flags:#x})"
        );
        ensure!(
            flags & COMBINED_DIRECTORY != 0,
            "Thiếu danh mục kết hợp UnityFS"
        );
        ensure!(
            stored <= MAX_DIRECTORY && size <= MAX_DIRECTORY,
            "Danh mục UnityFS quá lớn"
        );

        let engine = engine_version(&revision);
        let aligned_data = flags & ALIGN_DATA != 0;
        if aligned_data {
            ensure!(
                engine.is_some_and(|[major, minor, patch]| match major {
                    2020 => (minor, patch) >= (3, 34),
                    2021 => (minor, patch) >= (3, 2),
                    2022 => (minor, patch) >= (1, 1),
                    2023.. => true,
                    _ => false,
                }),
                "Cờ UnityFS có thể chỉ gói mã hóa trên phiên bản Unity này"
            );
        }
        let mut data_start = file.stream_position()?;
        if version >= 7 || engine.is_some_and(|v| v[0] == 2019 && v >= [2019, 4, 15]) {
            data_start = align(data_start)?;
        }
        let at_end = flags & DIRECTORY_AT_END != 0;
        let directory_at = if at_end {
            length
                .checked_sub(u64::from(stored))
                .ok_or_else(|| anyhow!("Danh mục UnityFS vượt phạm vi gói"))?
        } else {
            data_start
        };
        let directory_end = directory_at
            .checked_add(u64::from(stored))
            .filter(|&end| end <= length && directory_at >= data_start)
            .ok_or_else(|| anyhow!("Danh mục UnityFS vượt phạm vi gói"))?;
        let data_end = if at_end { directory_at } else { length };
        if !at_end {
            data_start = directory_end;
        }
        if aligned_data {
            data_start = align(data_start)?;
        }
        ensure!(data_start <= data_end, "Vùng dữ liệu UnityFS không hợp lệ");

        file.seek(SeekFrom::Start(directory_at))?;
        let bytes = Compression::parse(flags)?.decode(&mut file, stored, size)?;
        let mut table = Cursor::new(bytes.as_slice());
        let _hash: [u8; 16] = read_array(&mut table)?;
        let count = u32::from_be_bytes(read_array(&mut table)?);
        ensure!(
            count <= MAX_RECORDS && count <= size.saturating_sub(24) / 10,
            "Số khối UnityFS không hợp lệ"
        );
        let mut blocks = Vec::with_capacity(count as usize);
        let mut logical = 0u64;
        let mut physical = data_start;
        for _ in 0..count {
            let size = u32::from_be_bytes(read_array(&mut table)?);
            let stored = u32::from_be_bytes(read_array(&mut table)?);
            let flags = u16::from_be_bytes(read_array(&mut table)?);
            ensure!(
                flags & !0x7f == 0,
                "Cờ khối UnityFS chưa hỗ trợ ({flags:#x})"
            );
            let compression = Compression::parse(u32::from(flags))?;
            ensure!(
                size <= MAX_BLOCK && stored <= MAX_BLOCK,
                "Khối UnityFS quá lớn"
            );
            ensure!(
                !matches!(compression, Compression::None) || stored == size,
                "Kích thước khối UnityFS không khớp"
            );
            let end = logical + u64::from(size);
            let file_end = physical
                .checked_add(u64::from(stored))
                .filter(|&end| end <= data_end)
                .ok_or_else(|| anyhow!("Khối UnityFS vượt phạm vi gói"))?;
            if size != 0 {
                blocks.push(Block {
                    file_offset: physical,
                    end,
                    stored,
                    size,
                    compression,
                });
            } else {
                ensure!(stored == 0, "Khối rỗng UnityFS có dữ liệu");
            }
            logical = end;
            physical = file_end;
        }
        let count = u32::from_be_bytes(read_array(&mut table)?);
        let remaining = u64::from(size).saturating_sub(table.position());
        ensure!(
            count <= MAX_RECORDS && u64::from(count) <= remaining / 21,
            "Số mục UnityFS không hợp lệ"
        );
        let mut entries = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let offset = u64::from_be_bytes(read_array(&mut table)?);
            let size = u64::from_be_bytes(read_array(&mut table)?);
            let flags = u32::from_be_bytes(read_array(&mut table)?);
            let path = cstring(&mut table, 4096)?;
            ensure!(
                offset <= logical && size <= logical - offset,
                "Mục UnityFS vượt phạm vi dữ liệu"
            );
            entries.push(Entry {
                path,
                offset,
                size,
                flags,
            });
        }
        Ok(Self {
            file,
            version,
            revision,
            entries,
            blocks,
            cached: None,
        })
    }

    pub fn reader(&mut self, index: usize) -> Result<EntryReader<'_>> {
        let size = self
            .entries
            .get(index)
            .context("Mục UnityFS không tồn tại")?
            .size;
        self.reader_range(index, 0, size)
    }

    pub fn reader_range(
        &mut self,
        index: usize,
        offset: u64,
        size: u64,
    ) -> Result<EntryReader<'_>> {
        let entry = self
            .entries
            .get(index)
            .context("Mục UnityFS không tồn tại")?;
        ensure!(
            offset <= entry.size && size <= entry.size - offset,
            "Vùng đọc vượt mục UnityFS"
        );
        let position = entry.offset + offset;
        let remaining = size;
        let block = self.blocks.partition_point(|b| b.end <= position);
        Ok(EntryReader {
            bundle: self,
            position,
            remaining,
            block,
        })
    }
}

pub(super) struct EntryReader<'a> {
    bundle: &'a mut Bundle,
    position: u64,
    remaining: u64,
    block: usize,
}

impl Read for EntryReader<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() || self.remaining == 0 {
            return Ok(0);
        }
        let block = &self.bundle.blocks[self.block];
        let offset = self.position - (block.end - u64::from(block.size));
        let count = (output.len() as u64)
            .min(self.remaining)
            .min(block.end - self.position) as usize;
        match block.compression {
            Compression::None => {
                self.bundle
                    .file
                    .seek(SeekFrom::Start(block.file_offset + offset))?;
                self.bundle.file.read_exact(&mut output[..count])?;
            }
            Compression::Lz4 => {
                if self
                    .bundle
                    .cached
                    .as_ref()
                    .is_none_or(|(index, _)| *index != self.block)
                {
                    self.bundle.cached = None;
                    self.bundle.file.seek(SeekFrom::Start(block.file_offset))?;
                    let decoded = block
                        .compression
                        .decode(&mut self.bundle.file, block.stored, block.size)
                        .map_err(io::Error::other)?;
                    self.bundle.cached = Some((self.block, decoded));
                }
                let (_, bytes) = self
                    .bundle
                    .cached
                    .as_ref()
                    .expect("current block is cached");
                let offset = offset as usize;
                output[..count].copy_from_slice(&bytes[offset..offset + count]);
            }
        }
        self.position += count as u64;
        self.remaining -= count as u64;
        if self.position == block.end {
            self.block += 1;
        }
        Ok(count)
    }
}

pub(super) fn safe_path(path: &str) -> bool {
    !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn engine_version(revision: &str) -> Option<[u32; 3]> {
    let mut parts = revision.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts
        .next()?
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    Some([major, minor, patch])
}

fn align(offset: u64) -> Result<u64> {
    Ok(offset
        .checked_add(15)
        .context("Vị trí UnityFS vượt giới hạn")?
        & !15)
}

fn cstring(reader: &mut impl BufRead, limit: u64) -> Result<String> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_until(0, &mut bytes)?;
    ensure!(bytes.pop() == Some(0), "Chuỗi UnityFS hỏng hoặc quá dài");
    Ok(String::from_utf8(bytes)?)
}

fn read_array<const N: usize>(reader: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}
