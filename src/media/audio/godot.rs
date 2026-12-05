use super::{raw_pcm, Pcm};
use anyhow::{bail, ensure, Context, Result};

pub(crate) fn godot_audio_format(head: &[u8]) -> Option<&'static str> {
    if !head.starts_with(b"RSRC\0\0\0\0")
        || head.get(12..16) != Some(&4u32.to_le_bytes())
        || head.get(24..28) != Some(&15u32.to_le_bytes())
    {
        return None;
    }
    // The scanner has a 40-byte probe. The decoder checks the full class name.
    match head.get(28..40)? {
        b"AudioStreamW" => Some("GODOT WAV"),
        b"AudioStreamM" => Some("GODOT MP3"),
        _ => None,
    }
}

enum Value<'a> {
    Other,
    Int(u32),
    Bool(bool),
    Bytes(&'a [u8]),
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (value, remaining) = self
            .0
            .split_at_checked(count)
            .context("Tài nguyên Godot bị cắt ngắn")?;
        self.0 = remaining;
        Ok(value)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into()?))
    }

    fn string(&mut self) -> Result<&'a str> {
        let len = self.u32()? as usize;
        self.string_at(len)
    }

    fn string_at(&mut self, len: usize) -> Result<&'a str> {
        ensure!(len <= 16 * 1024, "Chuỗi trong tài nguyên Godot quá dài");
        let bytes = self.take(len)?;
        Ok(std::str::from_utf8(
            bytes.strip_suffix(&[0]).unwrap_or(bytes),
        )?)
    }

    fn count(&mut self) -> Result<usize> {
        let count = self.u32()? as usize;
        ensure!(count <= 65_536, "Bảng tài nguyên Godot quá lớn");
        Ok(count)
    }

    fn variant(&mut self, real_bytes: usize, depth: usize) -> Result<Value<'a>> {
        ensure!(depth < 16, "Tài nguyên Godot lồng quá sâu");
        let kind = self.u32()?;
        match kind {
            1 => (),
            2 => return Ok(Value::Bool(self.u32()? != 0)),
            3 => return Ok(Value::Int(self.u32()?)),
            4 => {
                self.take(real_bytes)?;
            }
            5 | 44 => {
                self.string()?;
            }
            26 | 30 => {
                let size = (self.u32()? & 0x7fff_ffff) as usize;
                ensure!(size <= 65_536, "Danh sách thuộc tính Godot quá lớn");
                for _ in 0..size * if kind == 26 { 2 } else { 1 } {
                    self.variant(real_bytes, depth + 1)?;
                }
            }
            31 => {
                let len = self.u32()? as usize;
                let bytes = self.take(len)?;
                self.take(len.wrapping_neg() & 3)?;
                return Ok(Value::Bytes(bytes));
            }
            40 | 41 => {
                self.take(8)?;
            }
            _ => bail!("Chưa hỗ trợ kiểu thuộc tính Godot {kind}"),
        }
        Ok(Value::Other)
    }
}

pub(super) struct AudioResource<'a> {
    pub(super) audio: &'a [u8],
    format: u32,
    rate: u32,
    stereo: bool,
}

