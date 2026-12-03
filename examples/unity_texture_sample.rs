#[path = "../tests/fixture/serialized.rs"]
mod serialized;
#[path = "../tests/fixture/unity.rs"]
mod unity;
#[path = "../tests/fixture/unity_texture.rs"]
mod unity_texture;

fn main() -> anyhow::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "Mau-Unity-Texture.bundle".into());
    let colors = [
        [68, 115, 232, 255],
        [252, 193, 80, 128],
        [240, 80, 91, 255],
        [39, 185, 126, 255],
    ];
    let pixels = (0..48 * 48)
        .flat_map(|i| colors[(i / 48 / 24) * 2 + (i % 48 / 24)])
        .collect::<Vec<_>>();
    let inline = unity_texture::pack(
        true,
        unity_texture::Texture {
            width: 48,
            height: 48,
            format: 4,
            mips: 1,
            wrap_uv: [1, 1],
            pixels: &pixels,
            stream: None,
        },
    );
    let streamed = unity_texture::pack(
        true,
        unity_texture::Texture {
            width: 48,
            height: 48,
            format: 4,
            mips: 1,
            wrap_uv: [1, 1],
            pixels: &[],
            stream: Some(("archive:/CAB-Mau/CAB-Mau.resS", 8, pixels.len() as u32)),
        },
    );
    let mut resource = b"RESOURCE".to_vec();
    resource.extend(pixels);
    let cab = serialized::pack(
        22,
        false,
        false,
        &[(28, 206, &inline), (28, 207, &streamed)],
    );
    std::fs::write(
        output,
        unity::pack(
            7,
            "2022.3.20f1",
            0x203,
            &[("CAB-Mau", &cab, 4), ("CAB-Mau.resS", &resource, 0)],
        ),
    )?;
    Ok(())
}
