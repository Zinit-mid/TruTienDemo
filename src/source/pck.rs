use super::MAX_ZIP_ENTRY;
use anyhow::{anyhow, bail, ensure, Context, Result};
use md5::{Digest, Md5};
use std::io::{BufReader, Read, Seek, SeekFrom, Take};

const DIRECTORY_ENCRYPTED: u32 = 1;
const RELATIVE_BASE: u32 = 2;
const SPARSE: u32 = 4;
const ENTRY_ENCRYPTED: u32 = 1;
const ENTRY_REMOVAL: u32 = 2;
const ENTRY_DELTA: u32 = 4;
const MAX_ENTRIES: u32 = 200_000;
const MAX_PATH: usize = 4096;
const MAX_DIRECTORY: u64 = 64 * 1024 * 1024;
const ENTRY_FIXED: u64 = 40;

pub(super) struct Directory<R: Read> {
    reader: Take<BufReader<R>>,
    remaining: u32,
    next_index: u32,
    file_base: u64,
    file_end: u64,
    pub version: u32,
    pub engine: [u32; 3],
}

pub(super) struct Record {
    pub index: u32,
    path: Vec<u8>,
    relative_offset: u64,
    length: u64,
    checksum: [u8; 16],
    flags: u32,
}

pub(super) struct Entry {
    pub path: String,
    pub offset: u64,
    pub length: u64,
    pub checksum: [u8; 16],
}

pub(super) fn embedded_range<R: Read + Seek>(
    input: &mut R,
    length: u64,
) -> Result<Option<(u64, u64)>> {
    if length < 12 {
        return Ok(None);
    }
    input.seek(SeekFrom::Start(length - 12))?;
    let pck_size = read_u64(input)?;
    let trailer = take_bytes::<4>(input)?;
    if &trailer != b"GDPC" {
        return Ok(None);
    }
    let Some(pck_start) = (length - 12).checked_sub(pck_size) else {
        return Ok(None);
    };
    if pck_size < 40 {
        return Ok(None);
    }
    input.seek(SeekFrom::Start(pck_start))?;
    if &take_bytes::<4>(input)? != b"GDPC" {
        return Ok(None);
    }
    Ok(Some((pck_start, length - 12)))
}

impl<R: Read + Seek> Directory<R> {
    pub fn open(input: R, length: u64) -> Result<Self> {
        let mut file = BufReader::new(input);
        let magic = take_bytes::<4>(&mut file)?;
        let (pck_start, pck_end) = if &magic == b"GDPC" {
            (0, length)
        } else if let Some((start, end)) = embedded_range(&mut file, length)? {
            file.seek(SeekFrom::Start(start + 4))?;
            (start, end)
        } else {
            bail!("Thiếu chữ ký Godot PCK");
        };
        let version = read_u32(&mut file)?;
        ensure!(
            (2..=4).contains(&version),
            "PCK format {version} chưa hỗ trợ"
        );
        let engine = [
            read_u32(&mut file)?,
            read_u32(&mut file)?,
            read_u32(&mut file)?,
        ];
        let flags = read_u32(&mut file)?;
        ensure!(flags & DIRECTORY_ENCRYPTED == 0, "Danh mục PCK đã mã hóa");
        ensure!(flags & SPARSE == 0, "PCK dạng sparse chưa hỗ trợ");
        ensure!(
            flags & !RELATIVE_BASE == 0,
            "Cờ PCK chưa hỗ trợ: {flags:#x}"
        );
        let raw_file_base = read_u64(&mut file)?;
        let relative = flags & RELATIVE_BASE != 0;
        let file_base = if relative {
            pck_start
                .checked_add(raw_file_base)
                .context("Vị trí dữ liệu PCK tràn số")?
        } else {
            raw_file_base
        };
        let (directory, directory_end, file_end) = if version == 2 {
            (pck_start + 96, file_base, pck_end)
        } else {
            let raw_dir = read_u64(&mut file)?;
            let directory = if relative {
                pck_start
                    .checked_add(raw_dir)
                    .context("Vị trí danh mục PCK tràn số")?
            } else {
                raw_dir
            };
            (directory, pck_end, directory)
        };
        ensure!(
            directory
                .checked_add(4)
                .is_some_and(|end| end <= directory_end)
                && directory_end <= pck_end
                && file_base <= file_end
                && file_base >= pck_start + 40,
            "Vị trí danh mục hoặc dữ liệu PCK không hợp lệ"
        );
        file.seek(SeekFrom::Start(directory))?;
        let mut reader = file.take((directory_end - directory).min(MAX_DIRECTORY));
        let remaining = read_u32(&mut reader)?;
        ensure!(remaining <= MAX_ENTRIES, "Quá {MAX_ENTRIES} mục PCK");
        ensure!(
            u64::from(remaining) * ENTRY_FIXED <= reader.limit(),
            "Danh mục PCK bị cắt ngắn hoặc vượt 64 MiB"
        );
        Ok(Self {
            reader,
            remaining,
            next_index: 0,
            file_base,
            file_end,
            version,
            engine,
        })
    }

