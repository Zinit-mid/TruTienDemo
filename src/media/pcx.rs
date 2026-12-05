use super::{check_size, READ_LIMIT};
use anyhow::{ensure, Context, Result};
use image::{Rgba, RgbaImage};
use pcx::Reader;

const HEADER_BYTES: usize = 128;
const PALETTE_BYTES: usize = 256 * 3;

pub(crate) fn is_pcx(data: &[u8]) -> bool {
    data.len() >= HEADER_BYTES
        && data[0] == 0x0a
        && data[64] == 0
        && Reader::from_mem(&data[..HEADER_BYTES]).is_ok()
}

pub(super) fn decode(data: &[u8]) -> Result<RgbaImage> {
    let mut reader = Reader::from_mem(data).context("Đầu tệp PCX không hợp lệ")?;
    let (width, height) = reader.dimensions();
    check_size(u32::from(width), u32::from(height))?;
    ensure!(
        u64::from(height)
            * u64::from(reader.header.lane_length)
            * u64::from(reader.header.number_of_color_planes)
            <= READ_LIMIT,
        "Dữ liệu dòng ảnh PCX vượt giới hạn 128 MiB"
    );
    let mut palette = [0; PALETTE_BYTES];
    let colors = reader
        .get_palette(&mut palette)
        .context("Bảng màu PCX không hợp lệ")?;
    if colors == 256 {
        let end = data.len() - PALETTE_BYTES - 1;
        ensure!(
            end >= HEADER_BYTES,
            "Ảnh PCX không có dữ liệu trước bảng màu"
        );
        reader = Reader::from_mem(&data[..end])?;
    }

    let mut output = RgbaImage::new(u32::from(width), u32::from(height));
    if colors == 0 {
        let mut row = vec![0; usize::from(width) * 3];
        for pixels in output.rows_mut() {
            reader
                .next_row_rgb(&mut row)
                .context("Dòng RGB trong PCX bị cắt ngắn")?;
            for (pixel, &[r, g, b]) in pixels.zip(row.as_chunks::<3>().0) {
                *pixel = Rgba([r, g, b, 255]);
            }
        }
    } else {
        let mut row = vec![0; usize::from(width)];
        let colors = &palette.as_chunks::<3>().0[..colors];
        for pixels in output.rows_mut() {
            reader
                .next_row_paletted(&mut row)
                .context("Dòng bảng màu trong PCX bị cắt ngắn")?;
            for (pixel, &index) in pixels.zip(&row) {
                let &[r, g, b] = colors
                    .get(usize::from(index))
                    .context("Chỉ số màu PCX không hợp lệ")?;
                *pixel = Rgba([r, g, b, 255]);
            }
        }
    }
    Ok(output)
}
