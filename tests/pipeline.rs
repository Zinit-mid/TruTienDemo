use anyhow::Result;
use game_asset_studio::{
    catalog::{self, Asset, Group, Origin},
    jobs::{self, Control, Job, Mode},
    media::{Format, Grid},
    model, source,
};
use image::{Rgba, RgbaImage};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

fn png(path: &Path) -> Result<()> {
    let mut image = RgbaImage::new(4, 2);
    image.put_pixel(0, 0, Rgba([255, 0, 0, 128]));
    image.put_pixel(2, 1, Rgba([0, 255, 0, 255]));
    image.save(path)?;
    Ok(())
}

fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_reader(File::open(path)?)?)
}

fn scan(roots: Vec<PathBuf>, db: &rusqlite::Connection) -> Result<(Vec<Asset>, jobs::Summary)> {
    let summary = jobs::execute(db, &Job::Scan { roots }, &Control::default(), |_| {})?;
    Ok((catalog::assets(db)?, summary))
}

#[test]
fn scan_zip_unicode_skip_bad_paths_and_keep_source_unchanged() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("Ảnh nhân vật");
    fs::create_dir(&dir)?;
    let png_path = dir.join("Kiếm.png");
    png(&png_path)?;
    let original = fs::read(&png_path)?;
    let archive = dir.join("dữ liệu.zip");
    let mut zip = ZipWriter::new(File::create(&archive)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("folder/sprite.png", options)?;
    zip.write_all(&original)?;
    zip.start_file("../ngoai.txt", options)?;
    zip.write_all(b"unsafe relative name")?;
    zip.start_file("giay-phep.txt", options)?;
    zip.write_all(b"fixture")?;
    zip.finish()?;
    let malformed = dir.join("loi.zip");
    fs::write(&malformed, b"PK\x03\x04invalid")?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (assets, run) = scan(vec![dir.clone()], &db)?;
    assert_eq!(run.progress.warnings, 2);
    assert_eq!(run.progress.done, 5);
    assert_eq!(assets.len(), 5);
    let sprite = assets
        .iter()
        .find(|asset| asset.name == "sprite.png")
        .unwrap();
    assert_eq!(sprite.group, Group::Image);
    assert!(matches!(sprite.origin, Origin::Zip { .. }));
    assert_eq!(source::bytes(sprite, 1024)?, original);
    assert_eq!(fs::read(png_path)?, original);
    assert!(!assets.iter().any(|asset| asset.name == "ngoai.txt"));
    assert!(!temp.path().join("ngoai.txt").exists());
    Ok(())
}

#[test]
fn image_grid_preserves_rgba_and_writes_consistent_pivot() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("chuyển_động.png");
    png(&path)?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (mut assets, _) = scan(vec![path], &db)?;
    let asset = assets.pop().unwrap();
    let target = jobs::output_dir(temp.path())?;
    let grid = Grid {
        columns: 2,
        rows: 1,
        fps: 8,
    };
    jobs::execute(
        &db,
        &Job::Sprites {
            target: target.clone(),
            asset: Box::new(asset.clone()),
            grid,
        },
        &Control::default(),
        |_| {},
    )?;
    let first = image::open(target.join("Animations/frame-00000.png"))?.into_rgba8();
    let second = image::open(target.join("Animations/frame-00001.png"))?.into_rgba8();
    assert_eq!(first.dimensions(), (2, 2));
    assert_eq!(*first.get_pixel(0, 0), Rgba([255, 0, 0, 128]));
    assert_eq!(*second.get_pixel(0, 1), Rgba([0, 255, 0, 255]));
    let manifest = read_json(&target.join("manifest.json"))?;
    assert_eq!(
        manifest["frames"][0]["pivot"],
        manifest["frames"][1]["pivot"]
    );
    assert_eq!(manifest["frames"][0]["bounding_box"], json!([0, 0, 1, 1]));
    assert_eq!(manifest["frames"][1]["bounding_box"], json!([0, 1, 1, 1]));
    assert_eq!(manifest["frames"][1]["time_seconds"], json!(0.125));
    assert!(Grid { columns: 3, ..grid }.frames(4, 2).is_err());
    let output = jobs::output_dir(temp.path())?;
    jobs::execute(
        &db,
        &Job::Export {
            target: output.clone(),
            assets: vec![asset],
            format: Format::Webp,
        },
        &Control::default(),
        |_| {},
    )?;
    let manifest = read_json(&output.join("manifest.json"))?;
    let converted = output.join(manifest["assets"][0]["path"].as_str().unwrap());
    assert_eq!(
        *image::open(converted)?.into_rgba8().get_pixel(0, 0),
        Rgba([255, 0, 0, 128])
    );
    Ok(())
}

