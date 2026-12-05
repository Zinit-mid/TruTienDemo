use super::{atomic, sprite_animations, write_json, write_png, Asset, Grid, GridPadding, Run};
use crate::media::{self, NamedSpriteClip};
use anyhow::Result;
use serde_json::json;
use std::{io::Write, path::Path};

const PLAYER: &str = include_str!("bevy_sprite_player.rs");
const GUIDE: &str = include_str!("bevy_sprite_guide.md");

pub(super) fn write(
    target: &Path,
    asset: &Asset,
    grid: Grid,
    padding: GridPadding,
    clips: &[NamedSpriteClip],
    run: &mut Run<impl FnMut(super::Progress)>,
) -> Result<()> {
    run.control.check()?;
    let image = media::decode(asset)?;
    let dimensions = [image.width(), image.height()];
    let frames = grid.frames_with_padding(dimensions[0], dimensions[1], padding)?;
    let animations = sprite_animations(clips, frames.len() as u32, run.control)?;
    let rectangles: Vec<_> = frames
        .iter()
        .map(|frame| {
            [
                frame.x,
                frame.y,
                frame.x + frame.width,
                frame.y + frame.height,
            ]
        })
        .collect();

    run.progress.total = Some(1);
    let (sha256, bytes) = write_png(&target.join("sheet.png"), image, run.control)?;
    atomic(&target.join("sprite_pack.rs"), run.control, None, |file| {
        file.write_all(PLAYER.as_bytes())?;
        writeln!(file, "\nconst RECTANGLES: &[[u32; 4]] = &[")?;
        for rectangle in &rectangles {
            run.control.check()?;
            writeln!(file, "    {rectangle:?},")?;
        }
        writeln!(file, "];\n\npub const CLIPS: &[Clip] = &[")?;
        for animation in &animations {
            run.control.check()?;
            writeln!(
                file,
                "    Clip {{ name: {:?}, fps: {}, looped: {}, frames: &{:?} }},",
                animation.name, animation.fps, animation.looped, animation.indices
            )?;
        }
        writeln!(file, "];")?;
        Ok(())
    })?;
    atomic(&target.join("README.md"), run.control, None, |file| {
        file.write_all(GUIDE.as_bytes())?;
        Ok(())
    })?;
    write_json(
        &target.join("bevy-sprites.json"),
        &json!({
            "schema_version": 1,
            "sheet": {"path": "sheet.png", "size": dimensions, "sha256": sha256},
            "rust_module": "sprite_pack.rs",
            "pivot": "bottom_center",
            "rectangles_xyxy": rectangles,
            "clips": animations,
        }),
        run.control,
    )?;
    run.progress.done = 1;
    run.progress.bytes = bytes;
    run.record(format!("Đã xuất {} chuyển động Bevy", animations.len()));
    Ok(())
}
