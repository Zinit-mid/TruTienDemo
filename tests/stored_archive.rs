use anyhow::Result;
use game_asset_studio::{
    catalog::{self, Asset, Group},
    jobs::{self, Control, Job, Summary},
    media::{self, Format},
    source,
};
use std::{fs, path::Path};

fn scan(db: &rusqlite::Connection, path: &Path, game: bool) -> Result<(Vec<Asset>, Summary)> {
    let roots = vec![path.to_owned()];
    let job = if game {
        Job::ScanGame { roots }
    } else {
        Job::Scan { roots }
    };
    let summary = jobs::execute(db, &job, &Control::default(), |_| {})?;
    Ok((catalog::assets(db)?, summary))
}

#[test]
fn quake_pak_validates_directory_and_exports_only_real_entries() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("fixture-game");
    fs::create_dir(&root)?;
    let path = root.join("fixture.pak");
    let content = b"{\"name\":\"custom fixture\"}";
    let directory = 12 + content.len() as u32;
    let records = [
        ("data/character.json", 12, content.len() as u32),
        ("../blocked.json", 12, content.len() as u32),
        ("collision.json", directory, 4),
    ];
    let mut pak = b"PACK".to_vec();
    pak.extend(directory.to_le_bytes());
    pak.extend((records.len() as u32 * 64).to_le_bytes());
    pak.extend(content);
    for (name, offset, length) in records {
        let mut field = [0; 56];
        field[..name.len()].copy_from_slice(name.as_bytes());
        pak.extend(field);
        pak.extend(offset.to_le_bytes());
        pak.extend(length.to_le_bytes());
    }
    fs::write(&path, &pak)?;
    let unrelated = root.join("unrecognized.pak");
    fs::write(&unrelated, b"completely different archive format")?;
    let db = catalog::database(&temp.path().join("library.sqlite3"))?;
    let (items, summary) = scan(&db, &root, true)?;
    assert_eq!(items.len(), 3);
    assert!(items.iter().any(|item| item.format == "QUAKE PAK"));
    let candidate = items
        .iter()
        .find(|item| item.name == "unrecognized.pak")
        .unwrap();
    assert_eq!(candidate.group, Group::Unknown);
    assert_eq!(
        source::bytes(candidate, 1024)?,
        b"completely different archive format"
    );
    let data = items
        .into_iter()
        .find(|item| item.name == "character.json")
        .unwrap();
    assert_eq!(source::bytes(&data, 1024)?, content);
    assert!(summary.log.iter().any(|line| line.contains("blocked.json")));
    assert!(summary.log.iter().any(|line| line.contains("chồng lên")));
    assert_eq!(source::detect(b"PACK", "dat").1, "QUAKE PAK");
    assert_eq!(source::detect(b"different", "pak").0, Group::Unknown);

    let target = jobs::output_dir(temp.path())?;
    jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![data],
            format: Format::Original,
        },
        &Control::default(),
        |_| {},
    )?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(target.join("manifest.json"))?)?;
    let entry = manifest["assets"][0]["path"].as_str().unwrap();
    assert_eq!(fs::read(target.join(entry))?, content);
    assert_eq!(fs::read(path)?, pak);
    Ok(())
}

struct VpkRecord<'a> {
    name: &'a str,
    part: u16,
    offset: u32,
    preload: &'a [u8],
    data: &'a [u8],
    valid_checksum: bool,
}