#[test]
fn batch_continues_after_missing_file_and_refuses_overwrite() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let a = temp.path().join("a.txt");
    let b = temp.path().join("b.txt");
    fs::write(&a, b"first")?;
    fs::write(&b, b"second")?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (assets, _) = scan(vec![a.clone(), b.clone()], &db)?;
    fs::remove_file(b)?;
    let target = jobs::output_dir(temp.path())?;
    let control = Control::default();
    let job = Job::Export {
        assets,
        target: target.clone(),
        format: Format::Original,
    };
    let result = jobs::execute(&db, &job, &control, |_| {})?;
    assert_eq!(result.progress.done, 2);
    assert_eq!(result.progress.warnings, 1);
    let manifest = read_json(&target.join("manifest.json"))?;
    let rows = manifest["assets"].as_array().unwrap();
    let good = rows.iter().find(|row| row["name"] == "a.txt").unwrap();
    let fail = rows.iter().find(|row| row["name"] == "b.txt").unwrap();
    assert_ne!(fail["error"], Value::Null);
    assert_eq!(good["sha256"].as_str().unwrap().len(), 64);
    let output = target.join(good["path"].as_str().unwrap());
    assert_eq!(fs::read(&output)?, b"first");
    jobs::execute(&db, &job, &control, |_| {})?;
    fs::write(&output, b"keep existing")?;
    assert!(jobs::execute(&db, &job, &control, |_| {}).is_err());
    assert_eq!(fs::read(&output)?, b"keep existing");
    assert_eq!(fs::read(&a)?, b"first");
    Ok(())
}

#[test]
fn library_persists_hash_preferences_resume_and_backup() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let a = temp.path().join("a.png");
    let b = temp.path().join("b.png");
    png(&a)?;
    fs::copy(&a, &b)?;
    let db_path = temp.path().join("test.sqlite3");
    let db = catalog::database(&db_path)?;
    let request = Job::Scan {
        roots: vec![a.clone(), b.clone()],
    };
    catalog::set_state(&db, jobs::PENDING, &request)?;
    let control = Control::default();
    let interrupted = jobs::execute(&db, &request, &control, |_| control.set(Mode::Cancelled))?;
    assert!(interrupted.cancelled);
    assert_eq!(catalog::assets(&db)?.len(), 1);
    drop(db);

    let db = catalog::database(&db_path)?;
    let resumed: Job = catalog::get_state(&db, jobs::PENDING)?.unwrap();
    jobs::execute(&db, &resumed, &Control::default(), |_| {})?;
    let mut assets = catalog::assets(&db)?;
    assert_eq!(assets.len(), 2);
    assets[0].favorite = true;
    assets[0].custom_group = Some(Group::Character);
    catalog::preferences(&db, &assets[0])?;
    jobs::execute(&db, &Job::Hash { assets }, &Control::default(), |_| {})?;
    scan(vec![a, b], &db)?;
    let result = catalog::assets(&db)?;
    assert_eq!(result[0].sha256, result[1].sha256);
    assert!(result[0].sha256.is_some());
    assert!(result
        .iter()
        .any(|asset| asset.favorite && asset.group() == Group::Character));
    let backup_path = catalog::backup(&db, temp.path())?;
    let backup = catalog::database(&backup_path)?;
    assert_eq!(catalog::assets(&backup)?.len(), 2);
    Ok(())
}

fn glb() -> Result<Vec<u8>> {
    let mut bin = Vec::new();
    for value in [
        0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0,
    ] {
        bin.extend(value.to_le_bytes());
    }
    let mut data = serde_json::to_vec(&json!({
        "asset": {"version":"2.0"}, "scene": 0, "scenes":[{"nodes":[0]}],
        "nodes":[{"mesh":0}], "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
        "animations":[{"name":"Clip gốc","samplers":[{"input":1,"output":2,"interpolation":"LINEAR"}],
            "channels":[{"sampler":0,"target":{"node":0,"path":"translation"}}]}],
        "buffers":[{"byteLength":bin.len()}],
        "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},
            {"buffer":0,"byteOffset":36,"byteLength":8},{"buffer":0,"byteOffset":44,"byteLength":24}],
        "accessors":[
            {"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
            {"bufferView":1,"componentType":5126,"count":2,"type":"SCALAR","min":[0],"max":[0.5]},
            {"bufferView":2,"componentType":5126,"count":2,"type":"VEC3"}
        ]
    }))?;
    while !data.len().is_multiple_of(4) {
        data.push(b' ');
    }
    let mut glb = b"glTF".to_vec();
    glb.extend(2_u32.to_le_bytes());
    glb.extend(((28 + data.len() + bin.len()) as u32).to_le_bytes());
    glb.extend((data.len() as u32).to_le_bytes());
    glb.extend(b"JSON");
    glb.extend(data);
    glb.extend((bin.len() as u32).to_le_bytes());
    glb.extend(b"BIN\0");
    glb.extend(bin);
    Ok(glb)
}

