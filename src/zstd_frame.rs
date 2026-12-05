use anyhow::{ensure, Context, Result};
use ruzstd::decoding::StreamingDecoder;
use std::io::Read;

const CHUNK_SIZE: usize = 64 * 1024;

pub(crate) fn decode_with(
    mut input: impl Read,
    expected: usize,
    max_window: u64,
    mut sink: impl FnMut(&[u8]),
) -> Result<()> {
    // Frame magic, descriptor and the largest frame content size field.
    let mut prefix = [0; 5 + 8];
    let mut filled = 0;
    while filled < prefix.len() {
        match input.read(&mut prefix[filled..])? {
            0 => break,
            read => filled += read,
        }
    }
    let frame = &prefix[..filled];
    ensure!(
        frame.len() >= 6 && frame.starts_with(b"\x28\xb5\x2f\xfd"),
        "Thiếu khung Zstandard hợp lệ"
    );
    let descriptor = frame[4];
    ensure!(descriptor & 3 == 0, "Khung Zstandard yêu cầu từ điển");
    // RFC 8878: a single segment uses its content size as the window.
    let window = if descriptor & 0x20 == 0 {
        let base = 1u64 << (10 + (frame[5] >> 3));
        base + (base / 8) * u64::from(frame[5] & 7)
    } else {
        let field_bytes = 1 << (descriptor >> 6);
        let field = frame
            .get(5..5 + field_bytes)
            .context("Đầu khung Zstandard bị cắt ngắn")?;
        let mut bytes = [0; 8];
        bytes[..field_bytes].copy_from_slice(field);
        let size = u64::from_le_bytes(bytes) + if field_bytes == 2 { 256 } else { 0 };
        ensure!(
            size == expected as u64,
            "Kích thước trong khung Zstandard không khớp"
        );
        size
    };
    if window > max_window {
        let limit = if max_window >= 1024 * 1024 {
            format!("{} MiB", max_window / (1024 * 1024))
        } else {
            format!("{} KiB", max_window / 1024)
        };
        anyhow::bail!("Cửa sổ Zstandard vượt giới hạn {limit}");
    }

    let mut decoder = StreamingDecoder::new(frame.chain(input)).context("Mở khung Zstandard")?;
    let size = decoder.decoder.content_size();
    ensure!(
        size == 0 || size == expected as u64,
        "Kích thước khung Zstandard không khớp"
    );
    let mut buffer = vec![0; expected.min(CHUNK_SIZE)];
    let mut remaining = expected;
    while remaining != 0 {
        let read = decoder.read(&mut buffer[..remaining.min(CHUNK_SIZE)])?;
        ensure!(read != 0, "Khung Zstandard bị cắt ngắn");
        sink(&buffer[..read]);
        remaining -= read;
    }
    ensure!(
        decoder.read(&mut [0])? == 0 && decoder.get_mut().read(&mut [0])? == 0,
        "Khung Zstandard có dữ liệu thừa"
    );
    if let Some(checksum) = decoder.decoder.get_checksum_from_data() {
        ensure!(
            decoder.decoder.get_calculated_checksum() == Some(checksum),
            "Checksum Zstandard không khớp"
        );
    }
    Ok(())
}
