use anyhow::{ensure, Context, Result};
use image::{Rgba, RgbaImage};

const HEADER_SIZE: usize = 32;
const MAX_SPR_SIDE: u32 = 8192;

pub fn summary(head: &[u8]) -> Option<String> {
    if head.len() < HEADER_SIZE || !head.starts_with(b"SPR\0") {
        return None;
    }
    let w = u16::from_le_bytes([head[4], head[5]]);
    let h = u16::from_le_bytes([head[6], head[7]]);
    let frames = usize::from(u16::from_le_bytes([head[12], head[13]]));
    let directions = usize::from(u16::from_le_bytes([head[16], head[17]]));
    if frames == 0 {
        return None;
    }
    let (cols, rows) = if frames == 1 {
        (1, 1)
    } else if directions > 1 && frames.is_multiple_of(directions) {
        (frames / directions, directions)
    } else {
        let cols = frames.min(8);
        (cols, frames.div_ceil(cols))
    };
    Some(format!(
        "Kingsoft SPR ({frames} khung, {directions} hướng, lưới {cols}×{rows}, ô {w}×{h})"
    ))
}

pub fn decode(data: &[u8]) -> Result<RgbaImage> {
    ensure!(
        data.len() >= HEADER_SIZE && data.starts_with(b"SPR\0"),
        "Không phải tệp Kingsoft SPR hợp lệ"
    );
    let canvas_w = u32::from(u16::from_le_bytes([data[4], data[5]]));
    let canvas_h = u32::from(u16::from_le_bytes([data[6], data[7]]));
    let frames = usize::from(u16::from_le_bytes([data[12], data[13]]));
    let colors = usize::from(u16::from_le_bytes([data[14], data[15]]));
    let directions = usize::from(u16::from_le_bytes([data[16], data[17]]));

    ensure!(frames > 0, "Tệp SPR không có khung hình nào");
    ensure!(
        (1..=256).contains(&colors),
        "Bảng màu SPR không hợp lệ ({colors} màu)"
    );

    let palette_end = HEADER_SIZE + colors * 3;
    let table_len = frames
        .checked_mul(8)
        .context("Bảng chỉ mục khung hình SPR tràn số")?;
    let frame_data_start = palette_end
        .checked_add(table_len)
        .context("Kích thước tiêu đề SPR tràn số")?;
    ensure!(
        frame_data_start <= data.len(),
        "Tệp SPR bị cắt ngắn ở bảng màu hoặc bảng chỉ mục"
    );

    let palette = &data[HEADER_SIZE..palette_end];
    let table = &data[palette_end..frame_data_start];

    let (cell_w, cell_h) = if canvas_w > 0 && canvas_h > 0 {
        (canvas_w, canvas_h)
    } else {
        let first = frame_slice(data, table, frame_data_start, 0)?;
        ensure!(first.len() >= 8, "Khung hình đầu tiên của SPR bị cắt ngắn");
        let fw = u32::from(u16::from_le_bytes([first[0], first[1]]));
        let fh = u32::from(u16::from_le_bytes([first[2], first[3]]));
        (fw, fh)
    };
    ensure!(
        cell_w > 0 && cell_h > 0 && cell_w <= MAX_SPR_SIDE && cell_h <= MAX_SPR_SIDE,
        "Kích thước khung hình SPR không hợp lệ ({cell_w}x{cell_h})"
    );

    let (mut cols, mut rows) = if frames == 1 {
        (1usize, 1usize)
    } else if directions > 1 && frames.is_multiple_of(directions) {
        (frames / directions, directions)
    } else {
        let cols = frames.min(8);
        (cols, frames.div_ceil(cols))
    };

    let sheet_w = (cols as u32).saturating_mul(cell_w);
    let sheet_h = (rows as u32).saturating_mul(cell_h);
    let render_count = if sheet_w > MAX_SPR_SIDE || sheet_h > MAX_SPR_SIDE {
        cols = 1;
        rows = 1;
        1
    } else {
        frames
    };

    let mut image = RgbaImage::from_pixel(
        (cols as u32) * cell_w,
        (rows as u32) * cell_h,
        Rgba([0, 0, 0, 0]),
    );

    for index in 0..render_count {
        let frame = frame_slice(data, table, frame_data_start, index)?;
        if frame.len() < 8 {
            continue;
        }
        let fw = u32::from(u16::from_le_bytes([frame[0], frame[1]]));
        let fh = u32::from(u16::from_le_bytes([frame[2], frame[3]]));
        let ox = i32::from(i16::from_le_bytes([frame[4], frame[5]]));
        let oy = i32::from(i16::from_le_bytes([frame[6], frame[7]]));
        if fw == 0 || fh == 0 {
            continue;
        }

        let cell_x = ((index % cols) as u32) * cell_w;
        let cell_y = ((index / cols) as u32) * cell_h;

        let mut pos = 8usize;
        let mut x = 0u32;
        let mut y = 0u32;
        while y < fh && pos + 2 <= frame.len() {
            let count = u32::from(frame[pos]);
            let alpha = frame[pos + 1];
            pos += 2;
            if alpha == 0 {
                let mut rem = count;
                while rem > 0 && y < fh {
                    let step = rem.min(fw - x);
                    x += step;
                    rem -= step;
                    if x >= fw {
                        x = 0;
                        y += 1;
                    }
                }
            } else {
                let avail = (frame.len() - pos).min(count as usize);
                for i in 0..avail {
                    if y >= fh {
                        break;
                    }
                    let color_idx = usize::from(frame[pos + i]);
                    if color_idx < colors {
                        let px = ox + x as i32;
                        let py = oy + y as i32;
                        if px >= 0 && py >= 0 && (px as u32) < cell_w && (py as u32) < cell_h {
                            let base = color_idx * 3;
                            image.put_pixel(
                                cell_x + px as u32,
                                cell_y + py as u32,
                                Rgba([palette[base], palette[base + 1], palette[base + 2], alpha]),
                            );
                        }
                    }
                    x += 1;
                    if x >= fw {
                        x = 0;
                        y += 1;
                    }
                }
                pos += avail;
            }
        }
    }

    Ok(image)
}