#[test]
fn glb_metadata_geometry_and_round_trip_keep_clip() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let glb_path = temp.path().join("mô hình.glb");
    let original = glb()?;
    fs::write(&glb_path, &original)?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (assets, _) = scan(vec![glb_path], &db)?;
    let preview = model::preview(&assets[0])?;
    assert_eq!(preview.lines.len(), 3);
    assert_eq!(preview.information["animations"][0]["name"], "Clip gốc");
    assert_eq!(
        preview.information["animations"][0]["duration_seconds"],
        json!(0.5)
    );
    let target = jobs::output_dir(temp.path())?;
    jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets,
            format: Format::Original,
        },
        &Control::default(),
        |_| {},
    )?;
    let manifest = read_json(&target.join("manifest.json"))?;
    let file = target.join(manifest["assets"][0]["path"].as_str().unwrap());
    assert_eq!(fs::read(&file)?, original);
    let (returned, _) = scan(vec![file], &db)?;
    assert_eq!(returned.len(), 2);
    assert!(returned.iter().all(|asset| model::preview(asset).is_ok()));
    Ok(())
}

#[test]
fn same_size_source_change_invalidates_catalog_hash() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("asset.dat");
    fs::write(&path, b"abc")?;
    let file = File::options().write(true).open(&path)?;
    file.set_times(
        fs::FileTimes::new()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)),
    )?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (assets, _) = scan(vec![path.clone()], &db)?;
    let previous = assets[0].clone();
    jobs::execute(&db, &Job::Hash { assets }, &Control::default(), |_| {})?;
    assert!(catalog::assets(&db)?[0].sha256.is_some());
    fs::write(&path, b"def")?;
    assert!(source::bytes(&previous, 1024).is_err());
    let (refreshed, _) = scan(vec![path], &db)?;
    assert_eq!(previous.id, refreshed[0].id);
    assert!(refreshed[0].sha256.is_none());
    assert_eq!(source::bytes(&refreshed[0], 1024)?, b"def");
    Ok(())
}

#[path = "fixture/rig.rs"]
mod rig_fixture;

#[test]
fn samples_skinned_poses_and_reimports_original_animation_clips() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("rig.glb");
    let original = rig_fixture::glb(false);
    fs::write(&path, &original)?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (assets, _) = scan(vec![path], &db)?;
    let preview = model::preview(&assets[0])?;
    assert_eq!(preview.notice, None);
    assert!(preview.has_skeleton());
    assert_eq!(
        preview
            .clips()
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["Lift", "Turn", "Stretch", "Ease"]
    );
    assert!(preview
        .clips()
        .iter()
        .all(|c| c.playable && c.duration == 2.0));
    let bind = preview.pose(None, 0.0, true);
    assert_eq!(bind.bones.len(), 1);
    let close = |actual: f32, expected: f32| {
        assert!(
            (actual - expected).abs() < 1.0e-5,
            "actual={actual}, expected={expected}"
        );
    };
    assert_eq!(bind.lines[0][0], [-0.5, -0.25, 0.0]);
    assert_eq!(bind.lines[1][1], [0.5, -0.25, 0.0]);
    let lift = preview.pose(Some(0), 1.0, true);
    assert_eq!(lift.lines[0][0], bind.lines[0][0]);
    close(lift.lines[0][1][1] - bind.lines[0][1][1], 0.25);
    close(lift.lines[1][1][1] - bind.lines[1][1][1], 0.5);
    close(lift.bones[0][1][1] - bind.bones[0][1][1], 0.5);
    let turn = preview.pose(Some(1), 1.0, false);
    close(turn.lines[1][1][0], std::f32::consts::FRAC_1_SQRT_2 / 2.0);
    close(
        turn.lines[1][1][1] - bind.lines[1][1][1],
        std::f32::consts::FRAC_1_SQRT_2 / 2.0,
    );
    assert_eq!(preview.pose(Some(2), 1.99, false).lines, bind.lines);
    close(preview.pose(Some(2), 2.0, false).lines[1][1][0], 1.5);
    close(preview.pose(Some(3), 1.0, false).lines[1][1][0], 1.0);
    assert_eq!(
        preview.pose(Some(0), 3.0, false).lines,
        preview.pose(Some(0), 2.0, false).lines
    );
    assert_eq!(preview.pose(Some(0), f32::NAN, false).lines, bind.lines);
    let target = jobs::output_dir(temp.path())?;
    jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets,
            format: Format::Original,
        },
        &Control::default(),
        |_| {},
    )?;
    let manifest = read_json(&target.join("manifest.json"))?;
    let exported = target.join(manifest["assets"][0]["path"].as_str().unwrap());
    assert_eq!(fs::read(&exported)?, original);
    let (returned, _) = scan(vec![exported], &db)?;
    for asset in &returned {
        let model = model::preview(asset)?;
        assert_eq!(model.pose(Some(0), 1.0, true).lines, lift.lines);
    }
    Ok(())
}

