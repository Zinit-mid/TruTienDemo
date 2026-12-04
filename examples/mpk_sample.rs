#[path = "../tests/fixture/messiah_mesh.rs"]
mod messiah_mesh;
#[path = "../tests/fixture/messiah_texture.rs"]
mod messiah_texture;
#[path = "../tests/fixture/mpk.rs"]
mod mpk;

fn main() -> anyhow::Result<()> {
    let folder = std::env::args_os().nth(1).unwrap_or_else(|| ".".into());
    let folder = std::path::Path::new(&folder);
    std::fs::create_dir_all(folder)?;
    let mut png = std::io::Cursor::new(Vec::new());
    let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([32, 128, 210, 255]));
    game_asset_studio::media::Format::Png.encode(image, &mut png)?;
    let png = mpk::zzz4(&png.into_inner());
    let texture = messiah_texture::pack(
        18,
        5,
        3,
        &[messiah_texture::Mip {
            width: 5,
            height: 3,
            pixels: &messiah_texture::BC1_BLOCKS,
            encrypted: false,
        }],
    );
    let texture = messiah_texture::zstd(&texture);
    let mesh = mpk::zzz4(&messiah_mesh::pack(
        true,
        [0, 1, 2, 3, 4, 5],
        48,
        Some(&messiah_mesh::TANGENT_FRAMES),
    ));
    let mut archive = png.clone();
    archive.extend(&texture);
    let mesh_offset = archive.len() as u32;
    archive.extend(&mesh);
    std::fs::write(folder.join("Mau-Messiah.mpk"), archive)?;
    let data = b"Mau du lieu tu tao";
    std::fs::write(folder.join("Mau-Messiah1.mpk"), data)?;
    std::fs::write(
        folder.join("Mau-Messiah.mpkinfo"),
        mpk::index(
            &[
                (0x8091aabb00112233, 0, png.len() as u32, 0),
                (0x123456, 0, data.len() as u32, 2),
                (0x887766, png.len() as u32, texture.len() as u32, 0),
                (0x445566, mesh_offset, mesh.len() as u32, 0),
            ],
            false,
        ),
    )?;
    Ok(())
}
