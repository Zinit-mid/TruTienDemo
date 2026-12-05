use super::READ_LIMIT;
use crate::{
    catalog::{Asset, Group},
    source,
};
use anyhow::{ensure, Context, Result};
use std::io::{self, BufWriter, Cursor, Write};
use std::time::Duration;
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{DecoderOptions, CODEC_TYPE_NULL},
    errors::Error,
    formats::FormatOptions,
    io::MediaSourceStream,
    meta::MetadataOptions,
    probe::Hint,
};

mod godot;
mod opus;
mod unity;
pub(crate) use godot::godot_audio_format;
pub(crate) use opus::is_ogg_opus;

pub const PREVIEW_SECONDS: u32 = 20;
const MAX_PCM_SAMPLES: usize = 64 * 1024 * 1024;

pub struct Pcm {
    rate: u32,
    channels: u16,
    samples: Vec<i16>,
    pub clipped_preview: bool,
}

impl Pcm {
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn duration(&self) -> Duration {
        Duration::from_secs_f64(
            self.samples.len() as f64 / f64::from(self.rate * u32::from(self.channels)),
        )
    }

    pub fn write_wav(&self, output: impl Write) -> Result<()> {
        let mut output = BufWriter::new(output);
        let data_size = (self.samples.len() * 2) as u32;
        let block = self.channels * 2;
        output.write_all(b"RIFF")?;
        output.write_all(&(36 + data_size).to_le_bytes())?;
        output.write_all(b"WAVEfmt ")?;
        output.write_all(&16u32.to_le_bytes())?;
        output.write_all(&1u16.to_le_bytes())?;
        output.write_all(&self.channels.to_le_bytes())?;
        output.write_all(&self.rate.to_le_bytes())?;
        output.write_all(&(self.rate * u32::from(block)).to_le_bytes())?;
        output.write_all(&block.to_le_bytes())?;
        output.write_all(&16u16.to_le_bytes())?;
        output.write_all(b"data")?;
        output.write_all(&data_size.to_le_bytes())?;
        for sample in &self.samples {
            output.write_all(&sample.to_le_bytes())?;
        }
        output.flush()?;
        Ok(())
    }
}

pub fn supports(asset: &Asset) -> bool {
    asset.group == Group::Audio
        && matches!(
            asset.format.as_str(),
            "WAV"
                | "MP3"
                | "OGG"
                | "OGG OPUS"
                | "FLAC"
                | "GODOT WAV"
                | "GODOT MP3"
                | "GODOT AUDIO RSCC"
                | "UNITY AUDIOCLIP"
        )
}

