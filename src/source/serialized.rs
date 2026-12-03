use anyhow::{anyhow, ensure, Context, Result};
use std::collections::HashSet;
use std::io::{Cursor, Read};

const MAX_METADATA: u64 = 32 * 1024 * 1024;
const MAX_RECORDS: usize = 200_000;

pub(super) struct Directory {
    pub version: u32,
    pub engine: String,
    pub platform: i32,
    pub objects: Vec<Object>,
}

pub(super) struct Object {
    pub path_id: i64,
    pub class_id: i32,
    pub offset: u64,
    pub size: u64,
}

struct Header {
    version: u32,
    size: u64,
    metadata_size: u64,
    data_at: u64,
    header_size: u64,
    big_endian: bool,
}

// Header fields are always big endian. Metadata follows the byte-order flag.
fn header(bytes: &[u8]) -> Result<Header> {
    let mut r = Cursor::new(bytes);
    let mut metadata_size = u64::from(u32::from_be_bytes(read_array(&mut r)?));
    let mut size = u64::from(u32::from_be_bytes(read_array(&mut r)?));
    let version = u32::from_be_bytes(read_array(&mut r)?);
    let mut data_at = u64::from(u32::from_be_bytes(read_array(&mut r)?));
    let [endian, ..]: [u8; 4] = read_array(&mut r)?;
    ensure!(endian <= 1, "Thứ tự byte Unity SerializedFile không hợp lệ");
    if version >= 22 {
        metadata_size = u64::from(u32::from_be_bytes(read_array(&mut r)?));
        size = u64::from_be_bytes(read_array(&mut r)?);
        data_at = u64::from_be_bytes(read_array(&mut r)?);
        let _: [u8; 8] = read_array(&mut r)?;
    }
    Ok(Header {
        version,
        size,
        metadata_size,
        data_at,
        header_size: r.position(),
        big_endian: endian == 1,
    })
}

impl Header {
    fn fits(&self, length: u64) -> bool {
        self.size == length
            && self.data_at <= length
            && self.data_at >= self.header_size
            && self.metadata_size <= self.data_at - self.header_size
    }
}

pub(super) fn recognizable(bytes: &[u8], length: u64) -> bool {
    header(bytes)
        .is_ok_and(|h| (17..=22).contains(&h.version) && h.metadata_size >= 14 && h.fits(length))
}

fn read_header(mut input: impl Read, length: u64) -> Result<Header> {
    let mut bytes = [0; 48];
    input
        .read_exact(&mut bytes[..20])
        .context("Tiêu đề SerializedFile bị cắt ngắn")?;
    let version = u32::from_be_bytes(bytes[8..12].try_into()?);
    ensure!(
        (17..=22).contains(&version),
        "Chưa hỗ trợ Unity SerializedFile format {version}"
    );
    if version == 22 {
        input
            .read_exact(&mut bytes[20..])
            .context("Tiêu đề SerializedFile mở rộng bị cắt ngắn")?;
    }
    let header = header(&bytes)?;
    ensure!(
        header.fits(length),
        "Kích thước hoặc vùng metadata SerializedFile không hợp lệ"
    );
    Ok(header)
}

pub(super) fn desktop_revision(mut input: impl Read, length: u64) -> Result<String> {
    let header = read_header(&mut input, length)?;
    ensure!(
        !header.big_endian,
        "Tài nguyên Unity big-endian chưa hỗ trợ"
    );
    let mut data = vec![0; header.metadata_size.min(132) as usize];
    input.read_exact(&mut data)?;
    let mut metadata = Metadata {
        remaining: &data,
        big_endian: false,
    };
    let revision = metadata.engine()?;
    let platform = metadata.i32()?;
    ensure!(
        matches!(platform, 5 | 19),
        "Tài nguyên Unity cho nền tảng {platform} chưa hỗ trợ"
    );
    Ok(revision)
}