fn vpk(version: u32, records: &[VpkRecord<'_>], inline: &[u8]) -> Vec<u8> {
    let mut tree = b"vtf\0materials\0".to_vec();
    for record in records {
        tree.extend(record.name.as_bytes());
        tree.push(0);
        let mut hash = crc32fast::Hasher::new();
        hash.update(record.preload);
        hash.update(record.data);
        let crc = hash.finalize() ^ u32::from(!record.valid_checksum);
        tree.extend(crc.to_le_bytes());
        tree.extend((record.preload.len() as u16).to_le_bytes());
        tree.extend(record.part.to_le_bytes());
        tree.extend(record.offset.to_le_bytes());
        tree.extend((record.data.len() as u32).to_le_bytes());
        tree.extend([0xff, 0xff]);
        tree.extend(record.preload);
    }
    tree.extend([0, 0, 0]);
    let mut index = [0x34, 0x12, 0xaa, 0x55].to_vec();
    index.extend(version.to_le_bytes());
    index.extend((tree.len() as u32).to_le_bytes());
    if version == 2 {
        index.extend((inline.len() as u32).to_le_bytes());
        index.extend(0u32.to_le_bytes());
        index.extend(48u32.to_le_bytes());
        index.extend(0u32.to_le_bytes());
    }
    index.extend(tree);
    index.extend(inline);
    if version == 2 {
        index.extend([0; 48]);
    }
    index
}

fn vtf(
    version: u32,
    pixel_type: u32,
    side: u16,
    frames: u16,
    levels: u8,
    pixels: &[u8],
) -> Vec<u8> {
    let header = if version >= 3 { 96usize } else { 80 };
    let mut bytes = vec![0; header];
    bytes[..4].copy_from_slice(b"VTF\0");
    bytes[4..8].copy_from_slice(&7u32.to_le_bytes());
    bytes[8..12].copy_from_slice(&version.to_le_bytes());
    bytes[12..16].copy_from_slice(&(header as u32).to_le_bytes());
    bytes[16..18].copy_from_slice(&side.to_le_bytes());
    bytes[18..20].copy_from_slice(&side.to_le_bytes());
    bytes[24..26].copy_from_slice(&frames.to_le_bytes());
    bytes[52..56].copy_from_slice(&pixel_type.to_le_bytes());
    bytes[56] = levels;
    bytes[57..61].copy_from_slice(&u32::MAX.to_le_bytes());
    bytes[63..65].copy_from_slice(&1u16.to_le_bytes());
    if version >= 3 {
        bytes[68..72].copy_from_slice(&2u32.to_le_bytes());
        bytes[80..84].copy_from_slice(&[0x30, 0, 0, 0]);
        bytes[84..88].copy_from_slice(&(header as u32 + 3).to_le_bytes());
        bytes[88..92].copy_from_slice(&[b'C', b'R', b'C', 2]);
        bytes.extend([4, 9, 3]);
    }
    bytes.extend(pixels);
    bytes
}

#[test]
fn valve_vpk_reassembles_inline_and_split_textures_and_checks_crc() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = catalog::database(&temp.path().join("library.sqlite3"))?;
    let image = vtf(5, 12, 2, 1, 1, &[33, 22, 11, 44].repeat(4));
    let (preload, data) = image.split_at(14);
    let inline = temp.path().join("inline.vpk");
    fs::write(
        &inline,
        vpk(
            1,
            &[VpkRecord {
                name: "inline",
                part: 0x7fff,
                offset: 0,
                preload,
                data,
                valid_checksum: true,
            }],
            data,
        ),
    )?;
    let (items, _) = scan(&db, &inline, false)?;
    let inline_image = items
        .iter()
        .find(|asset| asset.name == "inline.vtf")
        .unwrap();
    assert_eq!(source::bytes(inline_image, 1024)?, image);
    assert_eq!(
        media::decode(inline_image)?.get_pixel(1, 1).0,
        [11, 22, 33, 44]
    );

    let index = temp.path().join("fixture_dir.vpk");
    let chunk = temp.path().join("fixture_001.vpk");
    fs::write(&chunk, data)?;
    let records = [
        ("split", 1, 0, true),
        ("badcrc", 1, 0, false),
        ("missing", 9, 0, true),
        ("overrun", 1, 8, true),
        ("inline-overrun", 0x7fff, 0, true),
        ("../exit", 1, 0, true),
    ];
    let records: Vec<_> = records
        .into_iter()
        .map(|(name, part, offset, valid_checksum)| VpkRecord {
            name,
            part,
            offset,
            preload,
            data,
            valid_checksum,
        })
        .collect();
    let original_index = vpk(2, &records, &[]);
    fs::write(&index, &original_index)?;
    let (items, summary) = scan(&db, &chunk, false)?;
    assert!(items.iter().any(|asset| asset.format == "VPK PART"));
    let split = items
        .iter()
        .find(|asset| asset.name == "split.vtf")
        .unwrap();
    assert_eq!((split.group, split.format.as_str()), (Group::Image, "VTF"));
    assert_eq!(source::bytes(split, 1024)?, image);
    let bad = items.iter().find(|item| item.name == "badcrc.vtf").unwrap();
    assert!(source::bytes(bad, 1024)
        .unwrap_err()
        .to_string()
        .contains("CRC-32"));
    for name in ["missing", "overrun", "inline-overrun", "../exit"] {
        assert!(summary
            .log
            .iter()
            .any(|line| line.contains(&format!("{name}.vtf"))));
    }

    let target = jobs::output_dir(temp.path())?;
    jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![split.clone()],
            format: Format::Png,
        },
        &Control::default(),
        |_| {},
    )?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(target.join("manifest.json"))?)?;
    let entry = manifest["assets"][0]["path"].as_str().unwrap();
    assert_eq!(
        image::open(target.join(entry))?.into_rgba8(),
        media::decode(split)?
    );
    assert_eq!(fs::read(&index)?, original_index);
    assert_eq!(fs::read(&chunk)?, data);
    fs::write(&chunk, &data[..5])?;
    assert!(source::bytes(split, 1024).is_err());
    Ok(())
}

