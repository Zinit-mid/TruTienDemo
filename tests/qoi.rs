use anyhow::Result;
use game_asset_studio::{
    catalog::{self, Group},
    jobs::{self, Control, Job},
    media::{self, Format},
    source,
};
use std::{fs, io::Write};
use zip::{write::SimpleFileOptions, ZipWriter};

#[test]
fn qoi_inside_zip_is_recognized_and_exports_png() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut data = b"qoif".to_vec();
    data.extend(2u32.to_be_bytes());
    data.extend(1u32.to_be_bytes());
    data.extend([4, 0, 0xff, 10, 20, 30, 128, 0xc0]);
    data.extend(b"\0\0\0\0\0\0\0\x01");
    let path = temp.path().join("fixture.zip");
    let mut zip = ZipWriter::new(fs::File::create(&path)?);
    zip.start_file("texture.dat", SimpleFileOptions::default())?;
    zip.write_all(&data)?;
    zip.finish()?;
    let db = catalog::database(&temp.path().join("library.sqlite3"))?;
    jobs::execute(
        &db,
        &Job::Scan { roots: vec![path] },
        &Control::default(),
        |_| {},
    )?;
    let asset = catalog::assets(&db)?
        .into_iter()
        .find(|asset| asset.name == "texture.dat")
        .unwrap();
    assert_eq!((asset.group, asset.format.as_str()), (Group::Image, "QOI"));
    let image = media::decode(&asset)?;
    assert_eq!(image.dimensions(), (2, 1));
    assert_eq!(image.as_raw(), &[10, 20, 30, 128, 10, 20, 30, 128]);
    let target = jobs::output_dir(temp.path())?;
    jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![asset.clone()],
            format: Format::Png,
        },
        &Control::default(),
        |_| {},
    )?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(target.join("manifest.json"))?)?;
    let entry = manifest["assets"][0]["path"].as_str().unwrap();
    assert_eq!(image::open(target.join(entry))?.into_rgba8(), image);
    assert_eq!(source::bytes(&asset, 1024)?, data);
    Ok(())
}
