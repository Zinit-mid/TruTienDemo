use super::{Pcm, MAX_PCM_SAMPLES, PREVIEW_SECONDS};
use anyhow::{ensure, Context, Result};
use ogg::PacketReader;
use opus_decoder::OpusDecoder;
use std::io::Cursor;

const RATE: u32 = 48_000;
const MAX_PACKET_FRAMES: usize = 5760;

pub(crate) fn is_ogg_opus(data: &[u8]) -> bool {
    data.starts_with(b"OggS\0")
        && data.get(26).is_some_and(|&segments| {
            data.get(27 + usize::from(segments)..)
                .is_some_and(|body| body.starts_with(b"OpusHead"))
        })
}

pub(super) fn decode(data: &[u8], preview: bool, check: impl Fn() -> Result<()>) -> Result<Pcm> {
    let mut stream = PacketReader::new(Cursor::new(data));
    let head = stream.read_packet_expected().context("Thiếu header Opus")?;
    ensure!(
        head.first_in_stream() && head.data.starts_with(b"OpusHead") && head.data.len() >= 19,
        "Header Opus không hợp lệ"
    );
    let channels = usize::from(head.data[9]);
    ensure!(
        (1..=15).contains(&head.data[8]) && (1..=2).contains(&channels) && head.data[18] == 0,
        "Chỉ hỗ trợ Opus mono hoặc stereo với channel mapping 0"
    );
    let skip = usize::from(u16::from_le_bytes(head.data[10..12].try_into()?));
    let gain_db = f32::from(i16::from_le_bytes(head.data[16..18].try_into()?)) / 256.0;
    let gain = 32_768.0 * 10_f32.powf(gain_db / 20.0);
    let serial = head.stream_serial();
    let tags = stream
        .read_packet_expected()
        .context("Thiếu thẻ OpusTags")?;
    ensure!(
        tags.stream_serial() == serial && tags.data.starts_with(b"OpusTags"),
        "Thẻ OpusTags không hợp lệ"
    );
    let limit = if preview {
        (RATE * PREVIEW_SECONDS) as usize
    } else {
        MAX_PCM_SAMPLES / channels
    };
    let mut decoder = OpusDecoder::new(RATE, channels)?;
    let mut buffer = vec![0.0; MAX_PACKET_FRAMES * channels];
    let mut samples = Vec::new();
    let mut total = 0usize;
    let mut origin = None;
    let mut previous_end = 0usize;
    let clipped_preview = loop {
        check()?;
        let packet = stream
            .read_packet_expected()
            .context("Tệp OGG Opus bị cắt ngắn")?;
        ensure!(
            packet.stream_serial() == serial && !packet.data.is_empty(),
            "Gói Opus không hợp lệ"
        );
        let decoded = decoder.decode_float(&packet.data, &mut buffer, false)?;
        let start = skip.saturating_sub(total).min(decoded);
        let available = (limit - samples.len() / channels).min(decoded - start);
        samples.extend(
            buffer[start * channels..(start + available) * channels]
                .iter()
                .map(|sample| (sample * gain).round() as i16),
        );
        total += decoded;
        if !packet.last_in_page() {
            continue;
        }

        let granule = usize::try_from(packet.absgp_page()).context("Vị trí mẫu Opus quá lớn")?;
        let origin = *origin.get_or_insert_with(|| granule.saturating_sub(total));
        let end = granule
            .checked_sub(origin)
            .context("Vị trí mẫu Opus không hợp lệ")?;
        ensure!(
            end >= previous_end && (end == total || packet.last_in_stream() && end <= total),
            "Không thể xác định độ dài trang Opus"
        );
        let playable = end.saturating_sub(skip);
        if playable > limit {
            ensure!(preview, "Âm thanh WAV giải mã vượt giới hạn 128 MiB");
            break true;
        }
        previous_end = end;
        if packet.last_in_stream() {
            ensure!(
                end > skip && stream.read_packet()?.is_none(),
                "Luồng Opus rỗng hoặc có nhiều đoạn nối tiếp"
            );
            samples.truncate(playable * channels);
            break false;
        }
    };
    Ok(Pcm {
        rate: RATE,
        channels: channels as u16,
        samples,
        clipped_preview,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ogg::writing::{PacketWriteEndInfo, PacketWriter};

    fn fixture(channels: u8, end: u64) -> Result<Vec<u8>> {
        let mut ogg = PacketWriter::new(Vec::new());
        let mut head = b"OpusHead".to_vec();
        head.extend([1, channels]);
        head.extend(312u16.to_le_bytes());
        head.extend(RATE.to_le_bytes());
        head.extend(0i16.to_le_bytes());
        head.push(0);
        ogg.write_packet(head, 13, PacketWriteEndInfo::EndPage, 0)?;
        ogg.write_packet(
            b"OpusTags\0\0\0\0\0\0\0\0".as_slice(),
            13,
            PacketWriteEndInfo::EndPage,
            0,
        )?;
        let silence = [0xf8, 0xff, 0xfe];
        ogg.write_packet(
            silence.as_slice(),
            13,
            PacketWriteEndInfo::NormalPacket,
            960,
        )?;
        ogg.write_packet(silence.as_slice(), 13, PacketWriteEndInfo::EndStream, end)?;
        Ok(ogg.into_inner())
    }

    #[test]
    fn detects_opus_and_trims_initial_and_final_samples_in_mono_and_stereo() -> Result<()> {
        for channels in [1, 2] {
            let audio = fixture(channels, 1_400)?;
            assert_eq!(crate::source::detect(&audio[..40], "opus").1, "OGG OPUS");
            let pcm = decode(&audio, false, || Ok(()))?;
            assert_eq!(pcm.sample_rate(), RATE);
            assert_eq!(pcm.channels(), u16::from(channels));
            assert_eq!(pcm.samples.len(), (1_400 - 312) * usize::from(channels));
        }
        assert!(decode(&fixture(3, 1_400)?, false, || Ok(())).is_err());
        assert!(decode(&fixture(1, 311)?, false, || Ok(())).is_err());
        let mut truncated = fixture(1, 1_400)?;
        truncated.pop();
        assert!(decode(&truncated, false, || Ok(())).is_err());
        Ok(())
    }
}
