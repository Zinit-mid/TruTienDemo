# Dùng sprite trong Bevy 0.19

Chép `sheet.png` vào `assets/gas/sheet.png` và `sprite_pack.rs` vào `src/sprite_pack.rs` trong dự án Bevy 0.19.1. Chọn động tác theo tên trong `bevy-sprites.json`. Với dự án mới, thêm `bevy = "=0.19.1"` vào mục `[dependencies]` của `Cargo.toml` và dùng ví dụ sau làm `src/main.rs`.

```rust
mod sprite_pack;

use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(ImagePlugin::default_nearest()))
        .add_systems(Startup, setup)
        .add_systems(Update, sprite_pack::animate)
        .run();
}

fn setup(mut commands: Commands, assets: Res<AssetServer>) {
    commands.spawn(Camera2d);
    if let Some(playback) = sprite_pack::Playback::new(sprite_pack::CLIPS[0].name) {
        let (sprite, anchor) = playback.sprite(assets.load("gas/sheet.png"));
        commands.spawn((sprite, anchor, playback));
    }
}
```

Ảnh giữ nguyên kích thước, màu và alpha. Mỗi động tác giữ FPS, thứ tự khung và chế độ lặp hoặc dừng ở khung cuối. Gốc sprite nằm giữa cạnh dưới.