#[test]
fn vtf_selects_the_largest_mip_and_first_frame() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = catalog::database(&temp.path().join("library.sqlite3"))?;
    let mut pixels = vec![20; 8];
    pixels.extend([1, 2, 3, 170].repeat(4));
    pixels.extend([4, 5, 6, 80].repeat(4));
    let mut legacy = vtf(2, 0, 2, 2, 2, &pixels);
    legacy[57..61].copy_from_slice(&13u32.to_le_bytes());
    legacy[61..63].copy_from_slice(&[2, 2]);
    legacy.splice(80..80, [0; 8]);
    let compressed = vtf(5, 13, 4, 1, 1, &[0, 0xf8, 0, 0, 0, 0, 0, 0]);
    let mut invalid = compressed.clone();
    invalid[84..88].copy_from_slice(&u32::MAX.to_le_bytes());
    for (name, bytes) in [
        ("legacy.vtf", legacy),
        ("block.vtf", compressed),
        ("invalid.vtf", invalid),
    ] {
        fs::write(temp.path().join(name), bytes)?;
    }
    let (items, _) = scan(&db, temp.path(), false)?;
    let image = |name| media::decode(items.iter().find(|asset| asset.name == name).unwrap());
    assert_eq!(image("legacy.vtf")?.get_pixel(1, 1).0, [1, 2, 3, 170]);
    assert_eq!(image("block.vtf")?.get_pixel(3, 3).0, [255, 0, 0, 255]);
    assert!(image("invalid.vtf").is_err());
    Ok(())
}

#[test]
fn vtf_channel_layouts_preserve_color_and_alpha() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = catalog::database(&temp.path().join("library.sqlite3"))?;
    let cases: &[(u32, &[u8], [u8; 4])] = &[
        (1, &[40, 30, 20, 10], [10, 20, 30, 40]),
        (5, &[72], [72, 72, 72, 255]),
        (6, &[72, 40], [72, 72, 72, 40]),
        (8, &[40], [255, 255, 255, 40]),
        (11, &[40, 10, 20, 30], [10, 20, 30, 40]),
        (16, &[30, 20, 10, 0], [10, 20, 30, 255]),
    ];
    for (kind, bytes, _) in cases {
        fs::write(
            temp.path().join(format!("{kind}.vtf")),
            vtf(5, *kind, 1, 1, 1, bytes),
        )?;
    }
    let (items, _) = scan(&db, temp.path(), false)?;
    for (kind, _, expected) in cases {
        let name = format!("{kind}.vtf");
        let asset = items.iter().find(|asset| asset.name == name).unwrap();
        assert_eq!(media::decode(asset)?.get_pixel(0, 0).0, *expected);
    }
    Ok(())
}

