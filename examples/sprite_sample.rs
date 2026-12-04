use anyhow::{Context, Result};
use image::{Rgba, RgbaImage};
use std::path::PathBuf;

fn main() -> Result<()> {
    let target = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .context("Chỉ định đường dẫn PNG mẫu")?;
    let poses = [0, 1, 2, 1];
    let sheet = RgbaImage::from_fn(128, 64, |x, y| {
        let frame = (x / 32) as usize;
        let x = (x % 32) as i32;
        let row = y / 32;
        let y = (y % 32) as i32;
        let bob = poses[frame];
        let head = (8..24).contains(&x) && (5 + bob..17 + bob).contains(&y);
        let visor = (10..22).contains(&x) && (9 + bob..13 + bob).contains(&y);
        let body = (10..22).contains(&x) && (17 + bob..24).contains(&y);
        let foot = if row == 0 { 0 } else { [0, 3, 0, -3][frame] };
        let feet = (24..29).contains(&y)
            && ((9 + foot..14 + foot).contains(&x) || (18 - foot..23 - foot).contains(&x));
        if visor {
            Rgba([32, 61, 83, 255])
        } else if head {
            Rgba([103, 231, 183, 255])
        } else if body || feet {
            Rgba([74, 140, 195, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    });
    sheet.save(target)?;
    Ok(())
}