impl Directory {
    pub fn open(
        mut input: impl Read,
        length: u64,
        check: &impl Fn() -> Result<()>,
    ) -> Result<Self> {
        let header = read_header(&mut input, length)?;
        let version = header.version;
        ensure!(
            header.metadata_size <= MAX_METADATA,
            "Metadata SerializedFile vượt 32 MiB"
        );
        let mut metadata = vec![0; header.metadata_size as usize];
        for chunk in metadata.chunks_mut(64 * 1024) {
            check()?;
            input.read_exact(chunk)?;
        }
        let mut m = Metadata {
            remaining: &metadata,
            big_endian: header.big_endian,
        };
        let engine = m.engine()?;
        let platform = m.i32()?;
        let [tree] = m.take::<1>()?;
        ensure!(tree <= 1, "Cờ TypeTree không hợp lệ");
        let type_count = m.count(23)?;
        let mut types = Vec::with_capacity(type_count);
        for _ in 0..type_count {
            check()?;
            let class_id = m.i32()?;
            m.skip(if class_id == 114 { 35 } else { 19 })?;
            if tree == 1 {
                let nodes = m.count(if version >= 19 { 32 } else { 24 })?;
                let strings = m.i32()?;
                let strings =
                    usize::try_from(strings).context("Độ dài chuỗi TypeTree không hợp lệ")?;
                let node_size = if version >= 19 { 32 } else { 24 };
                m.skip(nodes * node_size)?;
                m.skip(strings)?;
                if version >= 21 {
                    let dependencies = m.count(4)?;
                    m.skip(dependencies * 4)?;
                }
            }
            types.push(class_id);
        }

        let count = m.count(if version >= 22 { 24 } else { 20 })?;
        let mut objects = Vec::with_capacity(count);
        let mut seen = HashSet::with_capacity(count);
        for _ in 0..count {
            check()?;
            let consumed = metadata.len() - m.remaining.len();
            m.skip((4 - consumed % 4) % 4)?;
            let path_id = m.i64()?;
            ensure!(seen.insert(path_id), "Path ID Unity trùng: {path_id}");
            let offset = if version >= 22 {
                u64::try_from(m.i64()?).context("Offset đối tượng Unity âm")?
            } else {
                u64::from(m.u32()?)
            };
            let size = u64::from(m.u32()?);
            let index = usize::try_from(m.i32()?).context("Chỉ mục kiểu Unity âm")?;
            let class_id = *types
                .get(index)
                .context("Chỉ mục kiểu Unity vượt danh mục")?;
            // Check relative ranges before adding the absolute data offset.
            let available = length - header.data_at;
            ensure!(
                offset <= available && size <= available - offset,
                "Đối tượng Unity vượt vùng dữ liệu: {path_id}"
            );
            objects.push(Object {
                path_id,
                class_id,
                offset: header.data_at + offset,
                size,
            });
        }
        Ok(Self {
            version,
            engine,
            platform,
            objects,
        })
    }
}

struct Metadata<'a> {
    remaining: &'a [u8],
    big_endian: bool,
}

impl Metadata<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (data, remaining) = self
            .remaining
            .split_at_checked(N)
            .ok_or_else(|| anyhow!("Metadata Unity bị cắt ngắn"))?;
        self.remaining = remaining;
        Ok(data.try_into()?)
    }

    fn skip(&mut self, size: usize) -> Result<()> {
        self.remaining = self
            .remaining
            .get(size..)
            .context("Metadata Unity bị cắt ngắn")?;
        Ok(())
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }

    fn u32(&mut self) -> Result<u32> {
        let data = self.take()?;
        Ok(if self.big_endian {
            u32::from_be_bytes(data)
        } else {
            u32::from_le_bytes(data)
        })
    }

    fn i64(&mut self) -> Result<i64> {
        let data = self.take()?;
        Ok(if self.big_endian {
            i64::from_be_bytes(data)
        } else {
            i64::from_le_bytes(data)
        })
    }

    fn count(&mut self, minimum_size: usize) -> Result<usize> {
        let count = usize::try_from(self.i32()?).context("Số mục metadata Unity âm")?;
        ensure!(
            count <= MAX_RECORDS && count <= self.remaining.len() / minimum_size,
            "Số mục metadata Unity vượt giới hạn"
        );
        Ok(count)
    }

    fn engine(&mut self) -> Result<String> {
        let len = self
            .remaining
            .iter()
            .take(128)
            .position(|&b| b == 0)
            .context("Chuỗi phiên bản Unity không hợp lệ")?;
        let version = std::str::from_utf8(&self.remaining[..len])?.to_owned();
        ensure!(
            !version.chars().any(char::is_control),
            "Chuỗi phiên bản Unity không hợp lệ"
        );
        self.skip(len + 1)?;
        Ok(version)
    }
}

fn read_array<const N: usize>(reader: &mut impl Read) -> Result<[u8; N]> {
    let mut result = [0; N];
    reader.read_exact(&mut result)?;
    Ok(result)
}