    pub fn count(&self) -> u32 {
        self.remaining
    }

    pub fn next_record(&mut self) -> Result<Option<Record>> {
        if self.remaining == 0 {
            return Ok(None);
        }
        let path_length = read_u32(&mut self.reader)? as usize;
        ensure!(
            path_length <= MAX_PATH,
            "Đường dẫn PCK vượt {MAX_PATH} byte"
        );
        let mut path = vec![0; path_length];
        self.reader.read_exact(&mut path)?;
        let record = Record {
            index: self.next_index,
            path,
            relative_offset: read_u64(&mut self.reader)?,
            length: read_u64(&mut self.reader)?,
            checksum: take_bytes(&mut self.reader)?,
            flags: read_u32(&mut self.reader)?,
        };
        self.remaining -= 1;
        self.next_index += 1;
        Ok(Some(record))
    }

    pub fn entry(&self, record: Record) -> Result<Option<Entry>> {
        if record.flags & ENTRY_REMOVAL != 0 {
            return Ok(None);
        }
        let path = std::str::from_utf8(&record.path)
            .context("Đường dẫn PCK không phải UTF-8")?
            .trim_end_matches('\0');
        let path = path.strip_prefix("res://").unwrap_or(path);
        ensure!(
            !path.is_empty()
                && !path.contains(['\\', ':'])
                && !path.chars().any(char::is_control)
                && path.split('/').all(|part| !matches!(part, "" | "." | "..")),
            "Đường dẫn trong PCK không an toàn"
        );
        if record.flags & ENTRY_ENCRYPTED != 0 {
            bail!("Mục PCK đã mã hóa: {path}");
        }
        if record.flags & ENTRY_DELTA != 0 {
            bail!("Mục PCK là bản vá delta: {path}");
        }
        ensure!(record.flags == 0, "Cờ mục PCK chưa hỗ trợ: {path}");
        let offset = self
            .file_base
            .checked_add(record.relative_offset)
            .ok_or_else(|| anyhow!("Offset PCK tràn số: {path}"))?;
        ensure!(
            record.length <= MAX_ZIP_ENTRY
                && offset
                    .checked_add(record.length)
                    .is_some_and(|end| end <= self.file_end),
            "Mục PCK nằm ngoài vùng dữ liệu hoặc vượt 4 GiB: {path}"
        );
        Ok(Some(Entry {
            path: path.to_owned(),
            offset,
            length: record.length,
            checksum: record.checksum,
        }))
    }
}

pub(super) fn read_entry(
    mut file: impl Read + Seek,
    archive_size: u64,
    offset: u64,
    size: u64,
    checksum: &[u8; 16],
    run: impl FnOnce(&mut dyn Read) -> Result<()>,
) -> Result<()> {
    ensure!(
        size <= MAX_ZIP_ENTRY
            && offset
                .checked_add(size)
                .is_some_and(|end| end <= archive_size),
        "Mục PCK nằm ngoài vùng dữ liệu. Hãy quét lại"
    );
    file.seek(SeekFrom::Start(offset))?;
    let mut input = file.take(size);
    if *checksum == [0; 16] {
        return run(&mut input);
    }
    let mut digest = Md5::new();
    run(&mut DigestReader {
        input: &mut input,
        digest: &mut digest,
    })?;
    if input.limit() == 0 {
        let actual: [u8; 16] = digest.finalize().into();
        ensure!(
            actual == *checksum,
            "MD5 của mục PCK không khớp. Dữ liệu đã thay đổi hoặc bị hỏng"
        );
    }
    Ok(())
}

