#[path = "../tests/fixture/ctex.rs"]
mod ctex;
#[path = "../tests/fixture/pck.rs"]
mod pck;
#[path = "../tests/fixture/rig.rs"]
mod rig;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "Mau-Godot.pck".into());
    let mut colors = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(48, 48, |x, y| {
        let palette = [
            [242, 53, 63, 255],
            [42, 208, 103, 255],
            [52, 112, 234, 255],
            [244, 199, 49, 255],
        ];
        image::Rgba(palette[((x / 24) + (y / 24) * 2) as usize])
    })
    .write_to(&mut colors, image::ImageFormat::Png)?;
    std::fs::write(
        output,
        pck::pack(
            4,
            2,
            &[
                ("Mau/Mau-Chuyen-Dong.glb", &rig::glb(true), 0),
                ("Mau/Bang-Mau.png", colors.get_ref(), 0),
                (
                    "Mau/Texture-Tu-Godot.ctex",
                    &ctex::wrap(1, 5, 48, 48, &[colors.get_ref()]),
                    0,
                ),
            ],
        ),
    )?;
    Ok(())
}
