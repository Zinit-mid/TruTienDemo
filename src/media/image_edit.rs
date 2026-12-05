use super::check_size;
use anyhow::{ensure, Context, Result};
use image::{imageops, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageEdit {
    pub trim_transparent: bool,
    pub background: Option<ColorKey>,
    pub resize: Option<[u32; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorKey {
    pub rgb: [u8; 3],
    pub tolerance: u8,
}

impl ImageEdit {
    pub fn is_empty(self) -> bool {
        !self.trim_transparent && self.background.is_none() && self.resize.is_none()
    }
}

pub(crate) struct EditedImage {
    pub pixels: RgbaImage,
    pub source_size: [u32; 2],
    pub source_rect: [u32; 4],
}

pub(crate) fn apply(
    mut image: RgbaImage,
    edit: ImageEdit,
    check: impl Fn() -> Result<()>,
) -> Result<EditedImage> {
    check()?;
    ensure!(!edit.is_empty(), "Chọn ít nhất một thao tác chỉnh ảnh");
    if let Some([width, height]) = edit.resize {
        check_size(width, height)?;
    }
    let (width, height) = image.dimensions();
    check_size(width, height)?;
    if let Some(key) = edit.background {
        clear_connected_background(&mut image, key, &check)?;
    }
    check()?;
    let rect = if edit.trim_transparent {
        let rect = alpha_bounds(&image)
            .context("Ảnh đã hoàn toàn trong suốt. Hãy điều chỉnh màu hoặc bỏ chọn cắt viền")?;
        let [x, y, width, height] = rect;
        if (width, height) != image.dimensions() {
            image = imageops::crop_imm(&image, x, y, width, height).to_image();
        }
        rect
    } else {
        [0, 0, width, height]
    };
    check()?;
    if let Some([width, height]) = edit
        .resize
        .filter(|&[width, height]| (width, height) != image.dimensions())
    {
        image = imageops::resize(&image, width, height, imageops::FilterType::Nearest);
    }
    check()?;
    Ok(EditedImage {
        pixels: image,
        source_size: [width, height],
        source_rect: rect,
    })
}

pub(crate) fn alpha_bounds(image: &RgbaImage) -> Option<[u32; 4]> {
    let (mut x1, mut y1, mut x2, mut y2) = (image.width(), image.height(), 0, 0);
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel[3] > 0 {
            x1 = x1.min(x);
            y1 = y1.min(y);
            x2 = x2.max(x + 1);
            y2 = y2.max(y + 1);
        }
    }
    (x1 < x2).then(|| [x1, y1, x2 - x1, y2 - y1])
}

fn clear_connected_background(
    image: &mut RgbaImage,
    key: ColorKey,
    check: &impl Fn() -> Result<()>,
) -> Result<()> {
    let (width, height) = (image.width(), image.height());
    let pixels = image.as_flat_samples_mut().samples.as_chunks_mut::<4>().0;
    let mut queue = VecDeque::new();
    let mut visited = vec![false; pixels.len()];
    let enqueue =
        |index: u32, pixels: &mut [[u8; 4]], visited: &mut [bool], queue: &mut VecDeque<u32>| {
            let offset = index as usize;
            if visited[offset] {
                return;
            }
            visited[offset] = true;
            let pixel = &mut pixels[offset];
            if pixel[3] == 0
                || pixel[..3]
                    .iter()
                    .zip(key.rgb)
                    .all(|(&channel, target)| channel.abs_diff(target) <= key.tolerance)
            {
                if pixel[3] != 0 {
                    *pixel = [0; 4];
                }
                queue.push_back(index);
            }
        };
    for x in 0..width {
        enqueue(x, pixels, &mut visited, &mut queue);
        enqueue((height - 1) * width + x, pixels, &mut visited, &mut queue);
    }
    for y in 0..height {
        enqueue(y * width, pixels, &mut visited, &mut queue);
        enqueue(y * width + width - 1, pixels, &mut visited, &mut queue);
    }
    let mut processed = 0u32;
    while let Some(index) = queue.pop_front() {
        if processed.is_multiple_of(4096) {
            check()?;
        }
        processed += 1;
        let x = index % width;
        let y = index / width;
        if x > 0 {
            enqueue(index - 1, pixels, &mut visited, &mut queue);
        }
        if x + 1 < width {
            enqueue(index + 1, pixels, &mut visited, &mut queue);
        }
        if y > 0 {
            enqueue(index - width, pixels, &mut visited, &mut queue);
        }
        if y + 1 < height {
            enqueue(index + width, pixels, &mut visited, &mut queue);
        }
    }
    Ok(())
}