pub(super) fn read(data: &[u8]) -> Result<AudioResource<'_>> {
    ensure!(
        data.len() >= 8 && data.starts_with(b"RSRC") && data.ends_with(b"RSRC"),
        "Tài nguyên Godot bị cắt ngắn"
    );
    let mut reader = Reader(&data[4..]);
    ensure!(reader.u32()? == 0, "Chưa hỗ trợ Godot Big Endian");
    reader.u32()?;
    let major = reader.u32()?;
    reader.u32()?;
    let version = reader.u32()?;
    ensure!(
        major == 4 && (4..=6).contains(&version),
        "Chưa hỗ trợ phiên bản tài nguyên Godot này"
    );
    let kind = reader.string()?;
    ensure!(
        matches!(kind, "AudioStreamWAV" | "AudioStreamMP3"),
        "Tài nguyên Godot không chứa âm thanh WAV hoặc MP3"
    );
    reader.u64()?;
    let flags = reader.u32()?;
    reader.u64()?;
    if flags & 8 != 0 {
        reader.string()?;
    }
    reader.take(44)?;
    let names = (0..reader.count()?)
        .map(|_| reader.string())
        .collect::<Result<Vec<_>>>()?;
    for _ in 0..reader.count()? {
        reader.string()?;
        reader.string()?;
        if flags & 2 != 0 {
            reader.u64()?;
        }
    }
    let mut root = 0;
    for _ in 0..reader.count()? {
        reader.string()?;
        root = usize::try_from(reader.u64()?)?;
    }
    let header_end = data.len() - reader.0.len();
    let end = data.len() - 4;
    ensure!(
        (header_end..end).contains(&root),
        "Vị trí tài nguyên âm thanh Godot không hợp lệ"
    );
    let mut properties = Reader(&data[root..end]);
    ensure!(
        properties.string()? == kind,
        "Loại tài nguyên âm thanh Godot không khớp"
    );
    let real_bytes = if flags & 4 != 0 { 8 } else { 4 };
    let mut result = AudioResource {
        audio: &[],
        format: 0,
        rate: 44_100,
        stereo: false,
    };
    for _ in 0..properties.count()? {
        let index = properties.u32()?;
        let name = if index & 0x8000_0000 == 0 {
            *names
                .get(index as usize)
                .context("Tên thuộc tính Godot không hợp lệ")?
        } else {
            properties.string_at((index & 0x7fff_ffff) as usize)?
        };
        let value = properties.variant(real_bytes, 0)?;
        match (name, value) {
            ("data", Value::Bytes(audio)) => result.audio = audio,
            ("format", Value::Int(format)) => result.format = format,
            ("mix_rate", Value::Int(rate)) => result.rate = rate,
            ("stereo", Value::Bool(stereo)) => result.stereo = stereo,
            _ => {}
        }
    }
    ensure!(
        !result.audio.is_empty(),
        "Tài nguyên Godot không có mẫu âm thanh"
    );
    Ok(result)
}

pub(super) fn decode_pcm(resource: AudioResource<'_>, preview: bool) -> Result<Pcm> {
    ensure!(
        resource.format <= 1,
        "Chỉ hỗ trợ AudioStreamWAV dùng PCM 8 hoặc 16 bit"
    );
    raw_pcm(
        resource.audio,
        resource.rate,
        if resource.stereo { 2 } else { 1 },
        resource.format as usize + 1,
        preview,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string(out: &mut Vec<u8>, text: &str) {
        out.extend((text.len() as u32 + 1).to_le_bytes());
        out.extend(text.as_bytes());
        out.push(0);
    }

    fn fixture(format: u32, bytes: &[u8]) -> Vec<u8> {
        let mut data = b"RSRC".to_vec();
        for value in [0u32, 0, 4, 4, 6] {
            data.extend(value.to_le_bytes());
        }
        string(&mut data, "AudioStreamWAV");
        data.extend(0u64.to_le_bytes());
        data.extend(3u32.to_le_bytes());
        data.extend(0u64.to_le_bytes());
        data.extend([0; 44]);
        data.extend(4u32.to_le_bytes());
        for name in ["data", "format", "mix_rate", "stereo"] {
            string(&mut data, name);
        }
        data.extend(0u32.to_le_bytes());
        data.extend(1u32.to_le_bytes());
        string(&mut data, "local://fixture");
        data.extend((data.len() as u64 + 8).to_le_bytes());
        string(&mut data, "AudioStreamWAV");
        data.extend(4u32.to_le_bytes());
        for value in [0u32, 31, bytes.len() as u32] {
            data.extend(value.to_le_bytes());
        }
        data.extend(bytes);
        data.extend([0; 3][..bytes.len().wrapping_neg() & 3].iter());
        for value in [1u32, 3, format, 2, 3, 22_050, 3, 2, 1] {
            data.extend(value.to_le_bytes());
        }
        data.extend(b"RSRC");
        data
    }

    #[test]
    fn reads_godot_wav_pcm_and_rejects_unsupported_or_truncated_resources() -> Result<()> {
        let pcm8 = fixture(0, &[128, 127, 0, 64]);
        assert_eq!(crate::source::detect(&pcm8[..40], "sample").1, "GODOT WAV");
        let audio = decode_pcm(read(&pcm8)?, false)?;
        assert_eq!((audio.sample_rate(), audio.channels()), (22_050, 2));
        assert_eq!(audio.samples, [-32768, 32512, 0, 16384]);
        let pcm16 = fixture(1, &[0, 128, 255, 127, 0, 16, 0, 224]);
        assert_eq!(
            decode_pcm(read(&pcm16)?, false)?.samples,
            [-32768, 32767, 4096, -8192]
        );
        assert!(read(&pcm16[..40]).is_err());
        assert!(decode_pcm(read(&fixture(2, &[1; 8]))?, false).is_err());
        assert!(decode_pcm(read(&fixture(1, &[1; 3]))?, false).is_err());
        Ok(())
    }
}