#[test]
fn glb_texture_material_and_uv_survive_skinning_and_export() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("textured.glb");
    let original = rig_fixture::glb(true);
    fs::write(&path, &original)?;
    let db = catalog::database(&temp.path().join("texture.sqlite3"))?;
    let (assets, _) = scan(vec![path], &db)?;
    let preview = model::preview(&assets[0])?;
    assert_eq!(preview.notice, None);
    let material = preview.appearance.material(Some(0));
    assert_eq!(material.texture, Some(0));
    assert!(material.unlit && material.double_sided);
    assert_eq!(material.alpha_mode, model::AlphaMode::Mask);
    assert_eq!(material.alpha_cutoff, 0.4);
    let texture = &preview.appearance.textures[&0];
    assert_eq!(texture.mag, model::MagFilter::Nearest);
    assert_eq!(texture.wrap_t, model::WrappingMode::MirroredRepeat);
    assert_eq!(texture.pixels.get_pixel(0, 0).0, [241, 43, 50, 255]);
    assert_eq!(texture.pixels.get_pixel(1, 1).0, [245, 205, 37, 255]);

    let bind = &preview.surface_pose(None, 0.0, false).surfaces[0];
    let lifted = &preview.surface_pose(Some(0), 1.0, true).surfaces[0];
    assert!(bind.textured && lifted.textured);
    assert_eq!(bind.material, Some(0));
    assert_eq!(bind.vertices[0].uv, [0.125, 0.125]);
    assert_eq!(bind.vertices[1].uv, [0.5, 0.875]);
    assert_eq!(lifted.vertices[2].uv, bind.vertices[2].uv);
    assert_ne!(lifted.vertices[2].position, bind.vertices[2].position);

    let target = jobs::output_dir(temp.path())?;
    jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets,
            format: Format::Original,
        },
        &Control::default(),
        |_| {},
    )?;
    let manifest = read_json(&target.join("manifest.json"))?;
    let exported = target.join(manifest["assets"][0]["path"].as_str().unwrap());
    assert_eq!(fs::read(exported)?, original);
    Ok(())
}

