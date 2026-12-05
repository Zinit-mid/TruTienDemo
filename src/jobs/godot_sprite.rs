use super::{atomic, Control};
use crate::media::Frame;
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufWriter, Write};
use std::path::Path;

pub(super) const FRAMES: &str = "SpriteFrames.tres";
pub(super) const SCENE: &str = "AnimatedSprite2D.tscn";
pub(super) const ATLAS: &str = "SpriteAtlas.png";

pub(super) enum FrameTextures<'a> {
    Files(&'a BTreeSet<u32>),
    Atlas(&'a BTreeMap<u32, Frame>),
}

impl FrameTextures<'_> {
    fn write(&self, file: &mut impl Write, control: &Control) -> Result<&'static str> {
        let count = match self {
            Self::Files(indices) => indices.len() + 1,
            Self::Atlas(regions) => regions.len() + 2,
        };
        writeln!(
            file,
            "[gd_resource type=\"SpriteFrames\" load_steps={count} format=3]\n"
        )?;
        match self {
            Self::Files(indices) => {
                for &index in *indices {
                    control.check()?;
                    writeln!(
                        file,
                        "[ext_resource type=\"Texture2D\" path=\"Animations/frame-{index:05}.png\" id=\"{}\"]",
                        index + 1
                    )?;
                }
                Ok("ExtResource")
            }
            Self::Atlas(regions) => {
                writeln!(
                    file,
                    "[ext_resource type=\"Texture2D\" path=\"{ATLAS}\" id=\"atlas\"]"
                )?;
                for (&index, region) in *regions {
                    control.check()?;
                    writeln!(
                        file,
                        "\n[sub_resource type=\"AtlasTexture\" id=\"{}\"]\natlas = ExtResource(\"atlas\")\nregion = Rect2({}, {}, {}, {})\nfilter_clip = true",
                        index + 1, region.x, region.y, region.width, region.height
                    )?;
                }
                Ok("SubResource")
            }
        }
    }
}

pub(super) struct Animation<'a> {
    pub name: &'a str,
    pub fps: u32,
    pub looped: bool,
    pub indices: Vec<u32>,
}

pub(super) fn write(
    target: &Path,
    animations: &[Animation<'_>],
    textures: FrameTextures<'_>,
    height: u32,
    control: &Control,
) -> Result<()> {
    let first = animations.first().context("Thiếu chuyển động Godot")?;
    atomic(&target.join(FRAMES), control, |file| {
        let mut file = BufWriter::new(file);
        let reference = textures.write(&mut file, control)?;
        writeln!(file, "\n[resource]")?;
        for (number, animation) in animations.iter().enumerate() {
            let start = if number == 0 { "animations = [{" } else { "{" };
            writeln!(file, "{start}\n\"frames\": [")?;
            for (step, index) in animation.indices.iter().enumerate() {
                control.check()?;
                let comma = if step + 1 < animation.indices.len() {
                    ","
                } else {
                    ""
                };
                writeln!(
                    file,
                    "{{\"duration\": 1.0, \"texture\": {reference}(\"{}\")}}{comma}",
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
