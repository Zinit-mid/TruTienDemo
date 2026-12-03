use image::RgbaImage;

#[derive(Clone, Copy)]
pub(super) enum BlockFormat {
    Bc1,
    Bc2,
    Bc3,
    Bc4,
    Bc5,
    Bc7,
}

impl BlockFormat {
    fn bytes(self) -> usize {
        match self {
            Self::Bc1 | Self::Bc4 => 8,
            _ => 16,
        }
    }

    pub(super) fn length(self, width: u32, height: u32) -> usize {
        width.div_ceil(4) as usize * height.div_ceil(4) as usize * self.bytes()
    }

    pub(super) fn decode(self, data: &[u8], image: &mut RgbaImage) {
        let (width, height) = image.dimensions();
        let blocks_per_row = width.div_ceil(4) as usize;
        let mut block = [0; 64];
        for (index, encoded) in data.chunks_exact(self.bytes()).enumerate() {
            let channels = match self {
                Self::Bc1 => {
                    bcdec_rs::bc1(encoded, &mut block, 16);
                    4
                }
                Self::Bc2 => {
                    bcdec_rs::bc2(encoded, &mut block, 16);
                    4
                }
                Self::Bc3 => {
                    bcdec_rs::bc3(encoded, &mut block, 16);
                    4
                }
                Self::Bc4 => {
                    bcdec_rs::bc4(encoded, &mut block, 4, false);
                    1
                }
                Self::Bc5 => {
                    bcdec_rs::bc5(encoded, &mut block, 8, false);
                    2
                }
                Self::Bc7 => {
                    bcdec_rs::bc7(encoded, &mut block, 16);
                    4
                }
            };
            let x = (index % blocks_per_row) as u32 * 4;
            let y = (index / blocks_per_row) as u32 * 4;
            for row in 0..(height - y).min(4) {
                for col in 0..(width - x).min(4) {
                    let p = (row * 4 + col) as usize * channels;
                    let color = match channels {
                        1 => [block[p], 0, 0, 255],
                        2 => [block[p], block[p + 1], 0, 255],
                        _ => [block[p], block[p + 1], block[p + 2], block[p + 3]],
                    };
                    image.put_pixel(x + col, y + row, image::Rgba(color));
                }
            }
        }
    }
}
