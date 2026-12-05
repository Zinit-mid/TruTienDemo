use anyhow::{Context, Result};
use image::{imageops, Rgba, RgbaImage};
use serde_json::json;
use std::{fs, path::PathBuf};

fn main() -> Result<()> {
    let directory = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .context("Chỉ định thư mục ghi atlas mẫu")?;
    let pose = |visor| {
        RgbaImage::from_fn(10, 13, |x, y| {
            if y == visor && (2..8).contains(&x) {
                Rgba([32, 61, 83, 255])
            } else if y < 9 || (2..8).contains(&x) {
                Rgba([103, 231, 183, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        })
    };
    let mut atlas = RgbaImage::new(24, 13);
    imageops::replace(&mut atlas, &pose(3), 0, 0);
    imageops::replace(&mut atlas, &imageops::rotate90(&pose(5)), 11, 0);
    atlas.save(directory.join("Mau-Atlas.png"))?;
    let data = json!({
        "frames": [
            {"filename":"robot-01", "frame":{"x":0,"y":0,"w":10,"h":13}, "trimmed":true,
                "spriteSourceSize":{"x":3,"y":2,"w":10,"h":13}, "sourceSize":{"w":16,"h":18}},
            {"filename":"robot-02", "frame":{"x":11,"y":0,"w":13,"h":10}, "rotated":true, "trimmed":true,
                "spriteSourceSize":{"x":3,"y":3,"w":10,"h":13}, "sourceSize":{"w":16,"h":18},
                "vertices":[[3,3],[13,3],[13,12],[11,12],[11,16],[5,16],[5,12],[3,12]],
                "verticesUV":[[24,0],[24,10],[15,10],[15,8],[11,8],[11,2],[15,2],[15,0]],
                "triangles":[[0,1,2],[0,2,7],[6,3,4],[6,4,5]]}
        ],
        "meta": {"image":"Mau-Atlas.png", "size":{"w":24,"h":13}}
    });
    fs::write(
        directory.join("Mau-Atlas.json"),
        serde_json::to_vec_pretty(&data)?,
    )?;
    Ok(())
}
