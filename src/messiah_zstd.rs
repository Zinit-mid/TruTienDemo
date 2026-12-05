use anyhow::{ensure, Context, Result};
use std::io::Read;

const HEADER_SIZE: usize = 8;

pub(crate) fn decode(block: &[u8], expected: usize) -> Result<Vec<u8>> {
    let mut output = Vec::with_capacity(expected);
    decode_with(block, expected, |chunk| output.extend_from_slice(chunk))?;
    Ok(output)
}

/// Validates and decodes a Messiah ZSTD block from `input`, handing the output to `sink`
/// in pieces so callers that only need a prefix never hold the whole result.
pub(crate) fn decode_with(
    mut input: impl Read,
    expected: usize,
    sink: impl FnMut(&[u8]),
) -> Result<()> {
    let mut block = [0; HEADER_SIZE];
    input
        .read_exact(&mut block)
        .context("Thiếu đầu khối ZSTD")?;
    ensure!(block.starts_with(b"ZSTD"), "Đầu khối ZSTD không hợp lệ");
    let declared = u32::from_le_bytes(block[4..HEADER_SIZE].try_into().unwrap());
    ensure!(
        declared as usize == expected,
        "Kích thước khai báo của khối ZSTD không khớp"
    );
    crate::zstd_frame::decode_with(input, expected, 64 * 1024 * 1024, sink)
}