#[test]
fn gl_tf_loads_relative_textures_and_keeps_pose_when_missing() -> Result<()> {
    use std::io::Write;
    let temp = tempfile::tempdir()?;
    let bytes = rig_fixture::glb(true);
    let json_length = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
    let mut doc: Value = serde_json::from_slice(&bytes[20..20 + json_length])?;
    let bin = &bytes[28 + json_length..];
    let view = doc["images"][0]["bufferView"].as_u64().unwrap() as usize;
    let start = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
    let count = doc["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
    let texture = &bin[start..start + count];
    doc["buffers"][0]["uri"] = json!("mesh.bin");
    doc["images"][0] = json!({"uri":"textures/color%20map.png"});
    let path = temp.path().join("rig.gltf");
    let data = serde_json::to_vec(&doc)?;
    fs::write(&path, &data)?;
    fs::write(temp.path().join("mesh.bin"), bin)?;
    let db = catalog::database(&temp.path().join("gltf.sqlite3"))?;
    let (assets, _) = scan(vec![path.clone()], &db)?;
    let asset = &assets[0];
    let missing = model::preview(asset)?;
    assert!(missing
        .notice
        .as_ref()
        .unwrap()
        .contains("textures/color%20map.png"));
    assert!(missing.appearance.textures.is_empty());
    assert_eq!(missing.surface_pose(Some(0), 1.0, false).surfaces.len(), 1);

    fs::create_dir(temp.path().join("textures"))?;
    fs::write(temp.path().join("textures/color map.png"), texture)?;
    assert_eq!(model::preview(asset)?.appearance.textures.len(), 1);

    let zip_path = temp.path().join("rig.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&zip_path)?);
    for (name, bytes) in [
        ("rig/rig.gltf", data.as_slice()),
        ("rig/mesh.bin", bin),
        ("rig/textures/color map.png", texture),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(bytes)?;
    }
    zip.finish()?;
    let (indexed, _) = scan(vec![zip_path], &db)?;
    let archived = indexed
        .iter()
        .find(|asset| asset.format == "GLTF" && matches!(asset.origin, Origin::Zip { .. }))
        .unwrap();
    let preview = model::preview(archived)?;
    assert_eq!(preview.notice, None);
    assert_eq!(
        preview.appearance.textures[&0].pixels.get_pixel(1, 1).0,
        [245, 205, 37, 255]
    );

    // Xuất glTF mang theo .bin và texture với đúng đường dẫn tương đối.
    let output = temp.path().join("out");
    fs::create_dir(&output)?;
    let job = Job::Export {
        target: output.clone(),
        assets: vec![asset.clone(), archived.clone()],
        format: Format::Original,
    };
    let summary = jobs::execute(&db, &job, &Control::default(), |_| {})?;
    assert_eq!(summary.progress.warnings, 0, "{:?}", summary.log);
    let manifest = read_json(&output.join("manifest.json"))?;
    for entry in manifest["assets"].as_array().unwrap() {
        let gltf = output.join(entry["path"].as_str().unwrap());
        assert_eq!(gltf.file_name().unwrap(), "rig.gltf");
        let folder = gltf.parent().unwrap();
        assert_eq!(fs::read(folder.join("mesh.bin"))?, bin);
        assert_eq!(fs::read(folder.join("textures/color map.png"))?, texture);
        assert_eq!(entry["files"].as_array().unwrap().len(), 2);
        let exported = Asset {
            origin: Origin::File(gltf.clone()),
            size: fs::metadata(&gltf)?.len(),
            modified_ns: None,
            ..asset.clone()
        };
        let reopened = model::preview(&exported)?;
        assert_eq!(reopened.notice, None);
        assert_eq!(reopened.appearance.textures.len(), 1);
    }

    let pck = temp.path().join("rig.pck");
    fs::write(
        &pck,
        pck_fixture::pack(
            4,
            2,
            &[
                ("rig/rig.gltf", &data, 0),
                ("rig/mesh.bin", bin, 0),
                ("rig/textures/color map.png", texture, 0),
            ],
        ),
    )?;
    let (indexed, _) = scan(vec![pck], &db)?;
    let indexed = indexed
        .iter()
        .find(|asset| asset.format == "GLTF" && matches!(asset.origin, Origin::Pck(_)))
        .unwrap();
    let preview = model::preview(indexed)?;
    assert_eq!(preview.notice, None);
    assert_eq!(preview.clips().len(), 4);
    assert_eq!(
        preview.appearance.textures[&0].pixels.get_pixel(1, 1).0,
        [245, 205, 37, 255]
    );
    Ok(())
}

#[path = "fixture/pck.rs"]
mod pck_fixture;

#[test]
fn opens_pck_formats_2_through_4_and_exports_original_assets() -> Result<()> {
    for (version, flags) in [(2, 0), (3, 2), (4, 2)] {
        let temp = tempfile::tempdir()?;
        let image_path = temp.path().join("texture.png");
        png(&image_path)?;
        let image = fs::read(image_path)?;
        let rig = rig_fixture::glb(true);
        let pack = temp.path().join("mẫu.pck");
        let bytes = pck_fixture::pack(
            version,
            flags,
            &[
                ("res://ảnh/màu.png", &image, 0),
                ("model/rig.glb", &rig, 0),
                ("empty.txt", b"", 0),
            ],
        );
        fs::write(&pack, &bytes)?;
        let db = catalog::database(&temp.path().join("pck.sqlite3"))?;
        let (assets, result) = scan(vec![pack.clone()], &db)?;
        assert_eq!(result.progress.warnings, 0);
        assert_eq!(assets.len(), 4);
        let parent = assets.iter().find(|a| a.format == "PCK").unwrap();
        assert!(parent
            .detail
            .as_deref()
            .unwrap()
            .contains(&format!("Godot 4.7.2 · PCK format {version} · 3 mục")));
        let picture = assets.iter().find(|a| a.format == "PNG").unwrap();
        // App dùng dunce nên đường dẫn Windows không có tiền tố \\?\.
        assert_eq!(picture.origin.source_path(), dunce::canonicalize(&pack)?);
        assert!(picture.origin.display().ends_with("res://ảnh/màu.png"));
        assert_eq!(source::bytes(picture, 1024 * 1024)?, image);
        assert_eq!(
            game_asset_studio::media::decode(picture)?.dimensions(),
            (4, 2)
        );
        let model = assets.iter().find(|a| a.format == "GLB").unwrap();
        assert_eq!(model::preview(model)?.clips().len(), 4);
        let empty = assets.iter().find(|a| a.name == "empty.txt").unwrap();
        assert!(source::bytes(empty, 1)?.is_empty());
        let target = jobs::output_dir(temp.path())?;
        jobs::execute(
            &db,
            &Job::Export {
                target: target.clone(),
                assets: vec![picture.clone(), model.clone()],
                format: Format::Original,
            },
            &Control::default(),
            |_| {},
        )?;
        let manifest = read_json(&target.join("manifest.json"))?;
        for item in manifest["assets"].as_array().unwrap() {
            let data = fs::read(target.join(item["path"].as_str().unwrap()))?;
            let expected = if item["format"] == "GLB" {
                &rig
            } else {
                &image
            };
            assert_eq!(&data, expected);
        }
        assert_eq!(fs::read(pack)?, bytes);
    }
    Ok(())
}

#[test]
fn pck_bounds_flags_checksum_and_catalog_survive_bad_entries() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = catalog::database(&temp.path().join("pck.sqlite3"))?;
    let path = temp.path().join("mixed.pck");
    let mut data = pck_fixture::pack(
        4,
        2,
        &[
            ("../bad.txt", b"no", 0),
            ("cipher.txt", b"skip", 1),
            ("deleted.txt", b"", 2),
            ("delta.txt", b"skip", 4),
            ("checksum.txt", b"original data", 0),
            ("safe.txt", b"good", 0),
            ("res://safe.txt", b"alternate", 0),
        ],
    );
    let vulnerable = data
        .windows(13)
        .position(|window| window == b"original data")
        .unwrap();
    data[vulnerable] = b'X';
    fs::write(&path, data)?;
    let locked = temp.path().join("locked.pck");
    fs::write(
        &locked,
        pck_fixture::pack(4, 3, &[("skip.png", b"not indexed", 0)]),
    )?;
    let broken = temp.path().join("truncated.pck");
    let mut short = pck_fixture::pack(4, 2, &[("one.txt", b"data", 0)]);
    short.pop();
    fs::write(&broken, short)?;
    let (assets, result) = scan(vec![path.clone(), locked, broken], &db)?;
    assert!(result.progress.warnings >= 6);
    let item_names: Vec<_> = assets
        .iter()
        .filter_map(|a| match a.origin {
            Origin::Pck(_) => Some(a.name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(item_names.len(), 2);
    assert!(item_names.contains(&"safe.txt") && item_names.contains(&"checksum.txt"));
    let damaged = assets.iter().find(|a| a.name == "checksum.txt").unwrap();
    assert!(format!("{:#}", source::bytes(damaged, 2048).unwrap_err()).contains("MD5"));
    let safe = assets.iter().find(|a| a.name == "safe.txt").unwrap();
    assert_eq!(source::bytes(safe, 16)?, b"good");
    fs::write(path, b"changed")?;
    assert!(source::bytes(safe, 16).is_err());
    Ok(())
}

#[path = "fixture/ctex.rs"]
mod ctex_fixture;

#[test]
fn ctex_png_webp_preview_and_pck_export_preserve_alpha() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let picture = RgbaImage::from_fn(4, 2, |x, y| Rgba([x as u8 * 35, y as u8 * 95, 165, 130]));
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png)?;
    let mut webp = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut webp, image::ImageFormat::WebP)?;
    let mut mip = std::io::Cursor::new(Vec::new());
    RgbaImage::from_pixel(2, 1, Rgba([1, 2, 3, 255]))
        .write_to(&mut mip, image::ImageFormat::Png)?;
    let from_png = ctex_fixture::wrap(1, 5, 4, 2, &[png.get_ref(), mip.get_ref()]);
    let from_webp = ctex_fixture::wrap(2, 5, 4, 2, &[webp.get_ref()]);
    let loose = temp.path().join("signature-only.bin");
    fs::write(&loose, &from_webp)?;
    let pack = temp.path().join("textures.pck");
    fs::write(
        &pack,
        pck_fixture::pack(4, 2, &[(".godot/imported/paint.ctex", &from_png, 0)]),
    )?;
    let db = catalog::database(&temp.path().join("ctex.sqlite3"))?;
    let (assets, summary) = scan(vec![loose, pack], &db)?;
    assert_eq!(summary.progress.warnings, 0);
    let images: Vec<_> = assets
        .iter()
        .filter(|asset| asset.format == "CTEX")
        .collect();
    assert_eq!(images.len(), 2);
    for asset in &images {
        assert_eq!(asset.group, Group::Image);
        assert_eq!(game_asset_studio::media::decode(asset)?, picture);
    }
    let packed = images
        .into_iter()
        .find(|asset| matches!(asset.origin, Origin::Pck(_)))
        .unwrap();
    for format in [Format::Original, Format::Png] {
        let target = jobs::output_dir(temp.path())?;
        let result = jobs::execute(
            &db,
            &Job::Export {
                target: target.clone(),
                assets: vec![packed.clone()],
                format,
            },
            &Control::default(),
            |_| {},
        )?;
        assert_eq!(result.progress.warnings, 0, "{:?}", result.log);
        let manifest = read_json(&target.join("manifest.json"))?;
        let converted = fs::read(target.join(manifest["assets"][0]["path"].as_str().unwrap()))?;
        if format == Format::Original {
            assert_eq!(converted, from_png);
        } else {
            assert_eq!(image::load_from_memory(&converted)?.into_rgba8(), picture);
        }
    }
    Ok(())
}

#[test]
fn ctex_raw_and_bc_decode_edge_blocks_and_validate_mipmaps() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = catalog::database(&temp.path().join("ctex.sqlite3"))?;
    let mut bc1 = [0_u8; 8];
    bc1[..2].copy_from_slice(&0xf800_u16.to_le_bytes());
    let mut bc3 = [0_u8; 16];
    bc3[0] = 127;
    bc3[8..].copy_from_slice(&bc1);
    let mut bc2 = [0x88_u8; 16];
    bc2[8..].copy_from_slice(&bc1);
    let mut bc4 = [0_u8; 8];
    bc4[0] = 92;
    let mut bc5 = [0_u8; 16];
    bc5[0] = 92;
    bc5[8] = 104;
    let packed = [
        (
            "raw.ctex",
            ctex_fixture::wrap(0, 1, 1, 1, &[&[90, 125]]),
            [90, 90, 90, 125],
        ),
        (
            "bc1.ctex",
            ctex_fixture::wrap(0, 17, 3, 2, &[&bc1, &bc1]),
            [255, 0, 0, 255],
        ),
        (
            "bc3.ctex",
            ctex_fixture::wrap(0, 19, 3, 2, &[&bc3]),
            [255, 0, 0, 127],
        ),
        (
            "bc2.ctex",
            ctex_fixture::wrap(0, 18, 3, 2, &[&bc2]),
            [255, 0, 0, 136],
        ),
        (
            "bc4.ctex",
            ctex_fixture::wrap(0, 20, 3, 2, &[&bc4]),
            [92, 0, 0, 255],
        ),
        (
            "bc5.ctex",
            ctex_fixture::wrap(0, 21, 3, 2, &[&bc5]),
            [92, 104, 0, 255],
        ),
    ];
    let mut paths = Vec::new();
    for (name, data, _) in &packed {
        let path = temp.path().join(name);
        fs::write(&path, data)?;
        paths.push(path);
    }
    let (assets, _) = scan(paths, &db)?;
    for (name, _, color) in packed {
        let asset = assets.iter().find(|asset| asset.name == name).unwrap();
        let image = game_asset_studio::media::decode(asset)?;
        let (w, h) = image.dimensions();
        assert_eq!(image.get_pixel(w - 1, h - 1).0, color);
    }

    let invalid = temp.path().join("truncated.ctex");
    let mut data = ctex_fixture::wrap(0, 17, 3, 2, &[&bc1, &bc1]);
    data.pop();
    fs::write(&invalid, data)?;
    let unsupported = temp.path().join("basis.ctex");
    fs::write(&unsupported, ctex_fixture::wrap(3, 5, 1, 1, &[&[0]]))?;
    let (assets, _) = scan(vec![invalid, unsupported], &db)?;
    for (name, hint) in [
        ("truncated.ctex", "cắt ngắn"),
        ("basis.ctex", "Basis Universal"),
    ] {
        let item = assets.iter().find(|asset| asset.name == name).unwrap();
        assert!(game_asset_studio::media::decode(item)
            .unwrap_err()
            .to_string()
            .contains(hint));
    }
    Ok(())
}