struct DigestReader<'a, R> {
    input: &'a mut R,
    digest: &'a mut Md5,
}

impl<R: Read> Read for DigestReader<'_, R> {
    fn read(&mut self, input: &mut [u8]) -> std::io::Result<usize> {
        let count = self.input.read(input)?;
        self.digest.update(&input[..count]);
        Ok(count)
    }
}

fn read_u32(input: &mut impl Read) -> Result<u32> {
    Ok(u32::from_le_bytes(take_bytes(input)?))
}

fn read_u64(input: &mut impl Read) -> Result<u64> {
    Ok(u64::from_le_bytes(take_bytes(input)?))
}

fn take_bytes<const N: usize>(input: &mut impl Read) -> Result<[u8; N]> {
    let mut data = [0; N];
    input.read_exact(&mut data).context("PCK kết thúc sớm")?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn opens_embedded_pck_with_relative_base_in_exe() -> Result<()> {
        let mut exe = b"MZ\x90\x00FAKE_EXE_HEADER_BYTES_FOR_TEST".to_vec();
        let pck_start = exe.len() as u64;

        let payload = b"embedded godot asset bytes";
        let checksum: [u8; 16] = Md5::digest(payload).into();
        let path = b"res://icon.bin";
        let padded_path_len = (path.len() + 3) & !3;

        let mut pck = Vec::new();
        pck.extend_from_slice(b"GDPC");
        pck.extend_from_slice(&3u32.to_le_bytes()); // format v3
        pck.extend_from_slice(&4u32.to_le_bytes()); // major
        pck.extend_from_slice(&3u32.to_le_bytes()); // minor
        pck.extend_from_slice(&0u32.to_le_bytes()); // patch
        pck.extend_from_slice(&RELATIVE_BASE.to_le_bytes());
        let file_base = 96u64;
        let dir_offset = file_base + payload.len() as u64;
        pck.extend_from_slice(&file_base.to_le_bytes());
        pck.extend_from_slice(&dir_offset.to_le_bytes());
        pck.resize(file_base as usize, 0);
        pck.extend_from_slice(payload);

        // Directory at dir_offset
        pck.extend_from_slice(&1u32.to_le_bytes()); // 1 entry
        pck.extend_from_slice(&(padded_path_len as u32).to_le_bytes());
        pck.extend_from_slice(path);
        pck.resize(pck.len() + (padded_path_len - path.len()), 0);
        pck.extend_from_slice(&0u64.to_le_bytes()); // relative offset
        pck.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        pck.extend_from_slice(&checksum);
        pck.extend_from_slice(&0u32.to_le_bytes()); // flags

        let pck_size = pck.len() as u64;
        exe.extend_from_slice(&pck);
        exe.extend_from_slice(&pck_size.to_le_bytes());
        exe.extend_from_slice(b"GDPC");

        let total = exe.len() as u64;
        let mut cursor = Cursor::new(&exe);
        assert_eq!(
            embedded_range(&mut cursor, total)?,
            Some((pck_start, total - 12))
        );

        let mut dir = Directory::open(Cursor::new(&exe), total)?;
        assert_eq!(dir.version, 3);
        assert_eq!(dir.count(), 1);
        let record = dir.next_record()?.unwrap();
        let entry = dir.entry(record)?.unwrap();
        assert_eq!(entry.path, "icon.bin");
        assert_eq!(entry.offset, pck_start + file_base);
        assert_eq!(
            &exe[entry.offset as usize..(entry.offset + entry.length) as usize],
            payload
        );
        Ok(())
    }
}
