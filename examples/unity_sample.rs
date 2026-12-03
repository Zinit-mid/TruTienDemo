#[path = "../tests/fixture/rig.rs"]
mod rig;
#[path = "../tests/fixture/unity.rs"]
mod unity;

fn main() -> anyhow::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "Mau-Unity.bundle".into());
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(48, 48, |x, y| {
        let colors = [
            [245, 74, 83, 255],
            [46, 183, 135, 255],
            [69, 126, 231, 255],
            [248, 202, 96, 128],
        ];
        image::Rgba(colors[(x / 24 + y / 24 * 2) as usize])
    })
    .write_to(&mut png, image::ImageFormat::Png)?;
    std::fs::write(
        output,
        unity::pack(
            7,
            "2022.3.20f1",
            0x203,
            &[
                ("Anh/Bang-Mau.png", png.get_ref(), 0),
                ("Mo-Hinh/Mau-Chuyen-Dong.glb", &rig::glb(true), 0),
            ],
        ),
    )?;
    Ok(())
}
