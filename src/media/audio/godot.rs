use super::{raw_pcm, Pcm};
use crate::source::godot_resource::{audio_prefix, BinaryResource, Reader};
use anyhow::{bail, ensure, Result};

pub(crate) fn godot_audio_format(head: &[u8]) -> Option<&'static str> {
    let inflated;
    let head = if let Some(payload) = head.strip_prefix(b"RSRC") {
        payload
    } else if head.starts_with(b"RSCC") {
        inflated = audio_prefix(head)?;
        &inflated
    } else {
        return None;
    };
    if !head.starts_with(b"\0\0\0\0")
        || head.get(8..12) != Some(&4u32.to_le_bytes())
        || head.get(20..24) != Some(&15u32.to_le_bytes())
    {
        return None;
    }
    // Some archives expose only the first 40 file bytes for classification.
    match head.get(24..36)? {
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

impl<'a> Reader<'a> {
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
    pub(super) is_mp3: bool,
    rate: u32,
    stereo: bool,
}

pub(super) fn read(data: &[u8]) -> Result<AudioResource<'_>> {
    let resource = BinaryResource::parse(data)?;
    ensure!(
        matches!(resource.kind, "AudioStreamWAV" | "AudioStreamMP3"),
        "Tài nguyên Godot không chứa âm thanh WAV hoặc MP3"
    );
    let mut properties = resource.root_properties()?;
    let mut result = AudioResource {
        audio: &[],
        format: 0,
        is_mp3: resource.kind == "AudioStreamMP3",
        rate: 44_100,
        stereo: false,
    };
    for _ in 0..properties.count()? {
        let name = resource.property_name(&mut properties)?;
        let value = properties.variant(resource.real_bytes, 0)?;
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