pub fn decode(asset: &Asset, preview: bool, check: impl Fn() -> Result<()>) -> Result<Pcm> {
    check()?;
    ensure!(
        supports(asset),
        "Chưa hỗ trợ giải mã định dạng âm thanh này"
    );
    let mut data = source::bytes(asset, READ_LIMIT)?;
    check()?;
    if asset.format == "UNITY AUDIOCLIP" {
        data = unity::payload(asset, &data)?;
        check()?;
        if data.starts_with(b"FSB5") {
            return unity::decode_fsb5(&data, preview);
        }
    }
    if data.starts_with(b"RSRC") || data.starts_with(b"RSCC") {
        let binary = source::godot_resource::binary_bytes(&data, &check)?;
        let resource = godot::read(&binary)?;
        if !resource.is_mp3 {
            return godot::decode_pcm(resource, preview);
        }
        data = resource.audio.to_vec();
    }
    if is_ogg_opus(&data) {
        return opus::decode(&data, preview, check);
    }
    if data.starts_with(b"RIFF") {
        let size = data.get(4..8).context("Header WAV bị cắt ngắn")?;
        let declared = u32::from_le_bytes(size.try_into()?) as u64;
        ensure!(declared + 8 <= data.len() as u64, "Dữ liệu WAV bị cắt ngắn");
    }
    let stream = MediaSourceStream::new(Box::new(Cursor::new(data)), Default::default());
    let options = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let mut format = symphonia::default::get_probe()
        .format(&Hint::new(), stream, &options, &MetadataOptions::default())
        .context("Không mở được tệp âm thanh")?
        .format;
    let track = format
        .default_track()
        .filter(|track| track.codec_params.codec != CODEC_TYPE_NULL)
        .context("Không tìm thấy luồng âm thanh hỗ trợ")?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .context("Codec âm thanh chưa được hỗ trợ")?;
    let mut samples = Vec::new();
    let mut shape = None;
    let mut clipped_preview = false;
    let mut buffer = None;
    loop {
        check()?;
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(Error::IoError(error)) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(error) => {
                return Err(anyhow::Error::new(error).context("Không đọc được gói âm thanh"))
            }
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder
            .decode(&packet)
            .context("Không giải mã được gói âm thanh")?;
        if decoded.frames() == 0 {
            continue;
        }
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        ensure!(
            (1..=2).contains(&channels),
            "Chỉ hỗ trợ âm thanh mono hoặc stereo"
        );
        ensure!(
            (1..=192_000).contains(&spec.rate),
            "Tần số lấy mẫu ngoài phạm vi hỗ trợ"
        );
        ensure!(
            *shape.get_or_insert(spec) == spec,
            "Luồng âm thanh thay đổi tần số lấy mẫu hoặc số kênh"
        );
        let capacity = decoded.capacity() as u64;
        ensure!(
            capacity <= 1_000_000,
            "Gói âm thanh vượt giới hạn kích thước"
        );
        if buffer
            .as_ref()
            .is_none_or(|buf: &SampleBuffer<i16>| buf.capacity() < capacity as usize * channels)
        {
            buffer = Some(SampleBuffer::<i16>::new(capacity, spec));
        }
        let buffer = buffer.as_mut().context("Không tạo được bộ đệm âm thanh")?;
        buffer.copy_interleaved_ref(decoded);
        let limit = if preview {
            (spec.rate * PREVIEW_SECONDS) as usize * channels
        } else {
            MAX_PCM_SAMPLES
        };
        if buffer.len() > limit - samples.len() {
            ensure!(preview, "Âm thanh WAV giải mã vượt giới hạn 128 MiB");
            samples.extend_from_slice(&buffer.samples()[..limit - samples.len()]);
            clipped_preview = true;
            break;
        }
        samples.extend_from_slice(buffer.samples());
    }
    let spec = shape.context("Âm thanh không chứa mẫu phát được")?;
    Ok(Pcm {
        rate: spec.rate,
        channels: spec.channels.count() as u16,
        samples,
        clipped_preview,
    })
}

fn raw_pcm(
    data: &[u8],
    rate: u32,
    channels: usize,
    sample_bytes: usize,
    preview: bool,
) -> Result<Pcm> {
    ensure!(
        (1..=192_000).contains(&rate),
        "Tần số lấy mẫu ngoài phạm vi hỗ trợ"
    );
    ensure!(
        (1..=2).contains(&channels),
        "Chỉ hỗ trợ âm thanh mono hoặc stereo"
    );
    let frame_bytes = sample_bytes * channels;
    ensure!(
        !data.is_empty() && data.len().is_multiple_of(frame_bytes),
        "Âm thanh không có mẫu hoặc có khung bị cắt ngắn"
    );
    let total = data.len() / sample_bytes;
    let limit = if preview {
        (rate * PREVIEW_SECONDS) as usize * channels
    } else {
        MAX_PCM_SAMPLES
    };
    ensure!(
        preview || total <= limit,
        "Âm thanh WAV giải mã vượt giới hạn 128 MiB"
    );
    let bytes = &data[..total.min(limit) * sample_bytes];
    let samples = if sample_bytes == 1 {
        bytes
            .iter()
            .map(|&sample| i16::from(sample as i8) << 8)
            .collect()
    } else {
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect()
    };
    Ok(Pcm {
        rate,
        channels: channels as u16,
        samples,
        clipped_preview: total > limit,
    })
}