#[test]
fn gltf_inside_quake_pak_loads_external_buffer_and_pbr_textures() -> Result<()> {
    let png = |rgba: [u8; 4]| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba(rgba));
        img.write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )?;
        Ok(bytes)
    };
    let mut bin = Vec::new();
    for v in [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    let uv_offset = bin.len();
    for v in [0.0_f32, 0.0, 1.0, 0.0, 0.0, 1.0] {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    let gltf_json = serde_json::json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "meshes": [{
            "primitives": [{
                "attributes": { "POSITION": 0, "TEXCOORD_0": 1 },
                "material": 0
            }]
        }],
        "materials": [{
            "pbrMetallicRoughness": {
                "baseColorTexture": { "index": 0 },
                "metallicFactor": 0.8,
                "roughnessFactor": 0.35,
                "metallicRoughnessTexture": { "index": 1 }
            },
            "normalTexture": { "index": 2, "scale": 0.75 },
            "emissiveFactor": [0.5, 0.25, 0.1],
            "emissiveTexture": { "index": 3 }
        }],
        "textures": [
            { "source": 0 },
            { "source": 1 },
            { "source": 2 },
            { "source": 3 }
        ],
        "images": [
            { "uri": "base.png" },
            { "uri": "mr.png" },
            { "uri": "normal.png" },
            { "uri": "emissive.png" }
        ],
        "buffers": [{ "uri": "hero.bin", "byteLength": bin.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
            { "buffer": 0, "byteOffset": uv_offset, "byteLength": 24 }
        ],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0., 0., 0.], "max": [1., 1., 0.] },
            { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2" }
        ]
    })
    .to_string()
    .into_bytes();

    let entries: Vec<(&str, Vec<u8>)> = vec![
        ("models/hero.gltf", gltf_json),
        ("models/hero.bin", bin),
        ("models/base.png", png([200, 120, 40, 255])?),
        ("models/mr.png", png([0, 128, 220, 255])?),
        ("models/normal.png", png([128, 128, 255, 255])?),
        ("models/emissive.png", png([255, 100, 0, 255])?),
    ];
    let mut body = Vec::new();
    let mut records = Vec::new();
    for (name, data) in &entries {
        let offset = 12 + body.len() as u32;
        body.extend_from_slice(data);
        records.push((*name, offset, data.len() as u32));
    }
    let directory = 12 + body.len() as u32;
    let mut pak = b"PACK".to_vec();
    pak.extend(directory.to_le_bytes());
    pak.extend((records.len() as u32 * 64).to_le_bytes());
    pak.extend(body);
    for (name, offset, length) in records {
        let mut field = [0; 56];
        field[..name.len()].copy_from_slice(name.as_bytes());
        pak.extend(field);
        pak.extend(offset.to_le_bytes());
        pak.extend(length.to_le_bytes());
    }

    let temp = tempfile::tempdir()?;
    let pak_path = temp.path().join("pbr.pak");
    fs::write(&pak_path, &pak)?;
    let db = catalog::database(&temp.path().join("library.sqlite3"))?;
    let (items, _) = scan(&db, &pak_path, false)?;
    let model_asset = items
        .iter()
        .find(|asset| asset.name == "hero.gltf")
        .expect("hero.gltf in PAK");
    let preview = game_asset_studio::model::preview(model_asset)?;
    assert!(preview.notice.is_none(), "notice: {:?}", preview.notice);
    assert_eq!(preview.appearance.textures.len(), 4);
    let mat = preview.appearance.material(Some(0));
    assert!((mat.metallic - 0.8).abs() < 1e-6);
    assert!((mat.roughness - 0.35).abs() < 1e-6);
    assert!((mat.normal_scale - 0.75).abs() < 1e-6);
    assert!(mat.texture.is_some());
    assert!(mat.metallic_roughness_texture.is_some());
    assert!(mat.normal_texture.is_some());
    assert!(mat.emissive_texture.is_some());
    Ok(())
}