#[test]
fn rescan_removes_missing_sources_and_zip_reorder_keeps_ids() -> Result<()> {
    use std::io::Write;
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("nguon");
    fs::create_dir(&dir)?;
    png(&dir.join("a.png"))?;
    png(&dir.join("b.png"))?;
    let pack = dir.join("pack.zip");
    let write_zip = |names: &[&str]| -> Result<()> {
        let mut zip = ZipWriter::new(File::create(&pack)?);
        for name in names {
            zip.start_file(*name, SimpleFileOptions::default())?;
            zip.write_all(name.as_bytes())?;
        }
        zip.finish()?;
        Ok(())
    };
    write_zip(&["x.txt", "y.txt"])?;
    let db = catalog::database(&temp.path().join("lib.sqlite3"))?;
    let (assets, _) = scan(vec![dir.clone()], &db)?;
    assert_eq!(assets.len(), 5);
    let mut x = assets.iter().find(|a| a.name == "x.txt").unwrap().clone();
    x.favorite = true;
    catalog::preferences(&db, &x)?;

    fs::remove_file(dir.join("b.png"))?;
    write_zip(&["y.txt", "x.txt"])?;
    let (assets, summary) = scan(vec![dir.clone()], &db)?;
    assert_eq!(assets.len(), 4, "{:?}", summary.log);
    let moved = assets.iter().find(|a| a.name == "x.txt").unwrap();
    assert_eq!(moved.id, x.id);
    assert!(moved.favorite);
    // Bản ghi cũ trỏ tới vị trí cũ vẫn đọc được nhờ tra theo tên mục.
    assert_eq!(source::bytes(&x, 1024)?, b"x.txt");

    // Quét một nguồn khác không đụng tới mục của nguồn này.
    let other = temp.path().join("khac.png");
    png(&other)?;
    let (assets, _) = scan(vec![other], &db)?;
    assert_eq!(assets.len(), 5);

    fs::remove_file(&pack)?;
    jobs::execute(&db, &Job::Prune, &Control::default(), |_| {})?;
    assert_eq!(catalog::assets(&db)?.len(), 2);
    Ok(())
}

