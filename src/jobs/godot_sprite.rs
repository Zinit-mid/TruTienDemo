use super::{atomic, Control};
use crate::media::Frame;
use anyhow::Result;
use std::io::{BufWriter, Write};
use std::path::Path;

pub(super) const FRAMES: &str = "SpriteFrames.tres";
pub(super) const SCENE: &str = "AnimatedSprite2D.tscn";

pub(super) fn write(
    target: &Path,
    name: &str,
    fps: u32,
    looped: bool,
    frames: &[Frame],
    control: &Control,
) -> Result<()> {
    let name = serde_json::to_string(name)?;
    atomic(&target.join(FRAMES), control, |file| {
        let mut file = BufWriter::new(file);
        writeln!(
            file,
            "[gd_resource type=\"SpriteFrames\" load_steps={} format=3]\n",
            frames.len() + 1
        )?;
        for index in 0..frames.len() {
            control.check()?;
            writeln!(
                file,
                "[ext_resource type=\"Texture2D\" path=\"Animations/frame-{index:05}.png\" id=\"{}\"]",
                index + 1
            )?;
        }
        writeln!(file, "\n[resource]\nanimations = [{{\n\"frames\": [")?;
        for index in 0..frames.len() {
            control.check()?;
            let comma = if index + 1 < frames.len() { "," } else { "" };
            writeln!(
                file,
                "{{\"duration\": 1.0, \"texture\": ExtResource(\"{}\")}}{comma}",
                index + 1
            )?;
        }
        writeln!(
            file,
            "],\n\"loop\": {looped},\n\"name\": &{name},\n\"speed\": {fps}.0\n}}]"
        )?;
        file.flush()?;
        Ok(())
    })?;
    atomic(&target.join(SCENE), control, |file| {
        writeln!(
            file,
            "[gd_scene load_steps=2 format=3]\n\n[ext_resource type=\"SpriteFrames\" path=\"{FRAMES}\" id=\"1\"]\n\n[node name=\"AnimatedSprite2D\" type=\"AnimatedSprite2D\"]\nsprite_frames = ExtResource(\"1\")\nanimation = &{name}\noffset = Vector2(0, {})",
            -f64::from(frames[0].height) / 2.0
        )?;
        Ok(())
    })?;
    Ok(())
}
