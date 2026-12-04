use super::{atomic, Control};
use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::io::{BufWriter, Write};
use std::ops::Range;
use std::path::Path;

pub(super) const FRAMES: &str = "SpriteFrames.tres";
pub(super) const SCENE: &str = "AnimatedSprite2D.tscn";

pub(super) struct Animation<'a> {
    pub name: &'a str,
    pub fps: u32,
    pub looped: bool,
    pub indices: Range<u32>,
}

pub(super) fn write(
    target: &Path,
    animations: &[Animation<'_>],
    used: &BTreeSet<u32>,
    height: u32,
    control: &Control,
) -> Result<()> {
    let first = animations.first().context("Thiếu chuyển động Godot")?;
    atomic(&target.join(FRAMES), control, |file| {
        let mut file = BufWriter::new(file);
        writeln!(
            file,
            "[gd_resource type=\"SpriteFrames\" load_steps={} format=3]\n",
            used.len() + 1
        )?;
        for &index in used {
            control.check()?;
            writeln!(
                file,
                "[ext_resource type=\"Texture2D\" path=\"Animations/frame-{index:05}.png\" id=\"{}\"]",
                index + 1
            )?;
        }
        writeln!(file, "\n[resource]")?;
        for (number, animation) in animations.iter().enumerate() {
            let start = if number == 0 { "animations = [{" } else { "{" };
            writeln!(file, "{start}\n\"frames\": [")?;
            for index in animation.indices.clone() {
                control.check()?;
                let comma = if index + 1 < animation.indices.end {
                    ","
                } else {
                    ""
                };
                writeln!(
                    file,
                    "{{\"duration\": 1.0, \"texture\": ExtResource(\"{}\")}}{comma}",
                    index + 1
                )?;
            }
            let name = serde_json::to_string(animation.name)?;
            let end = if number + 1 == animations.len() {
                "}]"
            } else {
                "},"
            };
            writeln!(
                file,
                "],\n\"loop\": {},\n\"name\": &{name},\n\"speed\": {}.0\n{end}",
                animation.looped, animation.fps
            )?;
        }
        file.flush()?;
        Ok(())
    })?;
    atomic(&target.join(SCENE), control, |file| {
        let name = serde_json::to_string(first.name)?;
        writeln!(
            file,
            "[gd_scene load_steps=2 format=3]\n\n[ext_resource type=\"SpriteFrames\" path=\"{FRAMES}\" id=\"1\"]\n\n[node name=\"AnimatedSprite2D\" type=\"AnimatedSprite2D\"]\nsprite_frames = ExtResource(\"1\")\nanimation = &{name}\noffset = Vector2(0, {})",
            -f64::from(height) / 2.0
        )?;
        Ok(())
    })?;
    Ok(())
}
