use super::bytes;
use crate::{catalog::Asset, media::READ_LIMIT};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::borrow::Cow;

const MAX_BLOCK: usize = 1024 * 1024;
const MAX_PROBE_BLOCK: usize = 8192;

struct Compressed<'a> {
    block_size: usize,
    total: usize,
    sizes: &'a [u8],
    blocks: Reader<'a>,
}

impl<'a> Compressed<'a> {
    fn header(mut reader: Reader<'a>) -> Result<Self> {
        ensure!(reader.take(4)? == b"RSCC", "Thiếu đầu tài nguyên nén Godot");
        ensure!(
            reader.u32()? == 2,
            "Tài nguyên Godot dùng kiểu nén khác Zstandard"
        );
        let block_size = reader.u32()? as usize;
        let total = reader.u32()? as usize;
        ensure!(
            (1..=MAX_BLOCK).contains(&block_size),
            "Kích thước khối nén Godot không hợp lệ"
        );
        ensure!(
            (4..=READ_LIMIT as usize).contains(&total),
            "Tài nguyên Godot giải nén vượt giới hạn 128 MiB hoặc bị cắt ngắn"
        );
        // An exact multiple of the block size is followed by an empty Zstandard frame.
        let count = total / block_size + 1;
        ensure!(count <= 65_536, "Tài nguyên Godot có quá nhiều khối nén");
        let sizes = reader.take(count * 4)?;
        Ok(Self {
            block_size,
            total,
            sizes,
            blocks: reader,
        })
    }
}

pub(crate) fn audio_prefix(data: &[u8]) -> Option<Vec<u8>> {
    let mut file = Compressed::header(Reader(data)).ok()?;
    let expected = file.block_size.min(file.total);
    if expected > MAX_PROBE_BLOCK {
        return None;
    }
    let len = u32::from_le_bytes(file.sizes[..4].try_into().ok()?) as usize;
    let block = file.blocks.take(len).ok()?;
    let mut output = Vec::with_capacity(expected);
    crate::zstd_frame::decode_with(block, expected, MAX_PROBE_BLOCK as u64, |chunk| {
        output.extend_from_slice(chunk)
    })
    .ok()?;
    Some(output)
}

pub(crate) fn binary_bytes(data: &[u8], check: impl Fn() -> Result<()>) -> Result<Cow<'_, [u8]>> {
    if !data.starts_with(b"RSCC") {
        return Ok(Cow::Borrowed(data));
    }
    let body = data
        .strip_suffix(b"RSCC")
        .context("Thiếu phần cuối tài nguyên nén Godot")?;
    let mut file = Compressed::header(Reader(body))?;
    let mut output = Vec::new();
    for (index, &size) in file.sizes.as_chunks::<4>().0.iter().enumerate() {
        check()?;
        let expected = file.block_size.min(file.total - index * file.block_size);
        let block = file.blocks.take(u32::from_le_bytes(size) as usize)?;
        crate::zstd_frame::decode_with(block, expected, MAX_BLOCK as u64, |chunk| {
            output.extend_from_slice(chunk)
        })?;
    }
    ensure!(
        file.blocks.0.is_empty(),
        "Dữ liệu thừa sau các khối nén Godot"
    );
    Ok(Cow::Owned(output))
}

struct Member<'a> {
    path: &'a str,
    offset: usize,
}

pub(crate) struct BinaryResource<'a> {
    pub(crate) kind: &'a str,
    pub(crate) real_bytes: usize,
    version: [u32; 3],
    names: Vec<&'a str>,
    data: &'a [u8],
    external: Vec<(&'a str, &'a str)>,
    members: Vec<Member<'a>>,
}