#[test]
fn opens_version_one_library_and_rewrites_ids() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let image = temp.path().join("a.png");
    png(&image)?;
    let db_path = temp.path().join("cu.sqlite3");
    {
        let db = rusqlite::Connection::open(&db_path)?;
        db.execute_batch(
            "CREATE TABLE asset (id TEXT PRIMARY KEY NOT NULL, data TEXT NOT NULL,
               favorite INTEGER NOT NULL DEFAULT 0, custom_group TEXT, sha256 TEXT);
             CREATE TABLE state (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
             PRAGMA user_version = 1;",
        )?;
        let asset = Asset {
            id: "id-cu".to_owned(),
            name: "a.png".to_owned(),
            group: Group::Image,
            format: "PNG".to_owned(),
            // Bản cũ lưu đường dẫn từ std::fs::canonicalize (dạng \\?\C:\... trên Windows).
            origin: Origin::File(image.canonicalize()?),
            size: fs::metadata(&image)?.len(),
            modified_ns: None,
            detail: None,
            favorite: false,
            custom_group: None,
            sha256: None,
        };
        db.execute(
            "INSERT INTO asset (id, data, favorite, sha256) VALUES ('id-cu', ?1, 1, 'abc')",
            [serde_json::to_string(&asset)?],
        )?;
    }
    let db = catalog::database(&db_path)?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    assert_eq!(version, catalog::SCHEMA_VERSION);
    assert!(temp.path().join("cu.sqlite3.v1.bak").is_file());
    let assets = catalog::assets(&db)?;
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].id, catalog::asset_id(&assets[0].origin));
    assert!(assets[0].favorite);
    assert_eq!(assets[0].sha256.as_deref(), Some("abc"));
    // Quét lại cùng tệp không tạo bản ghi thứ hai.
    let (assets, _) = scan(vec![image], &db)?;
    assert_eq!(assets.len(), 1);
    assert!(assets[0].favorite);
    Ok(())
}

#[test]
fn preview_limit_message_uses_readable_size() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("lon.json");
    fs::write(&path, vec![b' '; 600 * 1024])?;
    let db = catalog::database(&temp.path().join("lib.sqlite3"))?;
    let (assets, _) = scan(vec![path], &db)?;
    let error = source::bytes(&assets[0], 512 * 1024)
        .unwrap_err()
        .to_string();
    assert!(error.contains("512.0 KiB"), "{error}");
    Ok(())
}

#[test]
fn inspect_reads_glb_metadata_without_binary_chunk() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("rig.glb");
    fs::write(&path, rig_fixture::glb(true))?;
    let db = catalog::database(&temp.path().join("lib.sqlite3"))?;
    let (assets, _) = scan(vec![path], &db)?;
    let info = model::inspect(&assets[0])?;
    assert_eq!(info["animations"].as_array().unwrap().len(), 4);
    assert_eq!(info["textures"], 1);
    assert!(info["dependencies"].as_array().unwrap().is_empty());
    Ok(())
}