fn frame_slice<'a>(
    data: &'a [u8],
    table: &[u8],
    frame_data_start: usize,
    index: usize,
) -> Result<&'a [u8]> {
    let entry = &table[index * 8..index * 8 + 8];
    let offset = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) as usize;
    let length = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]) as usize;
    let start = frame_data_start
        .checked_add(offset)
        .context("Độ lệch khung hình SPR tràn số")?;
    let end = start
        .checked_add(length)
        .context("Kích thước khung hình SPR tràn số")?;
    ensure!(end <= data.len(), "Dữ liệu khung hình SPR vượt cuối tệp");
    Ok(&data[start..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_spr(
        width: u16,
        height: u16,
        directions: u16,
        palette: &[[u8; 3]],
        frames: &[Vec<u8>],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"SPR\0");
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.extend_from_slice(&0i16.to_le_bytes()); // center x
        out.extend_from_slice(&0i16.to_le_bytes()); // center y
        out.extend_from_slice(&(frames.len() as u16).to_le_bytes());
        out.extend_from_slice(&(palette.len() as u16).to_le_bytes());
        out.extend_from_slice(&directions.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // interval
        out.extend_from_slice(&[0u8; 12]); // reserved

        for rgb in palette {
            out.extend_from_slice(rgb);
        }

        let mut offset = 0u32;
        for frame in frames {
            out.extend_from_slice(&offset.to_le_bytes());
            out.extend_from_slice(&(frame.len() as u32).to_le_bytes());
            offset += frame.len() as u32;
        }
        for frame in frames {
            out.extend_from_slice(frame);
        }
        out
    }

    fn build_frame(w: u16, h: u16, ox: i16, oy: i16, rle: &[u8]) -> Vec<u8> {
        let mut f = Vec::new();
        f.extend_from_slice(&w.to_le_bytes());
        f.extend_from_slice(&h.to_le_bytes());
        f.extend_from_slice(&ox.to_le_bytes());
        f.extend_from_slice(&oy.to_le_bytes());
        f.extend_from_slice(rle);
        f
    }

    #[test]
    fn decodes_single_frame_spr_with_transparency_and_alpha() -> Result<()> {
        let palette = [[255, 0, 0], [0, 255, 0]];
        // 2x2 frame: (0,0)=transparent, (1,0)=red opaque, (0,1)=green alpha 128, (1,1)=transparent
        let frame = build_frame(2, 2, 0, 0, &[1, 0, 1, 255, 0, 1, 128, 1, 1, 0]);
        let spr = build_spr(2, 2, 1, &palette, &[frame]);
        let img = decode(&spr)?;
        assert_eq!(img.dimensions(), (2, 2));
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 0, 0]);
        assert_eq!(img.get_pixel(1, 0).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(0, 1).0, [0, 255, 0, 128]);
        assert_eq!(img.get_pixel(1, 1).0, [0, 0, 0, 0]);
        Ok(())
    }

    #[test]
    fn decodes_directional_spr_into_grid_sheet() -> Result<()> {
        let palette = [[10, 20, 30], [40, 50, 60]];
        let f0 = build_frame(1, 1, 0, 0, &[1, 255, 0]);
        let f1 = build_frame(1, 1, 0, 0, &[1, 255, 1]);
        let f2 = build_frame(1, 1, 0, 0, &[1, 255, 1]);
        let f3 = build_frame(1, 1, 0, 0, &[1, 255, 0]);
        let spr = build_spr(1, 1, 2, &palette, &[f0, f1, f2, f3]);
        let img = decode(&spr)?;
        assert_eq!(img.dimensions(), (2, 2));
        assert_eq!(img.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(img.get_pixel(1, 0).0, [40, 50, 60, 255]);
        assert_eq!(img.get_pixel(0, 1).0, [40, 50, 60, 255]);
        assert_eq!(img.get_pixel(1, 1).0, [10, 20, 30, 255]);
        Ok(())
    }

    #[test]
    fn rejects_invalid_or_truncated_spr() {
        assert!(decode(b"NOT_SPR").is_err());
        let spr = build_spr(2, 2, 1, &[[1, 2, 3]], &[]);
        assert!(decode(&spr).is_err());
    }
}
