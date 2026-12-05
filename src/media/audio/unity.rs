use super::{raw_pcm, Pcm, READ_LIMIT};
use crate::{
    catalog::{Asset, Origin},
    source,
};
use anyhow::{ensure, Context, Result};

pub(super) fn payload(asset: &Asset, data: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        matches!(&asset.origin, Origin::UnityObject(object) if object.class_id == 83),
        "Nguồn không phải AudioClip Unity"
    );
    let revision = source::unity_desktop_revision(asset)?;
    let mut parts = revision.split('.');
    let year = parts.next().and_then(|value| value.parse::<u32>().ok());
    let minor = parts.next().and_then(|value| value.parse::<u32>().ok());
    ensure!(
        year.zip(minor)
            .is_some_and(|version| ((2020, 3)..=(2022, 3)).contains(&version)),
        "AudioClip Unity {revision} chưa hỗ trợ"
    );
    let mut reader = Reader(data);
    reader.string()?;
    reader.take(24)?; // Aligned audio and tracker fields.
    let subsound = reader.u32()?;
    reader.take(4)?; // Aligned preload, background and 3D flags.
    let path = reader.string()?;
    let offset = reader.u64()?;
    let size = reader.u64()?;
    reader.u32()?; // The stream header supplies the codec.
    ensure!(
        subsound == 0 && !path.is_empty() && size != 0,
        "Chỉ hỗ trợ AudioClip có một luồng trong tệp dữ liệu đi kèm"
    );
    source::unity_resource_stream(asset, path, offset, size, READ_LIMIT)
}

pub(super) fn decode_fsb5(data: &[u8], preview: bool) -> Result<Pcm> {
    let mut header = Reader(data);
    ensure!(
        header.take(4)? == b"FSB5" && header.u32()? == 1,
        "Chỉ hỗ trợ FSB5 phiên bản 1"
    );
    ensure!(header.u32()? == 1, "Chỉ hỗ trợ FSB5 chứa một âm thanh");
    let sample_header_bytes = header.u32()? as usize;
    let names_bytes = header.u32()? as usize;
    let audio_bytes = header.u32()? as usize;
    ensure!(header.u32()? == 2, "Chỉ hỗ trợ FSB5 dùng PCM 16 bit");
    header.u32()?;
    ensure!(
        header.u32()? & 3 == 0,
        "Chưa hỗ trợ cách lưu mẫu PCM này của FSB5"
    );
    header.take(24)?;
    let mut sample_header = Reader(header.take(sample_header_bytes)?);
    header.take(names_bytes)?;
    let audio = header.take(audio_bytes)?;
    let sample = sample_header.u64()?;
    let frames = (sample >> 34) as usize;
    let offset = (((sample >> 7) & 0x07ff_ffff) << 5) as usize;
    let rates = [
        4_000, 8_000, 11_000, 11_025, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000,
    ];
    let mut rate = rates
        .get(((sample >> 1) & 15) as usize)
        .copied()
        .unwrap_or(0);
    let mut channels = [1, 2, 6, 8][((sample >> 5) & 3) as usize];
    let mut has_more = sample & 1 != 0;
    while has_more {
        let chunk = sample_header.u32()?;
        has_more = chunk & 1 != 0;
        let data = sample_header.take(((chunk >> 1) & 0xff_ffff) as usize)?;
        match chunk >> 25 {
            1 => {
                ensure!(data.len() == 1, "Thiếu số kênh FSB5");
                channels = usize::from(data[0]);
            }
            2 => rate = u32::from_le_bytes(data.try_into()?),
            _ => (),
        }
    }
    let size = frames
        .checked_mul(channels)
        .and_then(|value| value.checked_mul(2))
        .context("Dung lượng mẫu FSB5 vượt phạm vi")?;
    let bytes = audio
        .get(offset..)
        .and_then(|rest| rest.get(..size))
        .context("Dữ liệu mẫu FSB5 bị cắt ngắn")?;
    raw_pcm(bytes, rate, channels, 2, preview)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8]> {
        let (value, rest) = self
            .0
            .split_at_checked(size)
            .context("Dữ liệu AudioClip hoặc FSB5 bị cắt ngắn")?;
        self.0 = rest;
        Ok(value)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into()?))
    }

    fn string(&mut self) -> Result<&'a str> {
        let size = self.u32()? as usize;
        ensure!(size <= 4096, "Chuỗi AudioClip Unity quá dài");
        let value = std::str::from_utf8(self.take(size)?)?;
        self.take(size.wrapping_neg() & 3)?;
        Ok(value)
    }
}