impl<'a> BinaryResource<'a> {
    pub(crate) fn parse(data: &'a [u8]) -> Result<Self> {
        let body = data
            .strip_suffix(b"RSRC")
            .context("Thiếu phần cuối tài nguyên Godot")?;
        // RSRC offsets include the first marker. Inflated RSCC offsets begin at the endian flag.
        let mut header = Reader(body.strip_prefix(b"RSRC").unwrap_or(body));
        ensure!(header.u32()? == 0, "Chưa hỗ trợ Godot Big Endian");
        header.u32()?;
        let version = [header.u32()?, header.u32()?, header.u32()?];
        ensure!(
            version[0] == 4 && (4..=6).contains(&version[2]),
            "Chưa hỗ trợ phiên bản tài nguyên Godot này"
        );
        let kind = header.string()?;
        header.u64()?;
        let flags = header.u32()?;
        header.u64()?;
        if flags & 8 != 0 {
            header.string()?;
        }
        header.take(44)?;
        let names = (0..header.count()?)
            .map(|_| header.string())
            .collect::<Result<Vec<_>>>()?;
        let external = (0..header.count()?)
            .map(|_| {
                let kind = header.string()?;
                let path = header.string()?;
                if flags & 2 != 0 {
                    header.u64()?;
                }
                Ok((kind, path))
            })
            .collect::<Result<Vec<_>>>()?;
        let members = (0..header.count()?)
            .map(|_| {
                Ok(Member {
                    path: header.string()?,
                    offset: usize::try_from(header.u64()?)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let header_end = body.len() - header.0.len();
        ensure!(
            !members.is_empty()
                && members
                    .iter()
                    .all(|member| (header_end..body.len()).contains(&member.offset))
                && members
                    .windows(2)
                    .all(|pair| pair[0].offset < pair[1].offset),
            "Bảng vị trí tài nguyên Godot không hợp lệ"
        );
        let resource = Self {
            kind,
            real_bytes: if flags & 4 != 0 { 8 } else { 4 },
            version,
            names,
            data: body,
            external,
            members,
        };
        resource.root_properties()?;
        Ok(resource)
    }

    fn member(&self, index: usize) -> Reader<'a> {
        let start = self.members[index].offset;
        let end = self
            .members
            .get(index + 1)
            .map_or(self.data.len(), |member| member.offset);
        Reader(&self.data[start..end])
    }

    pub(crate) fn root_properties(&self) -> Result<Reader<'a>> {
        let mut root = self.member(self.members.len() - 1);
        ensure!(
            root.string()? == self.kind,
            "Loại tài nguyên gốc Godot không khớp"
        );
        Ok(root)
    }

    pub(crate) fn property_name(&self, reader: &mut Reader<'a>) -> Result<&'a str> {
        let index = reader.u32()?;
        if index & 0x8000_0000 != 0 {
            reader.string_at((index & 0x7fff_ffff) as usize)
        } else {
            self.names
                .get(index as usize)
                .copied()
                .context("Tên thuộc tính Godot không hợp lệ")
        }
    }

    fn metadata(&self, compressed: bool) -> Result<Value> {
        let short = |value: &str| value.chars().take(768).collect::<String>();
        let dependencies: Vec<_> = self
            .external
            .iter()
            .take(96)
            .map(|(kind, path)| json!({"loại": short(kind), "đường_dẫn": short(path)}))
            .collect();
        let embedded = (0..self.members.len() - 1)
            .take(96)
            .map(|index| {
                let kind = self.member(index).string()?;
                Ok(json!({"loại": short(kind), "đường_dẫn": short(self.members[index].path)}))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({
            "lớp_gốc": short(self.kind),
            "godot": format!("{}.{}", self.version[0], self.version[1]),
            "phiên_bản_nhị_phân": self.version[2],
            "nén_zstandard": compressed,
            "số_tài_nguyên_đi_kèm": self.external.len(),
            "số_tài_nguyên_nhúng": self.members.len() - 1,
            "tài_nguyên_đi_kèm": dependencies,
            "tài_nguyên_nhúng": embedded,
        }))
    }
}

pub fn inspect(asset: &Asset) -> Result<Value> {
    let data = bytes(asset, READ_LIMIT)?;
    let compressed = data.starts_with(b"RSCC");
    let binary = binary_bytes(&data, || Ok(()))?;
    BinaryResource::parse(&binary)?.metadata(compressed)
}

pub(crate) struct Reader<'a>(pub(crate) &'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (value, remaining) = self
            .0
            .split_at_checked(count)
            .context("Tài nguyên Godot bị cắt ngắn")?;
        self.0 = remaining;
        Ok(value)
    }

    pub(crate) fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    pub(crate) fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into()?))
    }

    pub(crate) fn string(&mut self) -> Result<&'a str> {
        let len = self.u32()? as usize;
        self.string_at(len)
    }

    pub(crate) fn string_at(&mut self, len: usize) -> Result<&'a str> {
        ensure!(len <= 16 * 1024, "Chuỗi trong tài nguyên Godot quá dài");
        let bytes = self.take(len)?;
        Ok(std::str::from_utf8(
            bytes.strip_suffix(&[0]).unwrap_or(bytes),
        )?)
    }

    pub(crate) fn count(&mut self) -> Result<usize> {
        let count = self.u32()? as usize;
        ensure!(count <= 65_536, "Bảng tài nguyên Godot quá lớn");
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zstd_raw(data: &[u8]) -> Vec<u8> {
        let mut frame = b"\x28\xb5\x2f\xfd\x20".to_vec();
        frame.push(data.len() as u8);
        let header = ((data.len() as u32) << 3) | 1;
        frame.extend(&header.to_le_bytes()[..3]);
        frame.extend(data);
        frame
    }

    #[test]
    fn decompresses_rscc_blocks_and_validates_boundaries() -> Result<()> {
        let payload = b"abcdefghijklmno!";
        let mut file = b"RSCC".to_vec();
        for value in [2u32, 8, payload.len() as u32] {
            file.extend(value.to_le_bytes());
        }
        let blocks = [&payload[..8], &payload[8..], &[]].map(zstd_raw);
        for block in &blocks {
            file.extend((block.len() as u32).to_le_bytes());
        }
        for block in &blocks {
            file.extend(block);
        }
        file.extend(b"RSCC");
        assert_eq!(
            audio_prefix(&file[..file.len() - 4]).as_deref(),
            Some(&payload[..8])
        );
        assert_eq!(binary_bytes(&file, || Ok(()))?.as_ref(), payload);
        assert!(binary_bytes(&file[..file.len() - 1], || Ok(())).is_err());
        assert!(binary_bytes(&file, || anyhow::bail!("dừng")).is_err());
        file[16] += 1;
        assert!(binary_bytes(&file, || Ok(())).is_err());
        Ok(())
    }
}
