use bevy::{prelude::*, sprite::Anchor};
use std::time::Duration;

pub struct Clip {
    pub name: &'static str,
    pub fps: u32,
    pub looped: bool,
    pub frames: &'static [u32],
}

#[derive(Component)]
pub struct Playback {
    clip: &'static Clip,
    elapsed: Duration,
}

impl Playback {
    pub fn new(name: &str) -> Option<Self> {
        let clip = CLIPS.iter().find(|clip| clip.name == name)?;
        Some(Self {
            clip,
            elapsed: Duration::ZERO,
        })
    }

    pub fn sprite(&self, image: Handle<Image>) -> (Sprite, Anchor) {
        let sprite = Sprite {
            image,
            rect: Some(self.rectangle()),
            ..Default::default()
        };
        (sprite, Anchor::BOTTOM_CENTER)
    }

    pub fn advance(&mut self, elapsed: Duration, sprite: &mut Sprite) {
        self.elapsed = self.elapsed.saturating_add(elapsed);
        sprite.rect = Some(self.rectangle());
    }

    fn rectangle(&self) -> Rect {
        let step = self.elapsed.as_nanos() * u128::from(self.clip.fps) / 1_000_000_000;
        let count = self.clip.frames.len() as u128;
        let index = if self.clip.looped {
            step % count
        } else {
            step.min(count - 1)
        };
        let [left, top, right, bottom] = RECTANGLES[self.clip.frames[index as usize] as usize];
        Rect::new(left as f32, top as f32, right as f32, bottom as f32)
    }
}

pub fn animate(time: Res<Time>, mut sprites: Query<(&mut Playback, &mut Sprite)>) {
    for (mut playback, mut sprite) in &mut sprites {
        playback.advance(time.delta(), &mut sprite);
    }
}
