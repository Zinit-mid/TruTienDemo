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
fn pcx_palette_rgb_and_png_export_preserve_pixels() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = catalog::database(&temp.path().join("pcx.sqlite3"))?;
    let header = |planes| {
        let mut header = vec![0; 128];
        header[..4].copy_from_slice(&[0x0a, 5, 1, 8]);
        header[8..10].copy_from_slice(&2u16.to_le_bytes());
        header[65] = planes;
        header[66..68].copy_from_slice(&4u16.to_le_bytes());
        header
    };
    let mut table = vec![0; 769];
    table[0] = 0x0c;
    table[7..10].copy_from_slice(&[17, 220, 88]);
    table[13..16].copy_from_slice(&[128, 31, 240]);
    let mut indexed = header(1);
    indexed.extend_from_slice(&[0xc2, 2, 4, 0]);
    indexed.extend(&table);
    let mut rgb = header(3);
    rgb.extend([17, 17, 128, 0, 0xc2, 220, 31, 0, 88, 88, 0xc1, 240, 0]);
    let mut truncated = header(1);
    truncated.extend([2]);
    truncated.extend(&table);

    let pack = temp.path().join("images.zip");
    let mut zip = ZipWriter::new(File::create(&pack)?);
    zip.start_file("palette.dat", SimpleFileOptions::default())?;
    zip.write_all(&indexed)?;
    zip.finish()?;
    let rgb_path = temp.path().join("rgb.pcx");
    let truncated_path = temp.path().join("short.pcx");
    fs::write(&rgb_path, rgb)?;
    fs::write(&truncated_path, truncated)?;
    let (items, _) = scan(vec![pack, rgb_path, truncated_path], &db)?;
    let expected = [
        Rgba([17, 220, 88, 255]),
        Rgba([17, 220, 88, 255]),
        Rgba([128, 31, 240, 255]),
    ];
    let mut assets = Vec::new();
    for name in ["palette.dat", "rgb.pcx"] {
        let asset = items.iter().find(|a| a.name == name).unwrap();
        assert_eq!((asset.group, asset.format.as_str()), (Group::Image, "PCX"));
        let image = game_asset_studio::media::decode(asset)?;
        assert_eq!(image.dimensions(), (3, 1));
        assert_eq!(image.pixels().copied().collect::<Vec<_>>(), expected);
        assets.push(asset.clone());
    }
    assert!(game_asset_studio::media::decode(
        items.iter().find(|a| a.name == "short.pcx").unwrap()
    )
    .is_err());
    let target = jobs::output_dir(temp.path())?;
    jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets,
            format: Format::Png,
        },
        &Control::default(),
        |_| {},
    )?;
    let manifest = read_json(&target.join("manifest.json"))?;
    for entry in manifest["assets"].as_array().unwrap() {
        let image = image::open(target.join(entry["path"].as_str().unwrap()))?.into_rgba8();
        assert_eq!(image.pixels().copied().collect::<Vec<_>>(), expected);
    }
    Ok(())
}

#[test]
fn discovers_steam_libraries_and_skips_unfinished_or_invalid_manifests() -> Result<()> {
    use game_asset_studio::installed_games::{discover_from, Launcher};
    let temp = tempfile::tempdir()?;
    let steam = temp.path().join("primary");
    let secondary = temp.path().join("secondary");
    let legacy = temp.path().join("legacy");
    for directory in [&steam, &secondary, &legacy] {
        fs::create_dir_all(directory.join("steamapps/common/Bản thử"))?;
    }
    let escaped = |path: &Path| path.to_string_lossy().replace('\\', "\\\\");
    let library_file = steam.join("steamapps/libraryfolders.vdf");
    fs::write(
        &library_file,
        format!(
            "\u{feff}\"LibraryFolders\" {{ \"0\" {{ \"path\" \"{}\" \"apps\" {{ \"42\" \"4\" }} }} \"1\" \"{}\" }}",
            escaped(&secondary),
            escaped(&legacy)
        ),
    )?;
    for (dir, id, name, folder, flags) in [
        (&steam, 41, "Game thư viện chính", "Bản thử", 4),
        (&secondary, 42, "Game ổ phụ", "Bản thử", 6),
        (&legacy, 43, "Game thư viện cũ", "Bản thử", 4),
        (&secondary, 44, "Game đang tải", "Bản thử", 2),
        (&secondary, 45, "Game dời ổ", "Không còn", 4),
        (&secondary, 46, "Đường dẫn lỗi", "../common", 4),
    ] {
        fs::write(
            dir.join(format!("steamapps/appmanifest_{id}.acf")),
            format!(
                r#""AppState" {{ "appID" "{id}" "name" "{name}" "installdir" "{folder}" "StateFlags" "{flags}" }}"#
            ),
        )?;
    }
    fs::write(secondary.join("steamapps/appmanifest_47.acf"), b"bad data")?;
    let original = fs::read(&library_file)?;
    let report = discover_from(&[steam.clone(), secondary.clone(), steam], &[]);
    let names: Vec<_> = report.games.iter().map(|game| game.name.as_str()).collect();
    assert_eq!(
        names,
        ["Game thư viện chính", "Game thư viện cũ", "Game ổ phụ"]
    );
    assert!(report
        .games
        .iter()
        .all(|game| game.launcher == Launcher::Steam));
    assert_eq!(
        report.games[2].directory,
        secondary.join("steamapps/common/Bản thử").canonicalize()?
    );
    assert_eq!(report.unreadable, 2);
    assert_eq!(fs::read(library_file)?, original);
    Ok(())
}

#[test]
fn discovers_epic_game_and_filters_missing_incomplete_and_addon_entries() -> Result<()> {
    use game_asset_studio::installed_games::{discover_from, Launcher};
    let temp = tempfile::tempdir()?;
    let manifests = temp.path().join("Metadata");
    let install = temp.path().join("Game Tiếng Việt");
    fs::create_dir(&manifests)?;
    fs::create_dir(&install)?;
    let item = json!({
        "DisplayName": "Game Tiếng Việt",
        "InstallLocation": install,
        "AppName": "Main",
        "MainGameAppName": "",
        "bIsIncompleteInstall": false
    });
    let mut normal = vec![0xef, 0xbb, 0xbf];
    normal.extend(serde_json::to_vec(&item)?);
    fs::write(manifests.join("a.ITEM"), &normal)?;
    fs::write(manifests.join("b.item"), &normal)?;
    let mut addon = item.clone();
    addon["AppName"] = json!("Dlc");
    addon["MainGameAppName"] = json!("Main");
    fs::write(manifests.join("addon.item"), serde_json::to_vec(&addon)?)?;
    let mut incomplete = item.clone();
    incomplete["bIsIncompleteInstall"] = json!(true);
    fs::write(
        manifests.join("incomplete.item"),
        serde_json::to_vec(&incomplete)?,
    )?;
    let mut missing = item;
    missing["InstallLocation"] = json!(temp.path().join("missing"));
    fs::write(
        manifests.join("missing.item"),
        serde_json::to_vec(&missing)?,
    )?;
    fs::write(manifests.join("corrupt.item"), b"[invalid")?;
    let report = discover_from(&[], std::slice::from_ref(&manifests));
    assert_eq!(report.unreadable, 1);
    assert_eq!(report.games.len(), 1);
    assert_eq!(report.games[0].name, "Game Tiếng Việt");
    assert_eq!(report.games[0].launcher, Launcher::Epic);
    assert_eq!(report.games[0].directory, install.canonicalize()?);
    assert_eq!(fs::read(manifests.join("a.ITEM"))?, normal);
    Ok(())
}

fn wav_u8(channels: u16, samples: &[u8]) -> Vec<u8> {
    assert_eq!(samples.len() % 2, 0);
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + samples.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(channels.to_le_bytes());
    wav.extend(8000u32.to_le_bytes());
    wav.extend((8000u32 * u32::from(channels)).to_le_bytes());
    wav.extend(channels.to_le_bytes());
    wav.extend(8u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((samples.len() as u32).to_le_bytes());
    wav.extend(samples);
    wav
}

#[test]
fn audio_from_zip_exports_interleaved_pcm_and_preserves_original() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let original = wav_u8(2, &[0, 255, 128, 192]);
    let archive = temp.path().join("audio.zip");
    let mut zip = ZipWriter::new(File::create(&archive)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("sound/buoc-chan.wav", options)?;
    zip.write_all(&original)?;
    zip.finish()?;
    let db = catalog::database(&temp.path().join("audio.sqlite3"))?;
    let (assets, _) = scan(vec![archive], &db)?;
    let asset = assets
        .iter()
        .find(|asset| asset.group == Group::Audio)
        .unwrap();
    for format in [Format::Wav, Format::Original] {
        let target = jobs::output_dir(temp.path())?;
        let job = Job::Export {
            target: target.clone(),
            assets: vec![asset.clone()],
            format,
        };
        jobs::execute(&db, &job, &Control::default(), |_| {})?;
        let manifest = read_json(&target.join("manifest.json"))?;
        let row = &manifest["assets"][0];
        assert!(row["error"].is_null());
        let output = fs::read(target.join(row["path"].as_str().unwrap()))?;
        if format == Format::Wav {
            assert_eq!(&output[12..16], b"fmt ");
            assert_eq!(&output[20..24], &[1, 0, 2, 0]);
            assert_eq!(&output[24..28], &8000u32.to_le_bytes());
            assert_eq!(&output[34..36], &16u16.to_le_bytes());
            assert_eq!(&output[40..44], &8u32.to_le_bytes());
            assert_eq!(&output[44..], &[0, 128, 0, 127, 0, 0, 0, 64]);
        } else {
            assert_eq!(output, original);
        }
    }
    assert_eq!(source::bytes(asset, 1024)?, original);
    Ok(())
}

#[test]
fn unity_audioclip_reads_external_fsb5_pcm_without_changing_source() -> Result<()> {
    use game_asset_studio::media::audio;
    let temp = tempfile::tempdir()?;
    let mut clip = Vec::new();
    let write_name = |dest: &mut Vec<u8>, text: &str| {
        dest.extend((text.len() as u32).to_le_bytes());
        dest.extend(text.as_bytes());
        dest.resize(dest.len().next_multiple_of(4), 0);
    };
    let pcm = [0, 128, 255, 127, 0, 16, 0, 224];
    let mut fsb = b"FSB5".to_vec();
    for value in [1u32, 1, 8, 0, pcm.len() as u32, 2, 0, 0] {
        fsb.extend(value.to_le_bytes());
    }
    fsb.extend([0; 24]);
    let sample_header = (2u64 << 34) | (1u64 << 5) | (8u64 << 1);
    fsb.extend(sample_header.to_le_bytes());
    fsb.extend(pcm);
    write_name(&mut clip, "Test PCM");
    for field in [0u32, 2, 44_100, 16, 0, 0, 0, 0] {
        clip.extend(field.to_le_bytes());
    }
    write_name(&mut clip, "clip.resource");
    clip.extend(4u64.to_le_bytes());
    clip.extend((fsb.len() as u64).to_le_bytes());
    clip.extend(0u32.to_le_bytes());
    let root = temp.path().join("clip.assets");
    fs::write(
        &root,
        serialized_fixture::pack(22, false, false, &[(83, 9, &clip)]),
    )?;
    let stream = temp.path().join("clip.resource");
    let mut prefixed = vec![9; 4];
    prefixed.extend(fsb);
    fs::write(&stream, &prefixed)?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (assets, _) = scan(vec![root], &db)?;
    let audio = assets
        .iter()
        .find(|asset| asset.format == "UNITY AUDIOCLIP")
        .unwrap();
    let pcm_data = audio::decode(audio, false, || Ok(()))?;
    assert_eq!((pcm_data.sample_rate(), pcm_data.channels()), (44_100, 2));
    let mut result = Vec::new();
    pcm_data.write_wav(&mut result)?;
    assert_eq!(&result[44..], &pcm);
    assert_eq!(fs::read(&stream)?, prefixed);
    let mut corrupted = prefixed;
    corrupted[4 + 24..4 + 28].copy_from_slice(&15u32.to_le_bytes());
    fs::write(stream, corrupted)?;
    assert!(audio::decode(audio, false, || Ok(())).is_err());
    Ok(())
}

#[test]
fn audio_preview_is_bounded_and_does_not_truncate_wav_export() -> Result<()> {
    use game_asset_studio::media::audio::{self, PREVIEW_SECONDS};
    let temp = tempfile::tempdir()?;
    let full = temp.path().join("long.wav");
    fs::write(&full, wav_u8(1, &vec![192; 21 * 8000]))?;
    let bad = temp.path().join("bad.wav");
    fs::write(&bad, &wav_u8(1, &[192; 8])[..45])?;
    let db = catalog::database(&temp.path().join("audio.sqlite3"))?;
    let (assets, _) = scan(vec![full, bad], &db)?;
    let full = assets
        .iter()
        .find(|asset| asset.name == "long.wav")
        .unwrap();
    let preview = audio::decode(full, true, || Ok(()))?;
    assert!(preview.clipped_preview);
    assert_eq!(preview.channels(), 1);
    assert_eq!(preview.sample_rate(), 8000);
    assert_eq!(
        preview.duration(),
        std::time::Duration::from_secs(PREVIEW_SECONDS.into())
    );
    let complete = audio::decode(full, false, || Ok(()))?;
    assert!(!complete.clipped_preview);
    assert_eq!(complete.duration(), std::time::Duration::from_secs(21));
    let bad = assets.iter().find(|asset| asset.name == "bad.wav").unwrap();
    let error = audio::decode(bad, false, || Ok(())).err().unwrap();
    assert!(error.to_string().contains("bị cắt ngắn"));
    assert_eq!(
        source::detect(&[0xff, 0xfb, 0x90, 0x64], "mp3").0,
        Group::Audio
    );
    Ok(())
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
            padding: Default::default(),
            clip: Default::default(),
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
fn sprite_clip_exports_only_selected_frames_and_godot_scene() -> Result<()> {
    use game_asset_studio::media::SpriteClip;
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("sheet.png");
    let sheet = RgbaImage::from_fn(6, 4, |x, y| Rgba([x as u8 / 2, y as u8 / 2, 42, 127]));
    sheet.save(&path)?;
    let db = catalog::database(&temp.path().join("sprite.sqlite3"))?;
    let (mut assets, _) = scan(vec![path], &db)?;
    let target = jobs::output_dir(temp.path())?;
    let request = Job::Sprites {
        target: target.clone(),
        asset: Box::new(assets.pop().unwrap()),
        grid: Grid {
            columns: 3,
            rows: 2,
            fps: 8,
        },
        padding: Default::default(),
        clip: SpriteClip {
            name: "Chém \"mạnh\"".to_owned(),
            frames: Some([3, 4]),
            play_once: true,
            godot: true,
            ..Default::default()
        },
    };
    let mut old_job = serde_json::to_value(&request)?;
    let old_fields = old_job["Sprites"].as_object_mut().unwrap();
    old_fields.remove("clip");
    old_fields.remove("padding");
    let Job::Sprites { clip, padding, .. } = serde_json::from_value(old_job)? else {
        unreachable!()
    };
    assert_eq!(clip.frame_range(6)?, 0..6);
    assert!(!clip.godot);
    assert_eq!(padding, Default::default());
    for frames in [Some([0, 1]), Some([3, 2]), Some([5, 7])] {
        assert!(SpriteClip {
            frames,
            ..SpriteClip::default()
        }
        .frame_range(6)
        .is_err());
    }

    for _ in 0..2 {
        let summary = jobs::execute(&db, &request, &Control::default(), |_| {})?;
        assert_eq!(summary.progress.done, 2);
    }
    let manifest = read_json(&target.join("manifest.json"))?;
    assert_eq!(manifest["clip"], json!("Chém \"mạnh\""));
    assert_eq!(manifest["loop"], json!(false));
    assert_eq!(manifest["frames"].as_array().unwrap().len(), 2);
    assert_eq!(manifest["frames"][0]["source_rect"], json!([4, 0, 2, 2]));
    assert_eq!(manifest["frames"][1]["source_rect"], json!([0, 2, 2, 2]));
    assert_eq!(manifest["frames"][0]["source_index"], 2);
    assert_eq!(manifest["frames"][1]["time_seconds"], 0.125);
    assert_eq!(
        *image::open(target.join("Animations/frame-00000.png"))?
            .to_rgba8()
            .get_pixel(0, 0),
        Rgba([2, 0, 42, 127])
    );
    assert_eq!(
        *image::open(target.join("Animations/frame-00001.png"))?
            .to_rgba8()
            .get_pixel(0, 0),
        Rgba([0, 1, 42, 127])
    );
    let tres =
        fs::read_to_string(target.join(manifest["godot"]["sprite_frames"].as_str().unwrap()))?;
    assert!(tres.contains("Animations/frame-00001.png"));
    assert!(!tres.contains("Animations/frame-00002.png"));
    assert!(tres.contains("\"loop\": false"));
    assert!(tres.contains("\"speed\": 8.0"));
    let scene = fs::read_to_string(target.join(manifest["godot"]["scene"].as_str().unwrap()))?;
    assert!(scene.contains("path=\"SpriteFrames.tres\""));
    assert!(scene.contains("offset = Vector2(0, -1)"));
    Ok(())
}

#[test]
fn godot_sprite_batch_reuses_overlapping_frames_and_keeps_clip_settings() -> Result<()> {
    use game_asset_studio::media::{NamedSpriteClip, SpriteClip};
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("sheet.png");
    RgbaImage::from_fn(8, 2, |x, _| Rgba([x as u8, 0, 0, 127])).save(&path)?;
    let db = catalog::database(&temp.path().join("sprite-batch.sqlite3"))?;
    let (mut assets, _) = scan(vec![path], &db)?;
    let asset = Box::new(assets.pop().unwrap());
    let target = jobs::output_dir(temp.path())?;
    let grid = Grid {
        columns: 4,
        rows: 1,
        fps: 10,
    };
    let clips = vec![
        NamedSpriteClip {
            clip: SpriteClip {
                name: "idle".into(),
                frames: Some([2, 3]),
                ..Default::default()
            },
            fps: 6,
        },
        NamedSpriteClip {
            clip: SpriteClip {
                name: "đánh".into(),
                frames: Some([3, 4]),
                play_once: true,
                ..Default::default()
            },
            fps: 12,
        },
    ];
    let task = Job::GodotSpriteBatch {
        target: target.clone(),
        asset: asset.clone(),
        grid,
        padding: Default::default(),
        clips: clips.clone(),
        atlas: false,
        atlas_page_size: None,
    };
    let saved = serde_json::to_value(&task)?;
    assert!(saved["GodotSpriteBatch"].get("atlas").is_none());
    let task = serde_json::from_value(saved)?;
    for _ in 0..2 {
        let summary = jobs::execute(&db, &task, &Control::default(), |_| {})?;
        assert_eq!(summary.progress.done, 3);
    }
    let manifest = read_json(&target.join("manifest.json"))?;
    assert_eq!(manifest["schema_version"], 2);
    assert_eq!(manifest["frames"].as_array().unwrap().len(), 3);
    assert_eq!(
        manifest["clips"][0],
        json!({"name": "idle", "fps": 6, "loop": true, "source_indices": [1, 2]})
    );
    assert_eq!(
        manifest["clips"][1],
        json!({"name": "đánh", "fps": 12, "loop": false, "source_indices": [2, 3]})
    );
    assert!(!target.join("Animations/frame-00000.png").exists());
    assert_eq!(
        *image::open(target.join("Animations/frame-00002.png"))?
            .to_rgba8()
            .get_pixel(0, 0),
        Rgba([4, 0, 0, 127])
    );
    let resource = fs::read_to_string(target.join("SpriteFrames.tres"))?;
    assert_eq!(resource.matches("[ext_resource").count(), 3);
    assert_eq!(resource.matches("ExtResource(\"3\")").count(), 2);
    assert!(resource.contains("\"name\": &\"đánh\""));
    let scene = fs::read_to_string(target.join("AnimatedSprite2D.tscn"))?;
    assert!(scene.contains("animation = &\"idle\""));
    assert!(scene.contains("offset = Vector2(0, -1)"));

    let invalid_target = jobs::output_dir(temp.path())?;
    let mut duplicates = clips;
    duplicates[1].clip.name = " idle ".into();
    let invalid = Job::GodotSpriteBatch {
        target: invalid_target.clone(),
        asset,
        grid,
        padding: Default::default(),
        clips: duplicates,
        atlas: false,
        atlas_page_size: None,
    };
    assert!(jobs::execute(&db, &invalid, &Control::default(), |_| {}).is_err());
    assert!(!invalid_target.join("Animations").exists());
    Ok(())
}

#[test]
fn godot_atlas_packs_only_used_frames_and_preserves_pixels_and_order() -> Result<()> {
    use game_asset_studio::media::{GridPadding, NamedSpriteClip, SpriteClip, SpriteOrder};

    let temp = tempfile::tempdir()?;
    let input = RgbaImage::from_fn(13, 7, |x, y| {
        Rgba([x as u8, y as u8, 17, if (x + y) % 3 == 0 { 0 } else { 127 }])
    });
    let source = temp.path().join("input.png");
    input.save(&source)?;
    let db = catalog::database(&temp.path().join("godot-atlas.sqlite3"))?;
    let (mut assets, _) = scan(vec![source], &db)?;
    let target = jobs::output_dir(temp.path())?;
    let grid = Grid {
        columns: 4,
        rows: 2,
        fps: 10,
    };
    let padding = GridPadding {
        left: 1,
        right: 1,
        top: 1,
        bottom: 1,
        gap_x: 1,
        gap_y: 1,
    };
    let task = Job::GodotSpriteBatch {
        target: target.clone(),
        asset: Box::new(assets.pop().unwrap()),
        grid,
        padding,
        atlas: true,
        atlas_page_size: None,
        clips: vec![
            NamedSpriteClip {
                fps: 6,
                clip: SpriteClip {
                    name: "lùi".into(),
                    frames: Some([2, 5]),
                    order: SpriteOrder::Reverse,
                    ..Default::default()
                },
            },
            NamedSpriteClip {
                fps: 12,
                clip: SpriteClip {
                    name: "đánh".into(),
                    frames: Some([4, 6]),
                    order: SpriteOrder::PingPong,
                    play_once: true,
                    ..Default::default()
                },
            },
        ],
    };
    for _ in 0..2 {
        let summary = jobs::execute(&db, &task, &Control::default(), |_| {})?;
        assert_eq!(summary.progress.done, 5);
        assert_eq!(
            summary.progress.bytes,
            fs::metadata(target.join("SpriteAtlas.png"))?.len()
        );
    }
    assert!(!target.join("Animations").exists());
    let manifest = read_json(&target.join("manifest.json"))?;
    assert_eq!(manifest["schema_version"], 3);
    assert_eq!(manifest["clips"][0]["source_indices"], json!([4, 3, 2, 1]));
    assert_eq!(
        manifest["clips"][1]["source_indices"],
        json!([3, 4, 5, 4, 3])
    );
    let expected = grid.frames_with_padding(input.width(), input.height(), padding)?;
    let atlas = image::open(target.join("SpriteAtlas.png"))?.into_rgba8();
    assert_eq!(manifest["atlas"]["path"], "SpriteAtlas.png");
    assert_eq!(manifest["atlas"]["width"], atlas.width());
    assert_eq!(manifest["atlas"]["height"], atlas.height());
    let records = manifest["frames"].as_array().unwrap();
    assert_eq!(records.len(), 5);
    let mut locations = std::collections::BTreeSet::new();
    for (index, entry) in (1usize..=5).zip(records) {
        assert_eq!(entry["source_index"], index);
        assert_eq!(entry["pivot"], json!([1.0, 2]));
        let [x, y, w, h]: [u32; 4] = serde_json::from_value(entry["atlas_rect"].clone())?;
        assert!(locations.insert((x, y)));
        assert_eq!(
            image::imageops::crop_imm(&atlas, x, y, w, h).to_image(),
            game_asset_studio::media::frame_image(&input, expected[index])
        );
    }
    let resource = fs::read_to_string(target.join("SpriteFrames.tres"))?;
    assert_eq!(resource.matches("[ext_resource").count(), 1);
    assert_eq!(resource.matches("[sub_resource").count(), 5);
    assert_eq!(resource.matches("filter_clip = true").count(), 5);
    assert_eq!(resource.matches("SubResource(\"5\")").count(), 3);
    let restored = jobs::output_dir(temp.path())?;
    let job = Job::ImportAtlas {
        metadata: target.join("manifest.json"),
        target: restored.clone(),
    };
    let summary = jobs::execute(&db, &job, &Control::default(), |_| {})?;
    assert_eq!(summary.progress.done, 5);
    let restored_sheet = image::open(restored.join("Sprite-Atlas.png"))?;
    let restored_setup = catalog::load_sprite_setup(
        &db,
        &summary.imported_asset.unwrap(),
        [restored_sheet.width(), restored_sheet.height()],
    )?
    .unwrap();
    assert_eq!(
        restored_setup.animations[0].clip.order,
        SpriteOrder::Reverse
    );
    assert_eq!(
        restored_setup.animations[1].clip.order,
        SpriteOrder::PingPong
    );
    assert!(restored_setup.animations[1].clip.play_once);
    assert_eq!(restored_setup.animations[1].fps, 12);
    Ok(())
}

#[test]
fn godot_atlas_export_keeps_frames_and_order_across_pages() -> Result<()> {
    use game_asset_studio::media::{NamedSpriteClip, SpriteClip, SpriteOrder};
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("input.png");
    let image = RgbaImage::from_fn(1536, 256, |x, y| {
        Rgba([
            (x / 256) as u8,
            y as u8,
            x as u8,
            if y < 100 { 127 } else { 255 },
        ])
    });
    image.save(&source)?;
    let db = catalog::database(&temp.path().join("paged.sqlite3"))?;
    let (mut assets, _) = scan(vec![source], &db)?;
    let asset = Box::new(assets.pop().unwrap());
    let target = jobs::output_dir(temp.path())?;
    let clips = vec![NamedSpriteClip {
        fps: 8,
        clip: SpriteClip {
            name: "lùi".into(),
            frames: Some([2, 6]),
            order: SpriteOrder::Reverse,
            ..Default::default()
        },
    }];
    let grid = Grid {
        columns: 6,
        rows: 1,
        fps: 8,
    };
    let job = Job::GodotSpriteBatch {
        target: target.clone(),
        asset: asset.clone(),
        grid,
        padding: Default::default(),
        clips: clips.clone(),
        atlas: true,
        atlas_page_size: Some(512),
    };
    for _ in 0..2 {
        let summary = jobs::execute(&db, &job, &Control::default(), |_| {})?;
        assert_eq!(summary.progress.done, 5);
    }
    let manifest = read_json(&target.join("manifest.json"))?;
    assert_eq!(manifest["schema_version"], 4);
    assert_eq!(
        manifest["clips"][0]["source_indices"],
        json!([5, 4, 3, 2, 1])
    );
    let pages = manifest["atlases"].as_array().unwrap();
    assert_eq!(pages.len(), 2);
    assert!(pages
        .iter()
        .all(|page| page["width"].as_u64().unwrap() <= 512
            && page["height"].as_u64().unwrap() <= 512));
    let frames = grid.frames(1536, 256)?;
    for (i, frame) in (1..=5).zip(manifest["frames"].as_array().unwrap()) {
        let path = frame["path"].as_str().unwrap();
        assert_eq!(
            path,
            if i < 5 {
                "SpriteAtlas-001.png"
            } else {
                "SpriteAtlas-002.png"
            }
        );
        let texture = image::open(target.join(path))?.into_rgba8();
        let [x, y, w, h] = serde_json::from_value::<[u32; 4]>(frame["atlas_rect"].clone())?;
        assert_eq!(
            image::imageops::crop_imm(&texture, x, y, w, h).to_image(),
            game_asset_studio::media::frame_image(&image, frames[i])
        );
    }
    let tres = fs::read_to_string(target.join("SpriteFrames.tres"))?;
    assert!(tres.contains("id=\"6\"]\natlas = ExtResource(\"atlas_2\")"));
    let restored = jobs::output_dir(temp.path())?;
    let import = Job::ImportAtlas {
        metadata: target.join("manifest.json"),
        target: restored.clone(),
    };
    let summary = jobs::execute(&db, &import, &Control::default(), |_| {})?;
    let output = image::open(restored.join("Sprite-Atlas.png"))?.into_rgba8();
    let setup = catalog::load_sprite_setup(
        &db,
        &summary.imported_asset.unwrap(),
        [output.width(), output.height()],
    )?
    .unwrap();
    let restored_cells = setup.grid.frames(output.width(), output.height())?;
    let restored_clip = &setup.animations[0];
    assert_eq!(restored_clip.clip.name, "lùi");
    assert_eq!(restored_clip.fps, 8);
    assert_eq!(
        restored_clip
            .clip
            .sequence(restored_cells.len() as u32)?
            .indices()
            .collect::<Vec<_>>(),
        [4, 3, 2, 1, 0]
    );
    for (slot, frame) in frames[1..=5].iter().enumerate() {
        assert_eq!(
            game_asset_studio::media::frame_image(&output, restored_cells[slot]),
            game_asset_studio::media::frame_image(&image, *frame)
        );
    }
    let invalid = jobs::output_dir(temp.path())?;
    fs::copy(
        target.join("SpriteAtlas-001.png"),
        target.join("SpriteAtlas-002.png"),
    )?;
    let import = Job::ImportAtlas {
        metadata: target.join("manifest.json"),
        target: invalid.clone(),
    };
    let error = jobs::execute(&db, &import, &Control::default(), |_| {}).unwrap_err();
    assert!(error.to_string().contains("SHA-256"));
    assert!(!invalid.join("Sprite-Atlas.png").exists());
    let too_small = jobs::output_dir(temp.path())?;
    let job = Job::GodotSpriteBatch {
        target: too_small.clone(),
        asset,
        grid: Grid { columns: 2, ..grid },
        padding: Default::default(),
        clips: vec![NamedSpriteClip {
            fps: 8,
            clip: SpriteClip {
                name: "wide".into(),
                ..Default::default()
            },
        }],
        atlas: true,
        atlas_page_size: Some(512),
    };
    let error = jobs::execute(&db, &job, &Control::default(), |_| {}).unwrap_err();
    assert!(error.to_string().contains("768 × 256 px"));
    assert_eq!(fs::read_dir(&too_small)?.count(), 0);
    Ok(())
}

#[test]
fn sprites_export_reverse_order_and_ping_pong_endpoints() -> Result<()> {
    use game_asset_studio::media::{SpriteClip, SpriteOrder};

    let old: SpriteClip = serde_json::from_value(json!({"frames": [2, 4]}))?;
    assert_eq!(old.sequence(4)?.indices().collect::<Vec<_>>(), [1, 2, 3]);
    let mut clip = SpriteClip {
        order: SpriteOrder::PingPong,
        ..old
    };
    assert_eq!(
        clip.sequence(4)?.indices().collect::<Vec<_>>(),
        [1, 2, 3, 2]
    );
    clip.play_once = true;
    assert_eq!(
        clip.sequence(4)?.indices().collect::<Vec<_>>(),
        [1, 2, 3, 2, 1]
    );
    clip.frames = Some([2, 2]);
    assert_eq!(clip.sequence(4)?.indices().collect::<Vec<_>>(), [1]);
    clip.frames = Some([2, 3]);
    clip.play_once = false;
    assert_eq!(clip.sequence(4)?.indices().collect::<Vec<_>>(), [1, 2]);

    let temp = tempfile::tempdir()?;
    let path = temp.path().join("sheet.png");
    RgbaImage::from_fn(8, 2, |x, _| Rgba([x as u8, 0, 0, 127])).save(&path)?;
    let db = catalog::database(&temp.path().join("sprite-order.sqlite3"))?;
    let (mut assets, _) = scan(vec![path], &db)?;
    let target = jobs::output_dir(temp.path())?;
    let task = Job::Sprites {
        target: target.clone(),
        asset: Box::new(assets.pop().unwrap()),
        grid: Grid::default(),
        padding: Default::default(),
        clip: SpriteClip {
            order: SpriteOrder::Reverse,
            godot: true,
            ..Default::default()
        },
    };
    let summary = jobs::execute(&db, &task, &Control::default(), |_| {})?;
    assert_eq!(summary.progress.done, 4);
    let manifest = read_json(&target.join("manifest.json"))?;
    assert_eq!(manifest["playback_order"], "reverse");
    for (index, entry) in manifest["frames"].as_array().unwrap().iter().enumerate() {
        assert_eq!(entry["index"], index);
        assert_eq!(entry["source_index"], 3 - index);
        let path = target.join(entry["path"].as_str().unwrap());
        assert_eq!(
            image::open(path)?.into_rgba8().get_pixel(0, 0).0,
            [(6 - 2 * index) as u8, 0, 0, 127]
        );
    }
    Ok(())
}

#[test]
fn texturepacker_atlas_restores_rotated_trimmed_and_untrimmed_frames() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let texture = temp.path().join("packed.png");
    let metadata = temp.path().join("packed.json");
    let original = RgbaImage::from_fn(2, 3, |x, y| Rgba([(x + 2 * y) as u8, 40, 80, 128]));
    let mut packed = RgbaImage::new(4, 2);
    image::imageops::replace(&mut packed, &image::imageops::rotate90(&original), 0, 0);
    packed.put_pixel(3, 0, Rgba([8, 9, 10, 255]));
    packed.save(&texture)?;
    let original_file = fs::read(&texture)?;
    let rotated = json!({
        "frame": {"x":0,"y":0,"w":3,"h":2}, "rotated":true, "trimmed":true,
        "spriteSourceSize":{"x":1,"y":1,"w":2,"h":3}, "sourceSize":{"w":4,"h":5}
    });
    let plain = json!({"frame":{"x":3,"y":0,"w":1,"h":2}});
    let db = catalog::database(&temp.path().join("atlas.sqlite3"))?;

    for hash in [false, true] {
        let mut logical_rotated = rotated.clone();
        logical_rotated["frame"]["w"] = json!(2);
        logical_rotated["frame"]["h"] = json!(3);
        let frames = if hash {
            json!({"z-turned":logical_rotated, "a-plain":plain})
        } else {
            let mut rotated = rotated.clone();
            rotated["filename"] = json!("z-turned");
            let mut plain = plain.clone();
            plain["filename"] = json!("a-plain");
            json!([rotated, plain])
        };
        fs::write(
            &metadata,
            serde_json::to_vec(&json!({
                "frames":frames, "meta":{"image":"packed.png","size":{"w":4,"h":2}}
            }))?,
        )?;
        let target = jobs::output_dir(temp.path())?;
        let job = Job::ImportAtlas {
            metadata: metadata.clone(),
            target: target.clone(),
        };
        let first = jobs::execute(&db, &job, &Control::default(), |_| {})?;
        assert_eq!(first.progress.done, 2);
        let id = first.imported_asset.unwrap();
        let sheet = image::open(target.join("Sprite-Atlas.png"))?.into_rgba8();
        let size = [sheet.width(), sheet.height()];
        let mut setup = catalog::load_sprite_setup(&db, &id, size)?.unwrap();
        assert_eq!(setup.clip.frames, Some([1, 2]));
        let mapping = read_json(&target.join("atlas-frames.json"))?;
        let selected = if hash { 1 } else { 0 };
        assert_eq!(mapping["frames"][selected]["name"], "z-turned");
        assert_eq!(mapping["frames"][selected]["packed"]["w"], 3);
        let cells = setup.grid.frames(size[0], size[1])?;
        let restored = game_asset_studio::media::frame_image(&sheet, cells[selected]);
        assert_eq!(restored.dimensions(), (4, 5));
        assert_eq!(
            image::imageops::crop_imm(&restored, 1, 1, 2, 3).to_image(),
            original
        );
        assert_eq!(*restored.get_pixel(0, 0), Rgba([0, 0, 0, 0]));
        let plain = game_asset_studio::media::frame_image(&sheet, cells[1 - selected]);
        assert_eq!(*plain.get_pixel(1, 3), Rgba([8, 9, 10, 255]));
        setup.grid.fps = 14;
        catalog::save_sprite_setup(&db, &id, size, setup)?;
        let retry = jobs::execute(&db, &job, &Control::default(), |_| {})?;
        assert_eq!(retry.imported_asset.as_deref(), Some(id.as_str()));
        assert_eq!(
            catalog::load_sprite_setup(&db, &id, size)?
                .unwrap()
                .grid
                .fps,
            14
        );
        assert_eq!(fs::read(&texture)?, original_file);
    }

    let frames = json!({"sprite": rotated});
    for (image, x) in [("../packed.png", 0), ("packed.png", u32::MAX)] {
        let mut bad = json!({"frames":frames,"meta":{"image":image}});
        bad["frames"]["sprite"]["frame"]["x"] = json!(x);
        fs::write(&metadata, serde_json::to_vec(&bad)?)?;
        let target = jobs::output_dir(temp.path())?;
        let job = Job::ImportAtlas {
            metadata: metadata.clone(),
            target: target.clone(),
        };
        assert!(jobs::execute(&db, &job, &Control::default(), |_| {}).is_err());
        assert!(!target.join("Sprite-Atlas.png").exists());
    }
    assert_eq!(catalog::assets(&db)?.len(), 2);
    Ok(())
}

#[test]
fn texturepacker_polygon_import_masks_neighbor_pixels_and_preserves_rotation() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let metadata = temp.path().join("polygon.json");
    let poison = Rgba([255, 0, 255, 255]);
    let red = Rgba([255, 0, 0, 127]);
    let green = Rgba([0, 255, 0, 63]);
    let blue = Rgba([0, 0, 255, 255]);
    let mut texture = RgbaImage::from_pixel(2, 3, poison);
    texture.put_pixel(1, 0, red);
    texture.put_pixel(0, 0, green);
    texture.put_pixel(1, 1, blue);
    texture.save(temp.path().join("polygon.png"))?;
    let mut polygon = json!({
        "filename":"triangle","frame":{"x":0,"y":0,"w":2,"h":3},
        "rotated":true,"trimmed":true,
        "spriteSourceSize":{"x":1,"y":1,"w":3,"h":2},"sourceSize":{"w":5,"h":4},
        "vertices":[[1,1],[4,1],[1,3]],"verticesUV":[[2,0],[2,3],[0,0]],
        "triangles":[[2,1,0]]
    });
    let db = catalog::database(&temp.path().join("polygon.sqlite3"))?;
    for hash in [false, true] {
        let frames = if hash {
            json!({"triangle":polygon})
        } else {
            json!([polygon])
        };
        fs::write(
            &metadata,
            serde_json::to_vec(&json!({"frames":frames,"meta":{"image":"polygon.png"}}))?,
        )?;
        let target = jobs::output_dir(temp.path())?;
        jobs::execute(
            &db,
            &Job::ImportAtlas {
                metadata: metadata.clone(),
                target: target.clone(),
            },
            &Control::default(),
            |_| {},
        )?;
        let restored = image::open(target.join("Sprite-Atlas.png"))?.into_rgba8();
        let mut expected = RgbaImage::new(5, 4);
        expected.put_pixel(1, 1, red);
        expected.put_pixel(1, 2, green);
        expected.put_pixel(2, 1, blue);
        assert_eq!(restored, expected);
        let records = read_json(&target.join("atlas-frames.json"))?;
        assert_eq!(records["frames"][0]["polygon"], true);
    }
    for (key, invalid, message) in [
        ("triangles", json!([[0, 1, 3]]), "chỉ số tam giác"),
        (
            "verticesUV",
            json!([[2, 0], [3, 3], [0, 0]]),
            "nằm ngoài trang",
        ),
        ("triangles", json!([[0, 0, 2]]), "Tam giác suy biến"),
    ] {
        let original = std::mem::replace(&mut polygon[key], invalid);
        fs::write(
            &metadata,
            serde_json::to_vec(&json!({"frames":[polygon],"meta":{"image":"polygon.png"}}))?,
        )?;
        let target = jobs::output_dir(temp.path())?;
        let error = jobs::execute(
            &db,
            &Job::ImportAtlas {
                metadata: metadata.clone(),
                target: target.clone(),
            },
            &Control::default(),
            |_| {},
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains(message), "{error:#}");
        assert!(!target.join("Sprite-Atlas.png").exists());
        polygon[key] = original;
    }
    Ok(())
}

#[test]
fn texturepacker_linked_pages_load_once_and_keep_rotation_and_alpha() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("a.json");
    let frame = json!({"frame":{"x":0,"y":0,"w":1,"h":2},"rotated":true,
        "spriteSourceSize":{"x":0,"y":0,"w":2,"h":1},"sourceSize":{"w":2,"h":1}});
    let first =
        json!({"frames":{"a":frame},"meta":{"image":"a.png","related_multi_packs":["b.json"]}});
    let next =
        json!({"frames":{"b":frame},"meta":{"image":"b.png","related_multi_packs":["a.json"]}});
    fs::write(&root, serde_json::to_vec(&first)?)?;
    fs::write(temp.path().join("b.json"), serde_json::to_vec(&next)?)?;
    RgbaImage::from_fn(1, 2, |_, y| Rgba([10, y as u8, 0, 127])).save(temp.path().join("a.png"))?;
    RgbaImage::from_fn(1, 2, |_, y| Rgba([90, y as u8, 0, 63])).save(temp.path().join("b.png"))?;
    let db = catalog::database(&temp.path().join("multi.sqlite3"))?;
    let target = jobs::output_dir(temp.path())?;
    let job = Job::ImportAtlas {
        metadata: root.clone(),
        target: target.clone(),
    };
    let summary = jobs::execute(&db, &job, &Control::default(), |_| {})?;
    assert_eq!(summary.progress.done, 2);
    let image = image::open(target.join("Sprite-Atlas.png"))?.into_rgba8();
    let size = [image.width(), image.height()];
    let setup = catalog::load_sprite_setup(&db, &summary.imported_asset.unwrap(), size)?.unwrap();
    let cells = setup.grid.frames(size[0], size[1])?;
    for (index, rgba) in [[10, 0, 0, 127], [90, 0, 0, 63]].into_iter().enumerate() {
        let pixels = game_asset_studio::media::frame_image(&image, cells[index]);
        assert_eq!(pixels.get_pixel(0, 0).0, rgba);
        assert_eq!(pixels.get_pixel(1, 0).0[1], 1);
    }
    let records = read_json(&target.join("atlas-frames.json"))?;
    assert_eq!(records["frames"][0]["page"], "a.png");
    assert_eq!(records["frames"][1]["page"], "b.png");

    let mut unsafe_file = first;
    unsafe_file["meta"]["related_multi_packs"] = json!(["../b.json"]);
    fs::write(&root, serde_json::to_vec(&unsafe_file)?)?;
    let target = jobs::output_dir(temp.path())?;
    let job = Job::ImportAtlas {
        metadata: root,
        target: target.clone(),
    };
    assert!(jobs::execute(&db, &job, &Control::default(), |_| {}).is_err());
    assert!(!target.join("Sprite-Atlas.png").exists());
    Ok(())
}

#[test]
fn sprite_padding_excludes_asymmetric_margins_and_gaps_from_all_exports() -> Result<()> {
    use game_asset_studio::media::{Frame, GridPadding, NamedSpriteClip, SpriteClip};
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("sheet-with-gaps.png");
    let grid = Grid {
        columns: 2,
        rows: 2,
        fps: 8,
    };
    let padding = GridPadding {
        left: 1,
        right: 3,
        top: 2,
        bottom: 1,
        gap_x: 2,
        gap_y: 2,
    };
    let layout = grid.layout(12, 13, padding)?;
    assert_eq!(layout.frame_count(), 4);
    assert_eq!(
        layout.frame(0),
        Some(Frame {
            x: 1,
            y: 2,
            width: 3,
            height: 4
        })
    );
    assert_eq!(
        layout.frame(3),
        Some(Frame {
            x: 6,
            y: 8,
            width: 3,
            height: 4
        })
    );
    assert_eq!(layout.frame(4), None);
    assert!(grid.layout(11, 13, padding).is_err());
    assert!(grid.layout(5, 13, padding).is_err());
    assert!(grid
        .layout(
            12,
            13,
            GridPadding {
                top: u32::MAX,
                ..padding
            }
        )
        .is_err());

    let mut sheet = RgbaImage::from_pixel(12, 13, Rgba([255, 0, 255, 255]));
    for (index, (x, y)) in [(1, 2), (6, 2), (1, 8), (6, 8)].into_iter().enumerate() {
        for dy in 0..4 {
            for dx in 0..3 {
                sheet.put_pixel(
                    x + dx,
                    y + dy,
                    Rgba([index as u8 + 1, dx as u8, dy as u8, 127]),
                );
            }
        }
    }
    sheet.save(&path)?;
    let db = catalog::database(&temp.path().join("padded.sqlite3"))?;
    let (mut assets, _) = scan(vec![path], &db)?;
    let asset = Box::new(assets.pop().unwrap());
    let target = jobs::output_dir(temp.path())?;
    let clip = SpriteClip {
        name: "attack".into(),
        frames: Some([2, 3]),
        ..Default::default()
    };
    let task = Job::Sprites {
        target: target.clone(),
        asset: asset.clone(),
        grid,
        padding,
        clip: clip.clone(),
    };
    let summary = jobs::execute(&db, &task, &Control::default(), |_| {})?;
    assert_eq!(summary.progress.done, 2);
    let manifest = read_json(&target.join("manifest.json"))?;
    assert_eq!(manifest["padding"], json!(padding));
    assert_eq!(manifest["frames"][0]["source_rect"], json!([6, 2, 3, 4]));
    assert_eq!(manifest["frames"][1]["source_rect"], json!([1, 8, 3, 4]));
    let output = image::open(target.join("Animations/frame-00001.png"))?.to_rgba8();
    assert_eq!(output.dimensions(), (3, 4));
    assert_eq!(*output.get_pixel(2, 3), Rgba([3, 2, 3, 127]));

    let batch_root = jobs::output_dir(temp.path())?;
    let batch = Job::GodotSpriteBatch {
        target: batch_root.clone(),
        asset,
        grid,
        padding,
        atlas: false,
        atlas_page_size: None,
        clips: vec![
            NamedSpriteClip { clip, fps: 8 },
            NamedSpriteClip {
                clip: SpriteClip {
                    name: "run".into(),
                    frames: Some([3, 4]),
                    ..Default::default()
                },
                fps: 10,
            },
        ],
    };
    let summary = jobs::execute(&db, &batch, &Control::default(), |_| {})?;
    assert_eq!(summary.progress.done, 3);
    let manifest = read_json(&batch_root.join("manifest.json"))?;
    assert_eq!(manifest["padding"], json!(padding));
    assert_eq!(manifest["frames"][2]["source_rect"], json!([6, 8, 3, 4]));
    assert_eq!(
        *image::open(batch_root.join("Animations/frame-00003.png"))?
            .to_rgba8()
            .get_pixel(0, 0),
        Rgba([4, 0, 0, 127])
    );
    Ok(())
}

#[test]
fn sprite_setup_is_saved_per_asset_and_survives_reopening() -> Result<()> {
    use game_asset_studio::media::{GridPadding, NamedSpriteClip, SpriteClip, SpriteSetup};

    let temp = tempfile::tempdir()?;
    let db_path = temp.path().join("sprite-presets.sqlite3");
    let db = catalog::database(&db_path)?;
    let setup = SpriteSetup {
        grid: Grid {
            columns: 2,
            rows: 2,
            fps: 16,
        },
        padding: GridPadding {
            left: 1,
            right: 3,
            top: 2,
            bottom: 1,
            gap_x: 2,
            gap_y: 2,
        },
        clip: SpriteClip {
            name: "run".into(),
            frames: Some([2, 3]),
            godot: true,
            ..Default::default()
        },
        animations: vec![NamedSpriteClip {
            clip: SpriteClip {
                name: "attack".into(),
                frames: Some([3, 4]),
                play_once: true,
                ..Default::default()
            },
            fps: 12,
        }],
    };
    catalog::save_sprite_setup(&db, "sprite-a", [12, 13], setup.clone())?;
    catalog::save_sprite_setup(&db, "sprite-b", [8, 8], SpriteSetup::default())?;
    assert!(catalog::load_sprite_setup(&db, "sprite-not-saved", [12, 13])?.is_none());
    assert!(catalog::load_sprite_setup(&db, "sprite-a", [12, 14]).is_err());

    let mut invalid = setup.clone();
    invalid.animations[0].clip.frames = Some([3, 6]);
    assert!(catalog::save_sprite_setup(&db, "sprite-a", [12, 13], invalid).is_err());
    drop(db);

    let reopened = catalog::database(&db_path)?;
    let saved = catalog::load_sprite_setup(&reopened, "sprite-a", [12, 13])?.unwrap();
    assert_eq!(serde_json::to_value(saved)?, serde_json::to_value(setup)?);
    let other = catalog::load_sprite_setup(&reopened, "sprite-b", [8, 8])?.unwrap();
    assert!(other.animations.is_empty());
    assert!(!other.clip.godot);
    assert_eq!(other.padding, GridPadding::default());
    Ok(())
}

#[test]
fn sprite_grid_hit_testing_excludes_margins_gaps_and_outer_edges() -> Result<()> {
    use game_asset_studio::media::GridPadding;
    let grid = Grid {
        columns: 2,
        rows: 2,
        fps: 8,
    };
    let padding = GridPadding {
        left: 1,
        right: 3,
        top: 2,
        bottom: 1,
        gap_x: 2,
        gap_y: 2,
    };
    let layout = grid.layout(12, 13, padding)?;
    for y in 0..=13 {
        for x in 0..=12 {
            let expected = match (x, y) {
                (1..=3, 2..=5) => Some(0),
                (6..=8, 2..=5) => Some(1),
                (1..=3, 8..=11) => Some(2),
                (6..=8, 8..=11) => Some(3),
                _ => None,
            };
            assert_eq!(layout.frame_at(x, y), expected, "pixel ({x}, {y})");
        }
    }

    let one = Grid {
        columns: 1,
        rows: 1,
        fps: 8,
    }
    .layout(
        5,
        5,
        GridPadding {
            gap_x: u32::MAX,
            gap_y: u32::MAX,
            ..Default::default()
        },
    )?;
    assert_eq!(one.frame_at(4, 4), Some(0));
    assert_eq!(one.frame_at(5, 4), None);
    Ok(())
}

#[test]
fn editing_sprite_animation_preserves_order_and_can_restore_the_draft() -> Result<()> {
    use game_asset_studio::media::SpriteSetup;

    let mut setup = SpriteSetup::default();
    for (name, frames, fps) in [
        ("idle", [1, 2], 8),
        ("run", [3, 6], 12),
        ("attack", [7, 10], 16),
    ] {
        setup.clip.name = name.into();
        setup.clip.frames = Some(frames);
        setup.grid.fps = fps;
        setup.save_animation(None)?;
    }

    setup.clip.name = "draft".into();
    setup.clip.frames = Some([2, 5]);
    setup.grid.fps = 10;
    assert!(setup.start_animation_edit(3).is_none());
    let draft = serde_json::to_value(&setup)?;

    let edit = setup.start_animation_edit(1).expect("run is in the set");
    assert_eq!(setup.clip.name, "run");
    assert_eq!(setup.clip.frames, Some([3, 6]));
    assert_eq!(setup.grid.fps, 12);
    setup.clip.name = "temporary".into();
    setup.grid.fps = 20;
    edit.cancel(&mut setup);
    assert_eq!(serde_json::to_value(&setup)?, draft);

    let edit = setup.start_animation_edit(1).expect("run is in the set");
    assert_eq!(setup.checked_animation_name(Some(&edit))?, "run");
    setup.clip.name = " idle ".into();
    assert!(setup.save_animation(Some(&edit)).is_err());
    assert_eq!(
        serde_json::to_value(&setup.animations)?,
        draft["animations"]
    );

    setup.clip.name = " chạy ".into();
    setup.clip.frames = Some([4, 6]);
    setup.clip.play_once = true;
    setup.grid.fps = 18;
    setup.save_animation(Some(&edit))?;
    assert_eq!(setup.animations.len(), 3);
    let saved = &setup.animations[1];
    assert_eq!(saved.clip.name, "chạy");
    assert_eq!(saved.clip.frames, Some([4, 6]));
    assert!(saved.clip.play_once);
    assert_eq!(saved.fps, 18);
    for index in [0, 2] {
        assert_eq!(
            serde_json::to_value(&setup.animations[index])?,
            draft["animations"][index]
        );
    }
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
fn model_morph_targets_follow_node_weights_and_animation_interpolation() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("morph.glb");
    fs::write(&path, rig_fixture::morph_glb())?;
    let db = catalog::database(&temp.path().join("morph.sqlite3"))?;
    let (assets, _) = scan(vec![path], &db)?;
    let model = model::preview(&assets[0])?;
    assert!(model
        .clips()
        .iter()
        .all(|clip| clip.playable && clip.duration == 2.0));

    let points = |clip, time| {
        let mut triangles: Vec<_> = model
            .surface_pose(clip, time, false)
            .surfaces
            .into_iter()
            .map(|part| {
                assert_eq!(part.vertices.len(), 3);
                let [a, c] = [part.vertices[0], part.vertices[2]];
                (
                    a.position[0],
                    (c.position[0] - a.position[0], c.position[1] - a.position[1]),
                )
            })
            .collect();
        triangles.sort_by(|a, b| a.0.total_cmp(&b.0));
        [triangles[0].1, triangles[1].1]
    };
    let expect = |clip, time, expected: (f32, f32)| {
        let [actual, unchanged] = points(clip, time);
        assert!(
            (actual.0 - expected.0 / 4.0).abs() < 1.0e-6,
            "clip {clip:?}, time {time}, actual {actual:?}"
        );
        assert!(
            (actual.1 - expected.1 / 4.0).abs() < 1.0e-6,
            "clip {clip:?}, time {time}, actual {actual:?}"
        );
        assert_eq!(unchanged, (0.0, 0.75));
    };
    expect(None, 0., (0., 2.));
    expect(Some(0), 1., (0.5, 2.));
    expect(Some(1), 1., (1., 1.));
    expect(Some(1), 2., (0., 3.));
    expect(Some(2), 1., (0.5, 3.));

    let target = jobs::output_dir(temp.path())?;
    let job = Job::RenderModelSprites {
        asset: Box::new(assets[0].clone()),
        target: target.clone(),
        options: model::SpriteRenderOptions {
            size: 64,
            fps: 1,
            clip: Some(2),
            looped: false,
            ..Default::default()
        },
        clips: Vec::new(),
    };
    let rendered = jobs::execute(&db, &job, &Control::default(), |_| {})?;
    let sheet = image::open(target.join("Sprite-3D.png"))?.into_rgba8();
    let setup = catalog::load_sprite_setup(
        &db,
        rendered.imported_asset.as_ref().expect("sprite sheet"),
        [sheet.width(), sheet.height()],
    )?
    .expect("sprite setup");
    let frames = setup.grid.frames(sheet.width(), sheet.height())?;
    let start = game_asset_studio::media::frame_image(&sheet, frames[0]);
    let middle = game_asset_studio::media::frame_image(&sheet, frames[1]);
    assert!(start.pixels().any(|pixel| pixel[3] == 255));
    assert!(middle.pixels().any(|pixel| pixel[3] == 255));
    assert_ne!(start, middle);
    Ok(())
}

#[test]
fn model_sprite_job_samples_skinning_and_exports_directional_godot_clips() -> Result<()> {
    use model::SpriteRenderOptions;

    let temp = tempfile::tempdir()?;
    let path = temp.path().join("model.glb");
    let original = rig_fixture::glb(true);
    fs::write(&path, &original)?;
    let db = catalog::database(&temp.path().join("render.sqlite3"))?;
    let (mut assets, _) = scan(vec![path.clone()], &db)?;
    let asset = Box::new(assets.pop().unwrap());
    let target = jobs::output_dir(temp.path())?;
    let options = SpriteRenderOptions {
        directions: 8,
        size: 64,
        fps: 2,
        pitch_degrees: 20,
        clip: Some(0),
        looped: false,
        anchor_node: None,
    };
    let task = Job::RenderModelSprites {
        asset: asset.clone(),
        target: target.clone(),
        options,
        clips: vec![],
    };
    let pending = serde_json::to_value(&task)?;
    assert!(pending["RenderModelSprites"].get("clips").is_none());
    let task = serde_json::from_value(pending)?;
    let summary = jobs::execute(&db, &task, &Control::default(), |_| {})?;
    assert_eq!(summary.progress.done, 40);
    assert_eq!(fs::read(path)?, original);
    let sheet_id = summary.imported_asset.unwrap();
    let manifest = read_json(&target.join("sprite-3d.json"))?;
    assert_eq!(manifest["clip"], "Lift");
    assert_eq!(manifest["sample_seconds"], json!([0.0, 0.5, 1.0, 1.5, 2.0]));
    assert_eq!(
        manifest["directions"][7],
        json!({
            "name":"huong_315", "yaw_degrees":315, "first_frame":36, "last_frame":40
        })
    );
    let sheet = image::open(target.join("Sprite-3D.png"))?.into_rgba8();
    assert_eq!(sheet.dimensions(), (320, 512));
    let setup =
        catalog::load_sprite_setup(&db, &sheet_id, [sheet.width(), sheet.height()])?.unwrap();
    let frames = setup.grid.frames(sheet.width(), sheet.height())?;
    let cell = |index: usize| game_asset_studio::media::frame_image(&sheet, frames[index]);
    let front = cell(0);
    assert_eq!(*front.get_pixel(0, 0), Rgba([0; 4]));
    assert!(front.pixels().any(|pixel| pixel.0 == [241, 43, 50, 255]));
    assert_ne!(front, cell(2));
    assert_ne!(front, cell(5));
    assert!(setup.animations.iter().all(|clip| clip.clip.play_once));

    let rendered_asset = catalog::assets(&db)?
        .into_iter()
        .find(|asset| asset.id == sheet_id)
        .unwrap();
    let godot = jobs::output_dir(temp.path())?;
    let export = Job::GodotSpriteBatch {
        target: godot.clone(),
        asset: Box::new(rendered_asset),
        grid: setup.grid,
        padding: setup.padding,
        clips: setup.animations,
        atlas: false,
        atlas_page_size: None,
    };
    jobs::execute(&db, &export, &Control::default(), |_| {})?;
    let manifest = read_json(&godot.join("manifest.json"))?;
    assert_eq!(
        manifest["clips"][7]["source_indices"],
        json!([35, 36, 37, 38, 39])
    );
    assert_eq!(manifest["clips"][7]["loop"], false);
    assert_eq!(
        image::open(godot.join("Animations/frame-00000.png"))?.into_rgba8(),
        front
    );

    let invalid_output = jobs::output_dir(temp.path())?;
    let invalid = Job::RenderModelSprites {
        asset,
        target: invalid_output.clone(),
        options: SpriteRenderOptions {
            clip: Some(99),
            ..options
        },
        clips: vec![],
    };
    assert!(jobs::execute(&db, &invalid, &Control::default(), |_| {}).is_err());
    assert!(!invalid_output.join("Sprite-3D.png").exists());
    Ok(())
}

#[test]
fn model_sprite_batch_uses_one_camera_and_keeps_each_clip_loop_setting() -> Result<()> {
    use model::{SpriteRenderClip, SpriteRenderOptions};

    let temp = tempfile::tempdir()?;
    let source = temp.path().join("model.glb");
    let mut original = rig_fixture::glb(true);
    // glTF permits duplicate animation names. Keep the GLB chunk length fixed.
    let offset = original
        .windows(6)
        .position(|bytes| bytes == b"\"Turn\"")
        .unwrap();
    original[offset + 1..offset + 5].copy_from_slice(b"Lift");
    fs::write(&source, original)?;
    let db = catalog::database(&temp.path().join("batch.sqlite3"))?;
    let (mut assets, _) = scan(vec![source], &db)?;
    let asset = Box::new(assets.pop().unwrap());
    let target = jobs::output_dir(temp.path())?;
    let options = SpriteRenderOptions {
        size: 64,
        fps: 2,
        ..Default::default()
    };
    let first = SpriteRenderClip {
        index: 0,
        looped: true,
    };
    let second = SpriteRenderClip {
        index: 1,
        looped: false,
    };
    let task = Job::RenderModelSprites {
        asset: asset.clone(),
        target: target.clone(),
        options,
        clips: vec![first, second],
    };
    let result = jobs::execute(&db, &task, &Control::default(), |_| {})?;
    assert_eq!(result.progress.done, 36);
    let manifest = read_json(&target.join("sprite-3d.json"))?;
    assert_eq!(manifest["schema_version"], 2);
    assert_eq!(
        manifest["clips"][0]["sample_seconds"],
        json!([0.0, 0.5, 1.0, 1.5])
    );
    assert_eq!(
        manifest["clips"][1]["sample_seconds"],
        json!([0.0, 0.5, 1.0, 1.5, 2.0])
    );
    assert_eq!(
        manifest["clips"][1]["directions"][0],
        json!({
            "name":"Lift_2_huong_000", "yaw_degrees":0, "first_frame":17, "last_frame":21
        })
    );
    let image = image::open(target.join("Sprite-3D.png"))?.into_rgba8();
    let [width, height] = [image.width(), image.height()];
    let setup =
        catalog::load_sprite_setup(&db, &result.imported_asset.unwrap(), [width, height])?.unwrap();
    let cells = setup.grid.frames(width, height)?;
    let frame = |index: usize| game_asset_studio::media::frame_image(&image, cells[index]);
    assert_eq!(frame(0), frame(16));
    assert_ne!(frame(3), frame(20));
    assert_eq!(setup.animations.len(), 8);
    assert!(!setup.animations[0].clip.play_once);
    assert!(setup.animations[4].clip.play_once);
    let invalid = jobs::output_dir(temp.path())?;
    let duplicate = Job::RenderModelSprites {
        asset: asset.clone(),
        target: invalid.clone(),
        options,
        clips: vec![first, first],
    };
    assert!(jobs::execute(&db, &duplicate, &Control::default(), |_| {}).is_err());
    let excessive = Job::RenderModelSprites {
        asset,
        target: invalid.clone(),
        options: SpriteRenderOptions {
            directions: 8,
            fps: 30,
            ..options
        },
        clips: vec![first, second],
    };
    assert!(jobs::execute(&db, &excessive, &Control::default(), |_| {}).is_err());
    assert!(!invalid.join("Sprite-3D.png").exists());
    Ok(())
}

#[test]
fn model_sprites_remove_root_xz_motion_and_keep_jump_height() -> Result<()> {
    use model::{SpriteRenderClip, SpriteRenderOptions};

    let temp = tempfile::tempdir()?;
    let source = temp.path().join("root.glb");
    let original = rig_fixture::root_motion_glb();
    fs::write(&source, &original)?;
    let db = catalog::database(&temp.path().join("root.sqlite3"))?;
    let (mut assets, _) = scan(vec![source.clone()], &db)?;
    let asset = Box::new(assets.pop().unwrap());
    let options = SpriteRenderOptions {
        size: 64,
        fps: 2,
        pitch_degrees: 0,
        clip: Some(0),
        looped: false,
        ..Default::default()
    };
    for anchor_node in [None, Some(1)] {
        let target = jobs::output_dir(temp.path())?;
        let job = Job::RenderModelSprites {
            asset: asset.clone(),
            target: target.clone(),
            options: SpriteRenderOptions {
                anchor_node,
                ..options
            },
            clips: vec![],
        };
        let summary = jobs::execute(&db, &job, &Control::default(), |_| {})?;
        let manifest = read_json(&target.join("sprite-3d.json"))?;
        let image = image::open(target.join("Sprite-3D.png"))?.into_rgba8();
        let setup = catalog::load_sprite_setup(
            &db,
            &summary.imported_asset.unwrap(),
            [image.width(), image.height()],
        )?
        .unwrap();
        let cells = setup.grid.frames(image.width(), image.height())?;
        let bounds = |index: usize| {
            let pixels = game_asset_studio::media::frame_image(&image, cells[index]);
            let mut result = [u32::MAX, u32::MAX, 0, 0];
            for (x, y, _) in pixels
                .enumerate_pixels()
                .filter(|(_, _, pixel)| pixel.0[3] > 0)
            {
                result = [
                    result[0].min(x),
                    result[1].min(y),
                    result[2].max(x),
                    result[3].max(y),
                ];
            }
            assert_ne!(result[0], u32::MAX);
            result
        };
        let start = bounds(0);
        let finish = bounds(4);
        assert!(finish[1] < start[1]);
        if anchor_node.is_some() {
            assert_eq!(manifest["anchor_node"], json!({"index":1,"name":"RigRoot"}));
            assert_eq!(
                manifest["root_motion_xz"],
                json!([[0.0, 0.0], [1.0, 0.75], [2.0, 1.5], [3.0, 2.25], [4.0, 3.0]])
            );
            // Vertical subpixel motion can change coverage along a sloped edge.
            assert!((start[0] + start[2]).abs_diff(finish[0] + finish[2]) <= 1);
        } else {
            assert!(manifest.get("anchor_node").is_none());
            assert!(manifest.get("root_motion_xz").is_none());
            assert!(finish[0] > start[0]);
        }
    }
    let target = jobs::output_dir(temp.path())?;
    let batch = Job::RenderModelSprites {
        asset: asset.clone(),
        target: target.clone(),
        options: SpriteRenderOptions {
            anchor_node: Some(1),
            ..options
        },
        clips: vec![
            SpriteRenderClip {
                index: 0,
                looped: false,
            },
            SpriteRenderClip {
                index: 1,
                looped: true,
            },
        ],
    };
    jobs::execute(&db, &batch, &Control::default(), |_| {})?;
    let manifest = read_json(&target.join("sprite-3d.json"))?;
    assert_eq!(manifest["clips"][0]["root_motion_xz"][4], json!([4.0, 3.0]));
    assert_eq!(
        manifest["clips"][1]["root_motion_xz"],
        json!(vec![[0.0, 0.0]; 4])
    );

    let target = jobs::output_dir(temp.path())?;
    let invalid = Job::RenderModelSprites {
        asset,
        target: target.clone(),
        options: SpriteRenderOptions {
            anchor_node: Some(99),
            ..options
        },
        clips: vec![],
    };
    assert!(jobs::execute(&db, &invalid, &Control::default(), |_| {}).is_err());
    assert!(!target.join("Sprite-3D.png").exists());
    assert_eq!(fs::read(source)?, original);
    Ok(())
}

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
    let bundle = temp.path().join("rig.bundle");
    fs::write(
        &bundle,
        unity_fixture::pack(
            7,
            "2022.3.20f1",
            0x283,
            &[
                ("rig/rig.gltf", &data, 0),
                ("rig/mesh.bin", bin, 0),
                ("rig/textures/color map.png", texture, 0),
            ],
        ),
    )?;
    let (indexed, _) = scan(vec![bundle], &db)?;
    let asset = indexed
        .iter()
        .find(|a| a.format == "GLTF" && matches!(a.origin, Origin::Unity(_)))
        .unwrap();
    let preview = model::preview(asset)?;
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
        assert_eq!(picture.origin.source_path(), pack.canonicalize()?);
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

#[path = "fixture/unity.rs"]
mod unity_fixture;

#[test]
fn unityfs_lists_previews_and_exports_original_virtual_files() -> Result<()> {
    for (version, engine, flags) in [
        (6, "2018.4.2f1", 0),
        (6, "2019.4.15f1", 2),
        (7, "2022.3.20f1", 0x203),
        (8, "6000.0.21f1", 0x283),
    ] {
        let temp = tempfile::tempdir()?;
        let image_path = temp.path().join("ảnh.png");
        png(&image_path)?;
        let image = fs::read(image_path)?;
        let rig = rig_fixture::glb(true);
        let bundle = temp.path().join("Mẫu");
        let serialized_data = serialized_fixture::pack(22, false, false, &[]);
        let original = unity_fixture::pack(
            version,
            engine,
            flags,
            &[
                ("ảnh/màu.png", &image, 0),
                ("model/rig.glb", &rig, 0),
                ("CAB-test", &serialized_data, 4),
                ("empty.dat", b"", 0),
            ],
        );
        fs::write(&bundle, &original)?;
        let db = catalog::database(&temp.path().join("unity.sqlite3"))?;
        let (assets, summary) = scan(vec![bundle.clone()], &db)?;
        assert_eq!(summary.progress.warnings, 0);
        assert_eq!(assets.len(), 5);
        let parent = assets.iter().find(|a| a.format == "UNITYFS").unwrap();
        assert!(parent.detail.as_deref().unwrap().contains(&format!(
            "Unity {engine} · UnityFS format {version} · 4 mục"
        )));
        let picture = assets.iter().find(|a| a.format == "PNG").unwrap();
        assert!(picture.origin.display().ends_with("ảnh/màu.png"));
        assert_eq!(
            game_asset_studio::media::decode(picture)?.get_pixel(0, 0).0,
            [255, 0, 0, 128]
        );
        let model = assets.iter().find(|a| a.format == "GLB").unwrap();
        assert_eq!(model::preview(model)?.clips().len(), 4);
        let serialized = assets
            .iter()
            .find(|a| a.format == "UNITY SERIALIZED")
            .unwrap();
        assert_eq!(source::bytes(serialized, 1024)?, serialized_data);
        let empty = assets.iter().find(|a| a.name == "empty.dat").unwrap();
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
        let report = read_json(&target.join("manifest.json"))?;
        let entries = report["assets"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        for item in entries {
            let bytes = fs::read(target.join(item["path"].as_str().unwrap()))?;
            assert_eq!(
                &bytes,
                if item["format"] == "GLB" {
                    &rig
                } else {
                    &image
                }
            );
        }
        assert_eq!(fs::read(&bundle)?, original);
        fs::write(&bundle, b"changed")?;
        assert!(source::bytes(picture, 1024).is_err());
    }
    Ok(())
}

#[test]
fn unityfs_reports_unsupported_and_unsafe_data_without_stopping_scan() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let roots = temp.path().join("input");
    fs::create_dir(&roots)?;
    for (name, engine, flags) in [
        ("legacy-alignment.bundle", "2019.3.1f1", 0x200),
        ("lzma.bundle", "2022.3.20f1", 1),
        ("unknown.bundle", "2022.3.20f1", 0x400),
    ] {
        fs::write(roots.join(name), unity_fixture::pack(7, engine, flags, &[]))?;
    }
    let mut truncated = unity_fixture::pack(7, "2022.3.20f1", 0x83, &[("child", b"hello", 0)]);
    truncated.pop();
    fs::write(roots.join("truncated.bundle"), truncated)?;
    let mut invalid_lz4 = unity_fixture::pack(7, "2022.3.20f1", 0x83, &[("child", b"hello", 0)]);
    let rev_end = b"UnityFS\0".len() + 4 + b"5.x.x\0".len() + b"2022.3.20f1\0".len();
    let stored_at = rev_end + 8;
    let stored = u32::from_be_bytes(invalid_lz4[stored_at..stored_at + 4].try_into()?) as usize;
    let start = invalid_lz4.len() - stored;
    invalid_lz4[start..].fill(0);
    fs::write(roots.join("invalid-lz4.bundle"), invalid_lz4)?;
    let valid = roots.join("mixed.bundle");
    fs::write(
        valid,
        unity_fixture::pack(
            7,
            "2022.3.20f1",
            0,
            &[
                ("../bad.txt", b"escape", 0),
                ("ok.txt", b"working", 0),
                ("ok.txt", b"duplicate", 0),
            ],
        ),
    )?;
    let db = catalog::database(&temp.path().join("unity.sqlite3"))?;
    let (assets, summary) = scan(vec![roots], &db)?;
    assert_eq!(summary.progress.warnings, 7);
    assert_eq!(assets.len(), 7);
    let good = assets.iter().find(|a| a.name == "ok.txt").unwrap();
    assert_eq!(source::bytes(good, 128)?, b"working");
    assert!(!assets.iter().any(|a| a.name == "bad.txt"));
    assert!(assets
        .iter()
        .any(|a| a.name == "lzma.bundle" && a.detail.as_deref().unwrap().contains("LZMA")));
    Ok(())
}

#[path = "fixture/serialized.rs"]
mod serialized_fixture;

#[test]
fn serialized_unity_objects_are_indexed_and_exported_without_decoding() -> Result<()> {
    for (version, big, tree) in [
        (17, false, false),
        (18, true, true),
        (19, false, true),
        (20, true, false),
        (21, false, true),
        (22, true, false),
        (22, false, true),
    ] {
        let temp = tempfile::tempdir()?;
        let mesh = vec![71_u8; 510];
        let texture = vec![33_u8; 251];
        let clip = b"animation fixture";
        let objects: &[(i32, i64, &[u8])] = &[
            (43, -15, &mesh),
            (28, 8_000_000_012, &texture),
            (74, 19, clip),
            (1999, 20, b""),
            (114, 21, b"mono"),
        ];
        let container = serialized_fixture::pack(version, big, tree, objects);
        let loose = temp.path().join("CAB-no-extension");
        fs::write(&loose, &container)?;
        let bundle = temp.path().join("object.bundle");
        fs::write(
            &bundle,
            unity_fixture::pack(7, "2022.3.20f1", 0x283, &[("dir/CAB-inner", &container, 4)]),
        )?;
        let db_path = temp.path().join("test.sqlite3");
        let db = catalog::database(&db_path)?;
        let (_, summary) = scan(vec![loose.clone(), bundle.clone()], &db)?;
        assert_eq!(summary.progress.warnings, 0);
        drop(db);
        let db = catalog::database(&db_path)?;
        let assets = catalog::assets(&db)?;
        assert_eq!(assets.len(), 13);
        let mut ids = std::collections::HashSet::new();
        for asset in &assets {
            let Origin::UnityObject(object) = &asset.origin else {
                continue;
            };
            let &(class, _, want) = objects
                .iter()
                .find(|(_, id, _)| *id == object.path_id)
                .unwrap();
            assert_eq!(object.class_id, class);
            assert_eq!(source::bytes(asset, 1024)?, want);
            assert!(ids.insert(&asset.id));
            assert!(asset
                .origin
                .display()
                .ends_with(&format!("Path ID {}", object.path_id)));
        }
        assert_eq!(ids.len(), 10);
        let texture = assets
            .iter()
            .find(|a| {
                a.format == "UNITY TEXTURE2D"
                    && a.origin.source_path() == bundle.canonicalize().unwrap()
            })
            .unwrap();
        assert_eq!(texture.group, Group::Image);
        assert!(assets
            .iter()
            .any(|a| a.format == "UNITY ANIMATIONCLIP" && a.group == Group::Animation));
        let target = jobs::output_dir(temp.path())?;
        jobs::execute(
            &db,
            &Job::Export {
                target: target.clone(),
                assets: vec![texture.clone()],
                format: Format::Original,
            },
            &Control::default(),
            |_| {},
        )?;
        let report = read_json(&target.join("manifest.json"))?;
        let item = &report["assets"][0];
        assert_eq!(item["format"], "UNITY TEXTURE2D");
        let output = item["path"].as_str().unwrap();
        assert!(output.ends_with(".unityobj"));
        assert_eq!(fs::read(target.join(output))?, objects[1].2);
        assert_eq!(fs::read(&loose)?, container);
        fs::write(&bundle, b"changed")?;
        assert!(source::bytes(texture, 1024).is_err());
    }
    Ok(())
}

#[test]
fn malformed_serialized_objects_leave_parent_and_unrelated_entries_readable() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let broken = serialized_fixture::pack(
        22,
        false,
        false,
        &[(43, 12, b"first"), (74, 12, b"duplicate")],
    );
    let mut out_of_bounds = serialized_fixture::pack(22, false, false, &[(43, 13, b"payload")]);
    let offset_field = 48 + 56;
    out_of_bounds[offset_field..offset_field + 8].copy_from_slice(&i64::MAX.to_le_bytes());
    let mut invalid_type = serialized_fixture::pack(22, false, false, &[(43, 14, b"payload")]);
    invalid_type[offset_field + 12..offset_field + 16].copy_from_slice(&4i32.to_le_bytes());
    let bundle = temp.path().join("bad.bundle");
    fs::write(
        &bundle,
        unity_fixture::pack(
            7,
            "2022.3.20f1",
            0x203,
            &[
                ("CAB-dup", &broken, 4),
                ("CAB-range", &out_of_bounds, 4),
                ("CAB-type", &invalid_type, 4),
                ("notes.txt", b"safe", 0),
            ],
        ),
    )?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (assets, result) = scan(vec![bundle], &db)?;
    assert_eq!(result.progress.warnings, 3);
    assert_eq!(assets.len(), 5);
    for (name, notice, original) in [
        ("CAB-dup", "Path ID Unity trùng", broken),
        ("CAB-range", "vượt vùng dữ liệu", out_of_bounds),
        ("CAB-type", "kiểu Unity vượt danh mục", invalid_type),
    ] {
        let asset = assets.iter().find(|a| a.name == name).unwrap();
        assert!(
            asset.detail.as_deref().unwrap().contains(notice),
            "{:?}",
            asset.detail
        );
        assert_eq!(source::bytes(asset, 1024)?, original);
    }
    let notes = assets.iter().find(|a| a.name == "notes.txt").unwrap();
    assert_eq!(source::bytes(notes, 10)?, b"safe");
    Ok(())
}

#[path = "fixture/unity_texture.rs"]
mod unity_texture_fixture;

#[test]
fn unity_texture_preview_and_export_keep_orientation_alpha_and_source_bytes() -> Result<()> {
    use unity_texture_fixture::Texture;
    let temp = tempfile::tempdir()?;
    let pixels = [
        4, 5, 200, 255, 220, 210, 0, 64, 180, 0, 10, 128, 2, 201, 5, 255,
    ];
    let raw = unity_texture_fixture::pack(
        true,
        Texture {
            width: 2,
            height: 2,
            format: 4,
            mips: 1,
            wrap_uv: [1, 1],
            pixels: &pixels,
            stream: None,
        },
    );
    let stream = unity_texture_fixture::pack(
        true,
        Texture {
            width: 2,
            height: 2,
            format: 4,
            mips: 1,
            wrap_uv: [1, 1],
            pixels: &[],
            stream: Some(("archive:/CAB-Test/colors.resS", 11, pixels.len() as u32)),
        },
    );
    let loose = unity_texture_fixture::pack(
        false,
        Texture {
            width: 2,
            height: 2,
            format: 4,
            mips: 1,
            wrap_uv: [1, 1],
            pixels: &[],
            stream: Some(("colors.resS", 11, pixels.len() as u32)),
        },
    );
    let serialized = serialized_fixture::pack(22, false, false, &[(28, 1, &raw), (28, 2, &stream)]);
    let loose =
        serialized_fixture::pack_with_revision(22, "2021.3.45f1", false, false, &[(28, 3, &loose)]);
    let mut resource = vec![123; 11];
    resource.extend(pixels);
    let archive = temp.path().join("texture.bundle");
    fs::write(
        &archive,
        unity_fixture::pack(
            7,
            "2022.3.20f1",
            0x283,
            &[("CAB-Test", &serialized, 4), ("colors.resS", &resource, 0)],
        ),
    )?;
    let loose_path = temp.path().join("loose.assets");
    fs::write(&loose_path, loose)?;
    fs::write(temp.path().join("colors.resS"), &resource)?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (assets, summary) = scan(vec![archive, loose_path], &db)?;
    assert_eq!(summary.progress.warnings, 0);
    let textures = assets
        .into_iter()
        .filter(|a| a.format == "UNITY TEXTURE2D")
        .collect::<Vec<_>>();
    assert_eq!(textures.len(), 3);
    let want = [&pixels[8..], &pixels[..8]].concat();
    for a in &textures {
        let image = game_asset_studio::media::decode(a)?;
        assert_eq!(image.dimensions(), (2, 2));
        assert_eq!(image.into_raw(), want);
    }
    let inline = textures
        .iter()
        .find(|a| a.name == "Texture2D-1.unityobj")
        .unwrap();
    assert_eq!(source::bytes(inline, 4096)?, raw);
    let target = jobs::output_dir(temp.path())?;
    let summary = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: textures,
            format: Format::Png,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(summary.progress.warnings, 0);
    let manifest = read_json(&target.join("manifest.json"))?;
    let entries = manifest["assets"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    for entry in entries {
        let image = image::open(target.join(entry["path"].as_str().unwrap()))?.into_rgba8();
        assert_eq!(image.into_raw(), want);
    }
    Ok(())
}

#[test]
fn unity_texture_supports_bc_blocks_and_rejects_bad_data_without_losing_original() -> Result<()> {
    use unity_texture_fixture::Texture;
    let temp = tempfile::tempdir()?;
    let dxt1 = [0x00, 0xf8, 0, 0, 0, 0, 0, 0];
    let dxt5 = [128, 0, 0, 0, 0, 0, 0, 0, 0x00, 0xf8, 0, 0, 0, 0, 0, 0];
    let pack = |format, mips, pixels, stream| {
        unity_texture_fixture::pack(
            true,
            Texture {
                width: 3,
                height: 2,
                format,
                mips,
                wrap_uv: [1, 1],
                pixels,
                stream,
            },
        )
    };
    let bc1 = pack(10, 1, &dxt1, None);
    let bc3 = pack(12, 1, &dxt5, None);
    let invalid_mip = pack(10, 2, &dxt1, None);
    let unknown = pack(47, 1, &dxt1, None);
    let unsafe_path = pack(10, 1, &[], Some(("../other.resS", 0, 8)));
    let bad_range = pack(10, 1, &[], Some(("blocks.resS", 4, 8)));
    let path = temp.path().join("cases.assets");
    fs::write(
        &path,
        serialized_fixture::pack(
            22,
            false,
            false,
            &[
                (28, 1, &bc1),
                (28, 2, &bc3),
                (28, 3, &invalid_mip),
                (28, 4, &unknown),
                (28, 5, &unsafe_path),
                (28, 6, &bad_range),
            ],
        ),
    )?;
    fs::write(temp.path().join("blocks.resS"), dxt1)?;
    let db = catalog::database(&temp.path().join("test.sqlite3"))?;
    let (assets, result) = scan(vec![path], &db)?;
    assert_eq!(result.progress.warnings, 0);
    for (id, expected) in [(1, [255, 0, 0, 255]), (2, [255, 0, 0, 128])] {
        let asset = assets
            .iter()
            .find(|a| a.name == format!("Texture2D-{id}.unityobj"))
            .unwrap();
        let image = game_asset_studio::media::decode(asset)?;
        assert_eq!(image.dimensions(), (3, 2));
        assert!(image.pixels().all(|pixel| pixel.0 == expected));
    }
    for (id, want, error) in [
        (3, &invalid_mip, "mipmap Texture2D bị cắt ngắn"),
        (4, &unknown, "TextureFormat Unity #47"),
        (5, &unsafe_path, "không an toàn"),
        (6, &bad_range, "vượt phạm vi"),
    ] {
        let asset = assets
            .iter()
            .find(|a| a.name == format!("Texture2D-{id}.unityobj"))
            .unwrap();
        assert!(
            format!("{:#}", game_asset_studio::media::decode(asset).unwrap_err()).contains(error)
        );
        assert_eq!(source::bytes(asset, 1024)?, *want);
    }
    Ok(())
}

#[path = "fixture/unity_mesh.rs"]
mod unity_mesh_fixture;

#[test]
fn unity_mesh_previews_and_exports_glb_with_submeshes_and_coordinate_conversion() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let raw16 = unity_mesh_fixture::pack(false, 0, 3);
    let raw32 = unity_mesh_fixture::pack(true, 0, 3);
    let cabinet = serialized_fixture::pack(22, false, false, &[(43, 1, &raw16), (43, 2, &raw32)]);
    let path = temp.path().join("mesh.bundle");
    fs::write(
        &path,
        unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("CAB-Mesh", &cabinet, 4)]),
    )?;
    let db = catalog::database(&temp.path().join("mesh.sqlite3"))?;
    let (assets, summary) = scan(vec![path], &db)?;
    assert_eq!(summary.progress.warnings, 0);
    let meshes = assets
        .into_iter()
        .filter(model::is_unity_mesh)
        .collect::<Vec<_>>();
    assert_eq!(meshes.len(), 2);
    for mesh in &meshes {
        let preview = model::preview(mesh)?;
        assert_eq!(preview.notice, None);
        assert!(preview.appearance.material(None).double_sided);
        let pose = preview.surface_pose(None, 0.0, false);
        assert_eq!(
            pose.surfaces
                .iter()
                .map(|surface| surface.vertices.len())
                .sum::<usize>(),
            6
        );
    }
    let out = jobs::output_dir(temp.path())?;
    let result = jobs::execute(
        &db,
        &Job::Export {
            target: out.clone(),
            assets: meshes.clone(),
            format: Format::Glb,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(result.progress.warnings, 0);
    let manifest = read_json(&out.join("manifest.json"))?;
    let entries = manifest["assets"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    for item in entries {
        assert_eq!(item["format"], "GLB");
        let path = out.join(item["path"].as_str().unwrap());
        assert_eq!(path.extension().unwrap(), "glb");
        let gltf = gltf::Gltf::open(path)?;
        let primitives = gltf
            .meshes()
            .next()
            .unwrap()
            .primitives()
            .collect::<Vec<_>>();
        assert_eq!(primitives.len(), 2);
        for (i, primitive) in primitives.iter().enumerate() {
            let reader = primitive.reader(|_| gltf.blob.as_deref());
            let indices = reader
                .read_indices()
                .unwrap()
                .into_u32()
                .collect::<Vec<_>>();
            assert_eq!(indices, if i == 0 { [0, 2, 1] } else { [3, 5, 4] });
            let positions = reader.read_positions().unwrap().collect::<Vec<_>>();
            assert_eq!(
                positions,
                unity_mesh_fixture::POSITIONS.map(|[x, y, z]| [-x, y, z])
            );
            assert_eq!(reader.read_normals().unwrap().next(), Some([0., 0., 1.]));
            let uv = reader
                .read_tex_coords(0)
                .unwrap()
                .into_f32()
                .collect::<Vec<_>>();
            assert_eq!(&uv[..3], &[[0., 1.], [0.5, 0.], [1., 1.]]);
        }
    }
    let raw = jobs::output_dir(temp.path())?;
    jobs::execute(
        &db,
        &Job::Export {
            target: raw.clone(),
            assets: meshes,
            format: Format::Original,
        },
        &Control::default(),
        |_| {},
    )?;
    for item in read_json(&raw.join("manifest.json"))?["assets"]
        .as_array()
        .unwrap()
    {
        let path = raw.join(item["path"].as_str().unwrap());
        let expected = if item["name"] == "Mesh-1.unityobj" {
            &raw16
        } else {
            &raw32
        };
        assert_eq!(&fs::read(path)?, expected);
    }
    Ok(())
}

#[test]
fn unity_mesh_rejects_unsupported_or_out_of_bounds_geometry() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let wrong_topology = unity_mesh_fixture::pack(false, 3, 3);
    let wrong_index = unity_mesh_fixture::pack(true, 0, 50);
    let truncated = &wrong_index[..110];
    let cabinet = serialized_fixture::pack(
        22,
        false,
        false,
        &[
            (43, 1, &wrong_topology),
            (43, 2, &wrong_index),
            (43, 3, truncated),
        ],
    );
    let path = temp.path().join("mesh.assets");
    fs::write(&path, cabinet)?;
    let db = catalog::database(&temp.path().join("mesh.sqlite3"))?;
    let (assets, summary) = scan(vec![path], &db)?;
    assert_eq!(summary.progress.warnings, 0);
    for (i, expected, notice) in [
        (1, wrong_topology.as_slice(), "dạng tam giác"),
        (2, wrong_index.as_slice(), "vượt số đỉnh"),
        (3, truncated, "bị cắt ngắn"),
    ] {
        let mesh = assets
            .iter()
            .find(|asset| asset.name == format!("Mesh-{i}.unityobj"))
            .unwrap();
        assert!(format!("{:#}", model::unity_mesh_glb(mesh).unwrap_err()).contains(notice));
        assert_eq!(source::bytes(mesh, 4096)?, expected);
    }
    Ok(())
}

#[test]
fn unity_mesh_stream_matches_inline_glb_in_unityfs_and_loose_assets() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let vertex_data = unity_mesh_fixture::vertex_data();
    let mut resource = vec![0xFE; 17];
    resource.extend(&vertex_data);
    resource.extend([0xFF; 11]);

    let inline = unity_mesh_fixture::pack(false, 0, 3);
    let stream = unity_mesh_fixture::pack_stream(
        2022,
        "archive:/CAB-Sample/vertices.resS",
        17,
        vertex_data.len() as u32,
    );
    let cabinet = serialized_fixture::pack(22, false, false, &[(43, 1, &inline), (43, 2, &stream)]);
    let bundle = temp.path().join("stream.bundle");
    fs::write(
        &bundle,
        unity_fixture::pack(
            7,
            "2022.3.20f1",
            0x283,
            &[
                ("path/CAB-Sample", &cabinet, 4),
                ("path/vertices.resS", &resource, 0),
            ],
        ),
    )?;
    fs::write(temp.path().join("vertices.resource"), &resource)?;
    let mut roots = vec![bundle];
    for (year, revision) in [(2020, "2020.3.48f1"), (2021, "2021.3.45f1")] {
        let stream = unity_mesh_fixture::pack_stream(
            year,
            "vertices.resource",
            17,
            vertex_data.len() as u32,
        );
        let cabinet = serialized_fixture::pack_with_revision(
            22,
            revision,
            false,
            false,
            &[(43, i64::from(year), &stream)],
        );
        let file = temp.path().join(format!("loose-{year}.assets"));
        fs::write(&file, cabinet)?;
        roots.push(file);
    }

    let db = catalog::database(&temp.path().join("mesh.sqlite3"))?;
    let (assets, summary) = scan(roots, &db)?;
    assert_eq!(summary.progress.warnings, 0);
    let meshes = assets
        .into_iter()
        .filter(model::is_unity_mesh)
        .collect::<Vec<_>>();
    assert_eq!(meshes.len(), 4);
    let inline_asset = meshes
        .iter()
        .find(|mesh| mesh.name == "Mesh-1.unityobj")
        .unwrap();
    let expected = model::unity_mesh_glb(inline_asset)?;
    let exported_assets = meshes
        .into_iter()
        .filter(|mesh| mesh.name != "Mesh-1.unityobj")
        .collect::<Vec<_>>();
    assert!(exported_assets
        .iter()
        .any(|mesh| mesh.name == "Mesh-2.unityobj"));
    for mesh in &exported_assets {
        assert_eq!(model::unity_mesh_glb(mesh)?, expected);
        let preview = model::preview(mesh)?;
        assert_eq!(preview.notice, None);
        assert_eq!(preview.surface_pose(None, 0.0, false).surfaces.len(), 2);
    }
    let out = jobs::output_dir(temp.path())?;
    let result = jobs::execute(
        &db,
        &Job::Export {
            target: out.clone(),
            assets: exported_assets,
            format: Format::Glb,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(result.progress.warnings, 0);
    let report = read_json(&out.join("manifest.json"))?;
    let entries = report["assets"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    for item in entries {
        assert_eq!(item["format"], "GLB");
        assert_eq!(
            fs::read(out.join(item["path"].as_str().unwrap()))?,
            expected
        );
    }
    Ok(())
}

#[test]
fn unity_mesh_stream_rejects_unsafe_missing_and_truncated_resources() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let vertices = unity_mesh_fixture::vertex_data();
    let size = vertices.len() as u32;
    let cases = [
        ("../vertices.resS", 0, size, "không an toàn"),
        ("nonexistent.resS", 0, size, "Thiếu tệp"),
        ("vertices.resS", u64::MAX, size, "vượt phạm vi"),
        ("vertices.resS", 0, 4, "Dữ liệu đỉnh Unity bị cắt ngắn"),
        ("vertices.resS", 0, 128 * 1024 * 1024 + 1, "vượt giới hạn"),
    ];
    let objects = cases
        .iter()
        .map(|&(path, offset, size, _)| unity_mesh_fixture::pack_stream(2022, path, offset, size))
        .collect::<Vec<_>>();
    let entries = objects
        .iter()
        .enumerate()
        .map(|(i, mesh)| (43, (i + 1) as i64, mesh.as_slice()))
        .collect::<Vec<_>>();
    let source = temp.path().join("read.assets");
    fs::write(
        &source,
        serialized_fixture::pack(22, false, false, &entries),
    )?;
    fs::write(temp.path().join("vertices.resS"), vertices)?;
    let db = catalog::database(&temp.path().join("mesh.sqlite3"))?;
    let (assets, summary) = scan(vec![source], &db)?;
    assert_eq!(summary.progress.warnings, 0);
    for (i, &(_, _, _, message)) in cases.iter().enumerate() {
        let asset = assets
            .iter()
            .find(|asset| asset.name == format!("Mesh-{}.unityobj", i + 1))
            .unwrap();
        let error = model::unity_mesh_glb(asset).unwrap_err();
        assert!(format!("{error:#}").contains(message), "{error:#}");
        assert_eq!(source::bytes(asset, 1024)?, objects[i]);
    }
    Ok(())
}

#[test]
fn unity_mesh_exports_skin_weights_and_reflected_bind_pose() -> Result<()> {
    use unity_mesh_fixture::{pack_skin, skin_vertex_data, SkinFixture};
    let temp = tempfile::tempdir()?;
    let floating = SkinFixture {
        quantized: false,
        joint: 1,
        singular: false,
    };
    let packed = SkinFixture {
        quantized: true,
        ..floating
    };
    let inline = pack_skin(floating, None);
    let streamed_bytes = skin_vertex_data(packed);
    let streamed = pack_skin(
        packed,
        Some((
            "archive:/CAB-Skin/bones.resS",
            4,
            streamed_bytes.len() as u32,
        )),
    );
    let cabinet = serialized_fixture::pack(
        22,
        false,
        false,
        &[(43, 107, &inline), (43, 108, &streamed)],
    );
    let mut resource = b"skin".to_vec();
    resource.extend(streamed_bytes);
    let path = temp.path().join("skin.bundle");
    fs::write(
        &path,
        unity_fixture::pack(
            7,
            "2022.3.20f1",
            0x283,
            &[("CAB-Skin", &cabinet, 4), ("bones.resS", &resource, 0)],
        ),
    )?;
    let db = catalog::database(&temp.path().join("skin.sqlite3"))?;
    let (assets, summary) = scan(vec![path], &db)?;
    assert_eq!(summary.progress.warnings, 0);
    let meshes = assets
        .into_iter()
        .filter(model::is_unity_mesh)
        .collect::<Vec<_>>();
    assert_eq!(meshes.len(), 2);
    let out = jobs::output_dir(temp.path())?;
    let result = jobs::execute(
        &db,
        &Job::Export {
            target: out.clone(),
            assets: meshes.clone(),
            format: Format::Glb,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(result.progress.warnings, 0);
    for mesh in &meshes {
        let preview = model::preview(mesh)?;
        assert!(preview.has_skeleton());
        let pose = preview.surface_pose(None, 0.0, true);
        assert_eq!(
            pose.surfaces
                .iter()
                .map(|s| s.vertices.len())
                .sum::<usize>(),
            6
        );
        assert_eq!(pose.bones.len(), 2);
        let bytes = model::unity_mesh_glb(mesh)?;
        let gltf = gltf::Gltf::from_slice(&bytes)?;
        let skin = gltf.skins().next().unwrap();
        let joints = skin.joints().collect::<Vec<_>>();
        assert_eq!(joints.len(), 2);
        assert_eq!(joints[1].name(), Some("Joint_1_55667788"));
        assert_eq!(joints[1].transform().matrix()[3], [-1., 1.5, 0., 1.]);
        let bind = skin
            .reader(|_| gltf.blob.as_deref())
            .read_inverse_bind_matrices()
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(bind[1][3], [1., -1.5, 0., 1.]);
        let transform = glam::Mat4::from_cols_array_2d(&joints[1].transform().matrix());
        let inverse = glam::Mat4::from_cols_array_2d(&bind[1]);
        assert_eq!(transform * inverse, glam::Mat4::IDENTITY);
        let primitive = gltf.meshes().next().unwrap().primitives().next().unwrap();
        let reader = primitive.reader(|_| gltf.blob.as_deref());
        let joints = reader
            .read_joints(0)
            .unwrap()
            .into_u16()
            .collect::<Vec<_>>();
        assert_eq!(joints[0], [0, 1, 0, 0]);
        let weights = reader
            .read_weights(0)
            .unwrap()
            .into_f32()
            .collect::<Vec<_>>();
        let expected = if mesh.name == "Mesh-107.unityobj" {
            0.75
        } else {
            2.0 / 3.0
        };
        assert!((weights[0][0] - expected).abs() < 1e-6);
        assert!((weights[0].iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert_eq!(weights[1], [0.0, 1.0, 0.0, 0.0]);
    }
    let report = read_json(&out.join("manifest.json"))?;
    let entries = report["assets"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    for item in entries {
        let mesh = meshes
            .iter()
            .find(|mesh| mesh.name == item["name"])
            .unwrap();
        assert_eq!(
            fs::read(out.join(item["path"].as_str().unwrap()))?,
            model::unity_mesh_glb(mesh)?
        );
    }
    Ok(())
}

#[test]
fn unity_mesh_skin_rejects_bad_bind_matrix_and_out_of_range_joint() -> Result<()> {
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    let temp = tempfile::tempdir()?;
    let singular = pack_skin(
        SkinFixture {
            quantized: true,
            joint: 1,
            singular: true,
        },
        None,
    );
    let bad_index = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 2,
            singular: false,
        },
        None,
    );
    let cabinet = serialized_fixture::pack(
        22,
        false,
        false,
        &[(43, 109, &singular), (43, 110, &bad_index)],
    );
    let path = temp.path().join("skin.assets");
    fs::write(&path, cabinet)?;
    let db = catalog::database(&temp.path().join("skin.sqlite3"))?;
    let (assets, summary) = scan(vec![path], &db)?;
    assert_eq!(summary.progress.warnings, 0);
    for (name, expected, notice) in [
        (
            "Mesh-109.unityobj",
            singular,
            "Inverse bind matrix Unity không hợp lệ",
        ),
        (
            "Mesh-110.unityobj",
            bad_index,
            "Chỉ mục xương Unity vượt số bind matrix",
        ),
    ] {
        let mesh = assets.iter().find(|asset| asset.name == name).unwrap();
        let error = model::unity_mesh_glb(mesh).unwrap_err();
        assert!(format!("{error:#}").contains(notice), "{error:#}");
        assert_eq!(source::bytes(mesh, 4096)?, expected);
    }
    Ok(())
}

#[path = "fixture/unity_rig.rs"]
mod unity_rig_fixture;

#[test]
fn unity_rig_exports_names_and_nearest_joint_parent_from_scene_references() -> Result<()> {
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    use unity_rig_fixture::{game_object, renderer, transform};
    let temp = tempfile::tempdir()?;
    let skin = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let renderer = renderer(107, &[(0, 601), (0, 603)]);
    let root = transform(501, 0, &[602]);
    let gap = transform(502, 601, &[603]);
    let child = transform(503, 602, &[]);
    let root_name = game_object("Hông", 601);
    let child_name = game_object("Cẳng tay", 603);
    let cab = serialized_fixture::pack(
        22,
        false,
        false,
        &[
            (43, 107, &skin),
            (137, 701, &renderer),
            (4, 601, &root),
            (4, 602, &gap),
            (4, 603, &child),
            (1, 501, &root_name),
            (1, 503, &child_name),
        ],
    );
    let loose = temp.path().join("rig.assets");
    let bundle = temp.path().join("rig.bundle");
    fs::write(&loose, &cab)?;
    fs::write(
        &bundle,
        unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("CAB-rig", &cab, 4)]),
    )?;
    let db = catalog::database(&temp.path().join("rig.sqlite3"))?;
    let (assets, result) = scan(vec![loose, bundle], &db)?;
    assert_eq!(result.progress.warnings, 0);
    let meshes = assets
        .iter()
        .filter(|mesh| model::is_unity_mesh(mesh))
        .collect::<Vec<_>>();
    assert_eq!(meshes.len(), 2);
    for mesh in meshes {
        let preview = model::preview(mesh)?;
        assert_eq!(preview.notice, None);
        assert_eq!(preview.surface_pose(None, 0.0, true).bones.len(), 1);
        let output = model::unity_mesh_glb(mesh)?;
        let gltf = gltf::Gltf::from_slice(&output)?;
        let skin = gltf.skins().next().unwrap();
        assert_eq!(skin.name(), Some("Unity Scene Rig"));
        let joints = skin.joints().collect::<Vec<_>>();
        assert_eq!(joints.len(), 2);
        assert_eq!(joints[0].name(), Some("Hông"));
        assert_eq!(joints[1].name(), Some("Cẳng tay"));
        assert_eq!(
            joints[0].children().next().unwrap().index(),
            joints[1].index()
        );
        let global = glam::Mat4::from_cols_array_2d(&joints[0].transform().matrix())
            * glam::Mat4::from_cols_array_2d(&joints[1].transform().matrix());
        let inverse = skin
            .reader(|_| gltf.blob.as_deref())
            .read_inverse_bind_matrices()
            .unwrap()
            .nth(1)
            .unwrap();
        assert_eq!(
            global * glam::Mat4::from_cols_array_2d(&inverse),
            glam::Mat4::IDENTITY
        );
    }
    Ok(())
}

#[test]
fn unity_rig_shared_external_and_cyclic_links_report_rig_choice() -> Result<()> {
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    use unity_rig_fixture::{game_object, renderer, transform};
    let temp = tempfile::tempdir()?;
    let skin = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let valid = renderer(107, &[(0, 601), (0, 602)]);
    let ambiguous = renderer(107, &[(0, 602), (0, 601)]);
    let external = renderer(107, &[(0, 601), (1, 602)]);
    let root = transform(501, 0, &[602]);
    let child = transform(502, 601, &[]);
    let cyclic = transform(501, 602, &[602]);
    let root_name = game_object("Hips", 601);
    let child_name = game_object("Forearm", 602);
    for (tag, root, renderers) in [
        (
            "ambiguous",
            &root,
            vec![(137, 701, &valid), (137, 702, &ambiguous)],
        ),
        ("external", &root, vec![(137, 701, &external)]),
        ("cycle", &cyclic, vec![(137, 701, &valid)]),
    ] {
        let mut objects: Vec<(i32, i64, &[u8])> = vec![
            (43, 107, &skin),
            (4, 601, root),
            (4, 602, &child),
            (1, 501, &root_name),
            (1, 502, &child_name),
        ];
        objects.extend(
            renderers
                .into_iter()
                .map(|(class, id, bytes)| (class, id, bytes.as_slice())),
        );
        let file = temp.path().join(format!("{tag}.assets"));
        fs::write(&file, serialized_fixture::pack(22, false, false, &objects))?;
        let db = catalog::database(&temp.path().join(format!("{tag}.sqlite3")))?;
        let (assets, result) = scan(vec![file], &db)?;
        assert_eq!(result.progress.warnings, 0);
        let mesh = assets
            .iter()
            .find(|mesh| model::is_unity_mesh(mesh))
            .unwrap();
        let glb = model::unity_mesh_glb(mesh)?;
        let gltf = gltf::Gltf::from_slice(&glb)?;
        let skin = gltf.skins().next().unwrap();
        assert_eq!(skin.joints().count(), 2);
        let notes = model::unity_notes(&glb);
        let notice = model::preview(mesh)?.notice.unwrap();
        if tag == "ambiguous" {
            // Shared meshes use the first renderer's bones and say so.
            assert_eq!(skin.name(), Some("Unity Scene Rig"));
            assert_eq!(
                notes,
                ["Mesh được dùng ở 1 SkinnedMeshRenderer khác. Dùng cây xương của renderer đầu tiên"]
            );
        } else {
            assert_eq!(skin.name(), Some("Unity Bind Pose"));
            assert!(notice.contains("bind pose"));
            assert_eq!(notes.len(), 1);
            assert!(notes[0].starts_with("Không dựng được cây xương từ dữ liệu cảnh Unity"));
        }
        assert!(notice.contains(&notes[0]), "{notice}");
    }
    Ok(())
}

#[path = "fixture/unity_animation.rs"]
mod unity_animation_fixture;

#[test]
fn unity_legacy_animation_exports_trs_and_preserves_skin_for_unusable_clips() -> Result<()> {
    use gltf::animation::{util::ReadOutputs, Interpolation};
    use unity_animation_fixture::clip;
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    use unity_rig_fixture::{game_object, positioned, renderer, transform};

    let temp = tempfile::tempdir()?;
    let mesh = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let renderer = renderer(107, &[(0, 601), (0, 603)]);
    let root = transform(501, 0, &[602]);
    let helper = transform(502, 601, &[603]);
    let root_name = game_object("Hips", 601);
    let helper_name = game_object("Helper", 602);
    let child_name = game_object("Forearm", 603);
    let good = clip("Reach", "Hips/Helper/Forearm", false);
    let missing = clip("Missing", "Other/Forearm", false);
    let weighted = clip("Weighted", "Hips/Helper/Forearm", true);

    // A missing bone or a joint whose scene pose differs from its bind pose only
    // drops the affected tracks. The reasons are reported as export warnings.
    let partial = "Mesh-107.unityobj: Clip \"Missing\": bỏ 2/3 track không khớp xương";
    let weighted_note =
        "Mesh-107.unityobj: Bỏ clip \"Weighted\": Weighted tangent Unity chưa hỗ trợ";
    let moved =
        "Mesh-107.unityobj: Clip \"Reach\": bỏ 2/3 track trên xương có tư thế cảnh khác bind pose";
    for (tag, position, animated, log) in [
        ("valid", [1.0, 1.5, 0.0], true, vec![partial, weighted_note]),
        (
            "different-bind",
            [0.; 3],
            false,
            vec![partial, weighted_note, moved],
        ),
    ] {
        let child = positioned(503, 602, &[], position);
        let file = serialized_fixture::pack(
            22,
            false,
            false,
            &[
                (43, 107, &mesh),
                (137, 701, &renderer),
                (4, 601, &root),
                (4, 602, &helper),
                (4, 603, &child),
                (1, 501, &root_name),
                (1, 502, &helper_name),
                (1, 503, &child_name),
                (74, 801, &good),
                (74, 802, &missing),
                (74, 803, &weighted),
            ],
        );
        let path = temp.path().join(format!("{tag}.bundle"));
        fs::write(
            &path,
            unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("CAB-Clip", &file, 4)]),
        )?;
        let db = catalog::database(&temp.path().join(format!("{tag}.sqlite3")))?;
        let (assets, summary) = scan(vec![path], &db)?;
        assert_eq!(summary.progress.warnings, 0);
        let mesh = assets
            .iter()
            .find(|asset| model::is_unity_mesh(asset))
            .unwrap();
        let target = jobs::output_dir(temp.path())?;
        let export = jobs::execute(
            &db,
            &Job::Export {
                target: target.clone(),
                assets: vec![mesh.clone()],
                format: Format::Glb,
            },
            &Control::default(),
            |_| {},
        )?;
        assert_eq!(export.log, log, "{tag}");
        let manifest = read_json(&target.join("manifest.json"))?;
        let output =
            gltf::Gltf::open(target.join(manifest["assets"][0]["path"].as_str().unwrap()))?;
        assert_eq!(
            output.skins().next().unwrap().name(),
            Some("Unity Scene Rig")
        );
        assert_eq!(output.animations().len(), 2);
        assert_eq!(
            source::bytes(
                assets
                    .iter()
                    .find(|a| a.name == "AnimationClip-803.unityobj")
                    .unwrap(),
                8192
            )?,
            weighted
        );
        if !animated {
            continue;
        }

        let animation = output.animations().next().unwrap();
        assert_eq!(animation.name(), Some("Reach"));
        assert_eq!(animation.channels().count(), 3);
        for channel in animation.channels() {
            assert_eq!(
                channel.sampler().interpolation(),
                Interpolation::CubicSpline
            );
            assert!(matches!(
                channel.target().node().transform(),
                gltf::scene::Transform::Decomposed { .. }
            ));
            let reader = channel.reader(|_| output.blob.as_deref());
            assert_eq!(reader.read_inputs().unwrap().collect::<Vec<_>>(), [0., 1.]);
            match reader.read_outputs().unwrap() {
                ReadOutputs::Translations(values) => {
                    assert_eq!(channel.target().node().name(), Some("Hips"));
                    assert_eq!(values.collect::<Vec<_>>()[4], [-0.8, 0., 0.]);
                }
                ReadOutputs::Rotations(values) => {
                    assert_eq!(channel.target().node().name(), Some("Forearm"));
                    assert!(
                        (values.into_f32().collect::<Vec<_>>()[4][2]
                            + std::f32::consts::FRAC_1_SQRT_2)
                            .abs()
                            < 1e-6
                    );
                }
                ReadOutputs::Scales(values) => {
                    assert_eq!(values.collect::<Vec<_>>()[4], [1.25, 1., 1.])
                }
                _ => panic!("Curve Unity không hợp lệ"),
            }
        }
        let preview = model::preview(mesh)?;
        assert!(preview.clips()[0].playable);
        let x = |time| preview.pose(Some(0), time, true).bones[0][0][0];
        assert!(((x(0.25) - x(0.0)) / (x(1.0) - x(0.0)) - 0.15625).abs() < 1e-5);
    }
    Ok(())
}

#[test]
fn unity_scene_pose_and_root_tracks_keep_legacy_clips() -> Result<()> {
    use unity_animation_fixture::clip;
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    use unity_rig_fixture::{game_object, positioned, renderer, transform};

    let temp = tempfile::tempdir()?;
    let mesh = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let renderer = renderer(107, &[(0, 601), (0, 603)]);
    let root = transform(501, 0, &[603]);
    // The scene places Forearm away from its bind pose.
    let child = positioned(503, 601, &[], [0.5, 2., 0.]);
    let hip_name = game_object("Hips", 601);
    let forearm_name = game_object("Forearm", 603);
    let reach = clip("Reach", "Hips/Forearm", false);
    // An empty path animates the animation root itself, which is not a bone.
    let root_motion = clip("Root", "", false);
    let file = serialized_fixture::pack(
        22,
        false,
        false,
        &[
            (43, 107, &mesh),
            (137, 701, &renderer),
            (4, 601, &root),
            (4, 603, &child),
            (1, 501, &hip_name),
            (1, 503, &forearm_name),
            (74, 801, &reach),
            (74, 802, &root_motion),
        ],
    );
    let path = temp.path().join("scene-pose.assets");
    fs::write(&path, file)?;
    let db = catalog::database(&temp.path().join("scene-pose.sqlite3"))?;
    let (assets, summary) = scan(vec![path], &db)?;
    assert_eq!(summary.progress.warnings, 0);
    let mesh = assets
        .iter()
        .find(|asset| model::is_unity_mesh(asset))
        .unwrap();
    let glb = model::unity_mesh_glb(mesh)?;
    assert_eq!(
        model::unity_notes(&glb),
        ["Clip \"Root\": bỏ 2/3 track không khớp xương"]
    );
    let gltf = gltf::Gltf::from_slice(&glb)?;
    assert_eq!(gltf.skins().next().unwrap().name(), Some("Unity Scene Rig"));
    let forearm = gltf
        .nodes()
        .find(|node| node.name() == Some("Forearm"))
        .unwrap();
    let (translation, _, _) = forearm.transform().decomposed();
    assert_eq!(translation, [-0.5, 2., 0.]);
    let names = gltf
        .animations()
        .map(|clip| (clip.name().unwrap().to_owned(), clip.channels().count()))
        .collect::<Vec<_>>();
    assert_eq!(names, [("Reach".to_owned(), 3), ("Root".to_owned(), 1)]);
    let preview = model::preview(mesh)?;
    assert_eq!(preview.clips().len(), 2);
    assert!(preview
        .notice
        .unwrap()
        .contains("Clip \"Root\": bỏ 2/3 track không khớp xương"));
    Ok(())
}

#[test]
fn unity_dense_animation_exports_linear_samples_and_constant_tracks() -> Result<()> {
    use gltf::animation::{util::ReadOutputs, Interpolation};
    use unity_animation_fixture::dense_clip;
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    use unity_rig_fixture::{game_object, positioned, renderer, transform};

    let temp = tempfile::tempdir()?;
    let mesh = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let renderer = renderer(107, &[(0, 601), (0, 603)]);
    let root = transform(501, 0, &[603]);
    let child = positioned(503, 601, &[], [1., 1.5, 0.]);
    let hip_name = game_object("Hips", 601);
    let forearm_name = game_object("Forearm", 603);
    let good = dense_clip("ReachDense", false, "Hips/Forearm");
    let mixed = dense_clip("Missing stream data", true, "Hips/Forearm");
    let missing = dense_clip("Unknown bone", false, "Hips/Hidden");
    let wrong_records = &good[..good.len() - 50];
    let file = serialized_fixture::pack(
        22,
        false,
        false,
        &[
            (43, 107, &mesh),
            (137, 701, &renderer),
            (4, 601, &root),
            (4, 603, &child),
            (1, 501, &hip_name),
            (1, 503, &forearm_name),
            (74, 801, &good),
            (74, 802, &mixed),
            (74, 803, &missing),
            (74, 804, wrong_records),
        ],
    );
    let path = temp.path().join("dense.bundle");
    fs::write(
        &path,
        unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("CAB-Dense", &file, 4)]),
    )?;
    let db = catalog::database(&temp.path().join("dense.sqlite3"))?;
    let (assets, summary) = scan(vec![path], &db)?;
    assert_eq!(summary.progress.warnings, 0);
    let mesh = assets
        .iter()
        .find(|asset| model::is_unity_mesh(asset))
        .unwrap();
    let target = jobs::output_dir(temp.path())?;
    let result = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![mesh.clone()],
            format: Format::Glb,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(
        result.log,
        [
            "Mesh-107.unityobj: Bỏ clip \"Missing stream data\": StreamedClip thiếu dữ liệu kênh",
            "Mesh-107.unityobj: Clip \"Unknown bone\": bỏ 2/3 track không khớp xương",
            "Mesh-107.unityobj: Bỏ clip \"ReachDense\": AnimationClip bị cắt ngắn"
        ]
    );
    let manifest = read_json(&target.join("manifest.json"))?;
    let gltf = gltf::Gltf::open(target.join(manifest["assets"][0]["path"].as_str().unwrap()))?;
    // The clip with an unknown bone keeps the one track that matches.
    assert_eq!(gltf.animations().len(), 2);
    let partial = gltf
        .animations()
        .find(|clip| clip.name() == Some("Unknown bone"))
        .unwrap();
    assert_eq!(partial.channels().count(), 1);
    let animation = gltf
        .animations()
        .find(|clip| clip.name() == Some("ReachDense"))
        .unwrap();
    assert_eq!(animation.channels().count(), 3);
    for channel in animation.channels() {
        assert_eq!(channel.sampler().interpolation(), Interpolation::Linear);
        let reader = channel.reader(|_| gltf.blob.as_deref());
        let times = reader.read_inputs().unwrap().collect::<Vec<_>>();
        match reader.read_outputs().unwrap() {
            ReadOutputs::Translations(values) => {
                assert_eq!(channel.target().node().name(), Some("Hips"));
                assert_eq!(times, [0.25, 0.75, 1.25]);
                assert_eq!(
                    values.collect::<Vec<_>>(),
                    [[0., 0., 0.], [-0.3, 0., 0.], [-1., 0., 0.]]
                );
            }
            ReadOutputs::Rotations(values) => {
                assert_eq!(channel.target().node().name(), Some("Forearm"));
                assert_eq!(times, [0.25, 0.75, 1.25]);
                // Last key is sign-flipped in Unity and normalized to the continuous equivalent.
                assert_eq!(values.into_f32().last().unwrap(), [0., 0., -1., 0.]);
            }
            ReadOutputs::Scales(values) => {
                assert_eq!(times, [0.25, 1.25]);
                assert_eq!(values.collect::<Vec<_>>(), [[1.25, 1., 1.]; 2]);
            }
            _ => panic!("Kênh DenseClip không hợp lệ"),
        }
    }
    let preview = model::preview(mesh)?;
    assert!(preview.clips()[0].playable);
    let x = |t| preview.pose(Some(0), t, true).bones[0][0][0];
    assert!(((x(0.5) - x(0.25)) / (x(1.25) - x(0.25)) - 0.15).abs() < 1e-5);
    let unsupported = assets
        .iter()
        .find(|a| a.name == "AnimationClip-802.unityobj")
        .unwrap();
    assert_eq!(source::bytes(unsupported, 8192)?, mixed);
    Ok(())
}

#[test]
fn unity_streamed_animation_preserves_cubic_and_step_across_generic_clips() -> Result<()> {
    use gltf::animation::{util::ReadOutputs, Interpolation};
    use unity_animation_fixture::stream_clip;
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    use unity_rig_fixture::{game_object, positioned, renderer, transform};

    let temp = tempfile::tempdir()?;
    let mesh = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let renderer = renderer(107, &[(0, 601), (0, 603)]);
    let root = transform(501, 0, &[603]);
    let child = positioned(503, 601, &[], [1., 1.5, 0.]);
    let hip_name = game_object("Hips", 601);
    let forearm_name = game_object("Forearm", 603);
    let cubic = stream_clip("ReachStream", "Hips/Forearm", false);
    let step = stream_clip("StepStream", "Hips/Forearm", true);
    let mut corrupt = cubic.clone();
    let sentinel = corrupt
        .windows(4)
        .position(|word| word == f32::NEG_INFINITY.to_le_bytes())
        .unwrap();
    // Replace a scalar index in the first real frame with an out-of-range index.
    corrupt[sentinel + 36..sentinel + 40].copy_from_slice(&7u32.to_le_bytes());
    let file = serialized_fixture::pack(
        22,
        false,
        false,
        &[
            (43, 107, &mesh),
            (137, 701, &renderer),
            (4, 601, &root),
            (4, 603, &child),
            (1, 501, &hip_name),
            (1, 503, &forearm_name),
            (74, 801, &cubic),
            (74, 802, &step),
            (74, 803, &corrupt),
        ],
    );
    let path = temp.path().join("stream.bundle");
    fs::write(
        &path,
        unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("CAB-Stream", &file, 4)]),
    )?;
    let db = catalog::database(&temp.path().join("stream.sqlite3"))?;
    let (assets, _) = scan(vec![path], &db)?;
    let mesh = assets
        .iter()
        .find(|asset| model::is_unity_mesh(asset))
        .unwrap();
    let output = jobs::output_dir(temp.path())?;
    let result = jobs::execute(
        &db,
        &Job::Export {
            target: output.clone(),
            assets: vec![mesh.clone()],
            format: Format::Glb,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(
        result.log,
        ["Mesh-107.unityobj: Bỏ clip \"ReachStream\": Chỉ số kênh StreamedClip không hợp lệ"]
    );
    let manifest = read_json(&output.join("manifest.json"))?;
    let gltf = gltf::Gltf::open(output.join(manifest["assets"][0]["path"].as_str().unwrap()))?;
    assert_eq!(gltf.animations().len(), 2);
    for animation in gltf.animations() {
        let cubic = animation.name() == Some("ReachStream");
        assert_eq!(animation.channels().count(), if cubic { 3 } else { 2 });
        for channel in animation.channels() {
            let reader = channel.reader(|_| gltf.blob.as_deref());
            let times = reader.read_inputs().unwrap().collect::<Vec<_>>();
            match reader.read_outputs().unwrap() {
                ReadOutputs::Translations(values) => {
                    assert_eq!(times, [0., 0.5, 1.]);
                    if cubic {
                        assert_eq!(
                            channel.sampler().interpolation(),
                            Interpolation::CubicSpline
                        );
                        let values = values.collect::<Vec<_>>();
                        assert_eq!(
                            values[3..6],
                            [[-1.5, 0., 0.], [-0.5, 0.25, 0.], [-1.5, 0., 0.]]
                        );
                    } else {
                        assert_eq!(channel.sampler().interpolation(), Interpolation::Step);
                        assert_eq!(
                            values.collect::<Vec<_>>(),
                            [[0., 0.25, 0.], [0., 0.25, 0.], [-1., 0.25, 0.]]
                        );
                    }
                }
                ReadOutputs::Rotations(_) => {
                    assert!(cubic);
                    assert_eq!(times, [0.25, 0.75, 1.25]);
                    assert_eq!(channel.sampler().interpolation(), Interpolation::Linear);
                }
                ReadOutputs::Scales(values) => {
                    assert_eq!(times, [0., if cubic { 1.25 } else { 1. }]);
                    assert_eq!(values.collect::<Vec<_>>(), [[1.25, 1., 1.]; 2]);
                }
                _ => panic!("Kênh StreamedClip không hợp lệ"),
            }
        }
    }
    let preview = model::preview(mesh)?;
    let sample = |clip, time| preview.pose(Some(clip), time, true).bones[0][0][0];
    assert!(preview.clips().iter().all(|clip| clip.playable));
    assert!(
        ((sample(0, 0.25) - sample(0, 0.)) / (sample(0, 1.) - sample(0, 0.)) - 0.15625).abs()
            < 1e-5
    );
    assert_eq!(sample(1, 0.99), sample(1, 0.));
    assert_ne!(sample(1, 1.), sample(1, 0.));
    let original = assets
        .iter()
        .find(|asset| asset.name == "AnimationClip-803.unityobj")
        .unwrap();
    assert_eq!(source::bytes(original, 8192)?, corrupt);
    Ok(())
}

#[test]
fn unity_legacy_euler_exports_full_turns_and_applies_serialized_axis_order() -> Result<()> {
    use glam::{Quat, Vec3};
    use gltf::animation::{util::ReadOutputs, Interpolation};
    use unity_animation_fixture::euler_clip;
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    use unity_rig_fixture::{game_object, positioned, renderer, transform};

    let temp = tempfile::tempdir()?;
    let mesh = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let renderer = renderer(107, &[(0, 601), (0, 603)]);
    let root = transform(501, 0, &[603]);
    let forearm = positioned(503, 601, &[], [1., 1.5, 0.]);
    let hips_name = game_object("Hips", 601);
    let forearm_name = game_object("Forearm", 603);
    let spin = euler_clip("SpinEuler", "Hips/Forearm", 4, [0., 0., 360.]);
    let compound = euler_clip("CompoundEuler", "Hips/Forearm", 4, [90., 60., 120.]);
    let xyz = euler_clip("XYZ", "Hips/Forearm", 0, [90., 60., 120.]);
    let invalid = euler_clip("InvalidOrder", "Hips/Forearm", 6, [90., 60., 120.]);
    let too_many = euler_clip("TooMany", "Hips/Forearm", 4, [0., 0., 1e8]);
    let assets = serialized_fixture::pack(
        22,
        false,
        false,
        &[
            (43, 107, &mesh),
            (137, 701, &renderer),
            (4, 601, &root),
            (4, 603, &forearm),
            (1, 501, &hips_name),
            (1, 503, &forearm_name),
            (74, 801, &spin),
            (74, 802, &compound),
            (74, 803, &xyz),
            (74, 804, &invalid),
            (74, 805, &too_many),
        ],
    );
    let path = temp.path().join("euler.bundle");
    fs::write(
        &path,
        unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("CAB-Euler", &assets, 4)]),
    )?;
    let db = catalog::database(&temp.path().join("euler.sqlite3"))?;
    let (assets, _) = scan(vec![path], &db)?;
    let mesh = assets
        .iter()
        .find(|asset| model::is_unity_mesh(asset))
        .unwrap();
    let glb = model::unity_mesh_glb(mesh)?;
    let gltf = gltf::Gltf::from_slice(&glb)?;
    assert_eq!(gltf.animations().len(), 3);
    for animation in gltf.animations() {
        let channel = animation.channels().next().unwrap();
        assert_eq!(animation.channels().count(), 1);
        assert_eq!(channel.target().node().name(), Some("Forearm"));
        assert_eq!(channel.sampler().interpolation(), Interpolation::Linear);
        let reader = channel.reader(|_| gltf.blob.as_deref());
        let times = reader.read_inputs().unwrap().collect::<Vec<_>>();
        let ReadOutputs::Rotations(values) = reader.read_outputs().unwrap() else {
            panic!("Kênh Euler không được xuất thành quaternion")
        };
        let values = values.into_f32().map(Quat::from_array).collect::<Vec<_>>();
        assert_eq!(times.len(), values.len());
        assert_eq!(times[0], 0.);
        assert_eq!(times[times.len() - 1], 1.);
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(values.windows(2).all(|pair| pair[0].dot(pair[1]) > 0.));
        for (&time, actual) in times.iter().zip(&values) {
            let blend = time * time * (3. - 2. * time);
            let [x, y, z] = if animation.name() == Some("SpinEuler") {
                [0., 0., -360.]
            } else {
                [90., -60., -120.]
            }
            .map(|degrees: f32| (degrees * blend).to_radians());
            let [x, y, z] = [
                Quat::from_rotation_x(x),
                Quat::from_rotation_y(y),
                Quat::from_rotation_z(z),
            ];
            let expected = if animation.name() == Some("XYZ") {
                z * y * x
            } else {
                y * x * z
            };
            assert!((*actual * Vec3::X).distance(expected * Vec3::X) < 1e-5);
            assert!((*actual * Vec3::Y).distance(expected * Vec3::Y) < 1e-5);
        }
        if animation.name() == Some("SpinEuler") {
            assert!(values[0].dot(values[values.len() - 1]) < -0.9999);
            // Verify interpolation between exported samples against the original cubic.
            let t = 0.25f32;
            let next = times.partition_point(|&time| time < t);
            let mix = (t - times[next - 1]) / (times[next] - times[next - 1]);
            let actual = values[next - 1].slerp(values[next], mix);
            let expected = Quat::from_rotation_z(-360f32.to_radians() * 0.15625);
            assert!((actual * Vec3::X).distance(expected * Vec3::X) < 0.002);
        }
    }
    let preview = model::preview(mesh)?;
    assert_eq!(preview.clips().len(), 3);
    assert!(preview.clips().iter().all(|clip| clip.playable));
    let original = assets
        .iter()
        .find(|asset| asset.name == "AnimationClip-804.unityobj")
        .unwrap();
    assert_eq!(source::bytes(original, 8192)?, invalid);
    Ok(())
}

#[test]
fn unity_generic_euler_preserves_sparse_dense_and_constant_rotations() -> Result<()> {
    use glam::{Quat, Vec3};
    use gltf::animation::{util::ReadOutputs, Interpolation, Property};
    use unity_animation_fixture::{generic_euler, GenericEuler};
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    use unity_rig_fixture::{game_object, positioned, renderer, transform};

    let temp = tempfile::tempdir()?;
    let mesh = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let renderer = renderer(107, &[(0, 601), (0, 603)]);
    let root = transform(501, 0, &[603]);
    let forearm = positioned(503, 601, &[], [1., 1.5, 0.]);
    let hips_name = game_object("Hips", 601);
    let forearm_name = game_object("Forearm", 603);
    let stream = generic_euler("EulerStream", "Hips/Forearm", GenericEuler::Streamed);
    let step = generic_euler("EulerStep", "Hips/Forearm", GenericEuler::Step);
    let dense = generic_euler("EulerDense", "Hips/Forearm", GenericEuler::Dense);
    let constant = generic_euler("EulerConstant", "Hips/Forearm", GenericEuler::Constant);
    let mut truncated = constant.clone();
    truncated.truncate(truncated.len() - 20);
    let assets = serialized_fixture::pack(
        22,
        false,
        false,
        &[
            (43, 107, &mesh),
            (137, 701, &renderer),
            (4, 601, &root),
            (4, 603, &forearm),
            (1, 501, &hips_name),
            (1, 503, &forearm_name),
            (74, 801, &stream),
            (74, 802, &step),
            (74, 803, &dense),
            (74, 804, &constant),
            (74, 805, &truncated),
        ],
    );
    let path = temp.path().join("generic-euler.bundle");
    fs::write(
        &path,
        unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("CAB-GenericEuler", &assets, 4)]),
    )?;
    let db = catalog::database(&temp.path().join("generic-euler.sqlite3"))?;
    let (assets, _) = scan(vec![path], &db)?;
    let mesh = assets
        .iter()
        .find(|asset| model::is_unity_mesh(asset))
        .unwrap();
    let target = jobs::output_dir(temp.path())?;
    let result = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![mesh.clone()],
            format: Format::Glb,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(
        result.log,
        ["Mesh-107.unityobj: Bỏ clip \"EulerConstant\": AnimationClip bị cắt ngắn"]
    );
    let manifest = read_json(&target.join("manifest.json"))?;
    let gltf = gltf::Gltf::open(target.join(manifest["assets"][0]["path"].as_str().unwrap()))?;
    assert_eq!(gltf.animations().len(), 4);
    for animation in gltf.animations() {
        let name = animation.name().unwrap();
        assert_eq!(
            animation.channels().count(),
            if name == "EulerDense" { 3 } else { 2 }
        );
        let channel = animation
            .channels()
            .find(|channel| channel.target().property() == Property::Rotation)
            .unwrap();
        assert_eq!(channel.target().node().name(), Some("Forearm"));
        let reader = channel.reader(|_| gltf.blob.as_deref());
        let times = reader.read_inputs().unwrap().collect::<Vec<_>>();
        let ReadOutputs::Rotations(values) = reader.read_outputs().unwrap() else {
            panic!("Kênh Euler Generic thiếu quaternion");
        };
        let values = values.into_f32().map(Quat::from_array).collect::<Vec<_>>();
        let interpolation = if name == "EulerStep" {
            Interpolation::Step
        } else {
            Interpolation::Linear
        };
        assert_eq!(channel.sampler().interpolation(), interpolation);
        assert_eq!(times.len(), values.len());
        assert_eq!(
            times[0],
            if matches!(name, "EulerDense" | "EulerConstant") {
                0.25
            } else {
                0.
            }
        );
        assert_eq!(
            times[times.len() - 1],
            if matches!(name, "EulerDense" | "EulerConstant") {
                1.25
            } else {
                1.
            }
        );
        if name == "EulerStep" {
            assert_eq!(times, [0., 0.5, 1.]);
        } else {
            assert!(times.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(values.windows(2).all(|pair| pair[0].dot(pair[1]) > 0.));
        }
        for (&time, actual) in times.iter().zip(&values) {
            let [x, y, z] = match name {
                "EulerStream" => {
                    let blend = time * time * (3. - 2. * time);
                    [90. * blend, 60. * time, 360. * blend]
                }
                "EulerStep" => [
                    0.,
                    if time == 1. { 60. } else { 0. },
                    if time >= 0.5 { 180. } else { 0. },
                ],
                "EulerDense" => [0., 0., 360. * (time - 0.25)],
                "EulerConstant" => [90., 60., 120.],
                _ => panic!("Clip Euler Generic không mong đợi"),
            }
            .map(f32::to_radians);
            let expected =
                Quat::from_rotation_y(-y) * Quat::from_rotation_x(x) * Quat::from_rotation_z(-z);
            assert!((*actual * Vec3::X).distance(expected * Vec3::X) < 1e-5);
            assert!((*actual * Vec3::Y).distance(expected * Vec3::Y) < 1e-5);
        }
        if name == "EulerDense" {
            assert!(values[0].dot(values[values.len() - 1]) < -0.9999);
        }
    }
    let preview = model::preview(mesh)?;
    assert_eq!(preview.clips().len(), 4);
    assert!(preview.clips().iter().all(|clip| clip.playable));
    let original = assets
        .iter()
        .find(|asset| asset.name == "AnimationClip-805.unityobj")
        .unwrap();
    assert_eq!(source::bytes(original, 8192)?, truncated);
    Ok(())
}

#[test]
fn unity_legacy_packed_rotation_decodes_all_component_selectors_and_delta_times() -> Result<()> {
    use glam::{Quat, Vec3};
    use gltf::animation::{util::ReadOutputs, Interpolation, Property};
    use unity_animation_fixture::packed_clip;
    use unity_mesh_fixture::{pack_skin, SkinFixture};
    use unity_rig_fixture::{game_object, positioned, renderer, transform};

    let temp = tempfile::tempdir()?;
    let mesh = pack_skin(
        SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let renderer = renderer(107, &[(0, 601), (0, 603)]);
    let root = transform(501, 0, &[603]);
    let forearm = positioned(503, 601, &[], [1., 1.5, 0.]);
    let hips_name = game_object("Hips", 601);
    let forearm_name = game_object("Forearm", 603);
    let clip = packed_clip("ReachPacked", "Hips/Forearm", [12, 25, 38, 50]);
    let duplicate = packed_clip("DuplicateTime", "Hips/Forearm", [12, 25, 0, 50]);
    let truncated = &clip[..50];
    let assets = serialized_fixture::pack(
        22,
        false,
        false,
        &[
            (43, 107, &mesh),
            (137, 701, &renderer),
            (4, 601, &root),
            (4, 603, &forearm),
            (1, 501, &hips_name),
            (1, 503, &forearm_name),
            (74, 801, &clip),
            (74, 802, &duplicate),
            (74, 803, truncated),
        ],
    );
    let path = temp.path().join("packed-rotation.bundle");
    fs::write(
        &path,
        unity_fixture::pack(
            7,
            "2022.3.20f1",
            0x203,
            &[("CAB-PackedRotation", &assets, 4)],
        ),
    )?;
    let db = catalog::database(&temp.path().join("packed.sqlite3"))?;
    let (assets, _) = scan(vec![path], &db)?;
    let mesh = assets
        .iter()
        .find(|asset| model::is_unity_mesh(asset))
        .unwrap();
    let target = jobs::output_dir(temp.path())?;
    let result = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![mesh.clone()],
            format: Format::Glb,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(
        result.log,
        [
            "Mesh-107.unityobj: Bỏ clip \"DuplicateTime\": Các mốc thời gian xoay nén không tăng",
            "Mesh-107.unityobj: Bỏ clip \"ReachPacked\": AnimationClip bị cắt ngắn"
        ]
    );
    let manifest = read_json(&target.join("manifest.json"))?;
    let gltf = gltf::Gltf::open(target.join(manifest["assets"][0]["path"].as_str().unwrap()))?;
    assert_eq!(gltf.animations().len(), 1);
    let animation = gltf.animations().next().unwrap();
    assert_eq!(animation.name(), Some("ReachPacked"));
    assert_eq!(animation.channels().count(), 2);
    for channel in animation.channels() {
        let reader = channel.reader(|_| gltf.blob.as_deref());
        let times = reader.read_inputs().unwrap().collect::<Vec<_>>();
        if channel.target().property() == Property::Translation {
            assert_eq!(
                channel.sampler().interpolation(),
                Interpolation::CubicSpline
            );
            assert_eq!(times, [0., 1.]);
            continue;
        }
        assert_eq!(channel.target().node().name(), Some("Forearm"));
        assert_eq!(channel.sampler().interpolation(), Interpolation::Linear);
        assert_eq!(times, [0.12, 0.37, 0.75, 1.25]);
        let ReadOutputs::Rotations(values) = reader.read_outputs().unwrap() else {
            panic!("Thiếu khóa quaternion nén");
        };
        let values = values.into_f32().map(Quat::from_array).collect::<Vec<_>>();
        let expected = [
            Quat::IDENTITY,
            Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2),
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            Quat::from_rotation_y(std::f32::consts::PI),
        ];
        assert_eq!(values.len(), expected.len());
        assert!(values.windows(2).all(|pair| pair[0].dot(pair[1]) >= 0.));
        for (actual, expected) in values.into_iter().zip(expected) {
            assert!((actual.length_squared() - 1.).abs() < 1e-5);
            assert!((actual * Vec3::X).distance(expected * Vec3::X) < 0.008);
            assert!((actual * Vec3::Y).distance(expected * Vec3::Y) < 0.008);
        }
    }
    let preview = model::preview(mesh)?;
    assert_eq!(preview.clips().len(), 1);
    assert!(preview.clips()[0].playable);
    let original = assets
        .iter()
        .find(|asset| asset.name == "AnimationClip-803.unityobj")
        .unwrap();
    assert_eq!(source::bytes(original, 8192)?, truncated);
    Ok(())
}

#[test]
fn game_folder_scan_finds_unity_data_and_keeps_supported_archives() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let library = temp.path().join("Thư viện game");
    let unity = library.join("Steam").join("Trò chơi Unity");
    let data = unity.join("Hành trình_Data");
    let streaming = data.join("StreamingAssets").join("aa").join("Windows");
    let godot = library.join("Trò chơi Godot");
    let neighbor = library.join("Trò chơi Godot 2");
    let dlc = unity.join("DLC");
    let unrelated = unity.join("Launcher");
    let runtime = data.join("Managed");
    let previous_export = godot.join("GameAssets-test");
    let empty = temp.path().join("Trò chơi chưa hỗ trợ");
    for dir in [
        &streaming,
        &unrelated,
        &runtime,
        &previous_export,
        &neighbor,
        &empty,
        &dlc,
    ] {
        fs::create_dir_all(dir)?;
    }
    let texture = data.join("texture.png");
    png(&texture)?;
    let pixels = fs::read(&texture)?;
    png(&unrelated.join("launcher.png"))?;
    png(&runtime.join("runtime.png"))?;
    png(&previous_export.join("old-export.png"))?;
    fs::write(unity.join("Hành trình.exe"), b"MZ")?;
    fs::write(data.join("player.log"), b"text")?;
    fs::write(
        data.join("resources.assets"),
        serialized_fixture::pack(22, false, false, &[]),
    )?;
    fs::write(
        streaming.join("characters.bundle"),
        unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("image.png", &pixels, 0)]),
    )?;
    fs::write(
        dlc.join("extra-content.dat"),
        unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("extra.png", &pixels, 0)]),
    )?;
    fs::write(godot.join("game.exe"), b"MZ")?;
    fs::write(
        godot.join("game.pck"),
        pck_fixture::pack(4, 2, &[("art/icon.png", &pixels, 0)]),
    )?;
    png(&neighbor.join("neighbor.png"))?;
    fs::write(empty.join("data.bin"), b"unknown")?;

    let db = catalog::database(&temp.path().join("auto.sqlite3"))?;
    let summary = jobs::execute(
        &db,
        &Job::ScanGame {
            roots: vec![library.clone(), empty],
        },
        &Control::default(),
        |_| {},
    )?;
    let assets = catalog::assets(&db)?;
    assert_eq!(summary.progress.done, assets.len());
    assert_eq!(summary.progress.warnings, 1);
    assert!(summary
        .log
        .iter()
        .any(|line| line.contains("Hành trình_Data")));
    assert!(summary
        .log
        .iter()
        .any(|line| line.contains("Không tìm thấy dữ liệu")));
    assert!(assets
        .iter()
        .any(|asset| asset.format == "UNITY SERIALIZED"));
    assert!(assets.iter().any(|asset| asset.format == "UNITYFS"));
    assert!(assets.iter().any(|asset| asset.format == "PCK"));
    let images: Vec<_> = assets
        .iter()
        .filter(|asset| asset.format == "PNG")
        .collect();
    assert_eq!(images.len(), 5);
    for asset in images {
        assert_eq!(source::bytes(asset, 1024)?, pixels);
        assert!(matches!(
            asset.name.as_str(),
            "texture.png"
                | "image.png"
                | "extra.png"
                | "art/icon.png"
                | "icon.png"
                | "neighbor.png"
        ));
    }
    assert!(!assets.iter().any(|asset| asset.group == Group::Unknown));

    // Persist the folders across restarts and use the physical archive path
    // for entries stored inside either UnityFS or Godot PCK.
    drop(db);
    let db = catalog::database(&temp.path().join("auto.sqlite3"))?;
    let unity_path = unity.canonicalize()?;
    let godot_path = godot.canonicalize()?;
    let folders = catalog::source_folders(&db)?;
    assert_eq!(
        folders,
        [
            library.canonicalize()?,
            unity_path.clone(),
            godot_path.clone()
        ]
        .into_iter()
        .collect()
    );
    let unity_images = assets
        .iter()
        .filter(|asset| asset.format == "PNG" && asset.in_source_folder(Some(&unity_path)))
        .map(|asset| asset.name.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        unity_images,
        ["extra.png", "image.png", "texture.png"]
            .into_iter()
            .collect()
    );
    let selected = assets
        .into_iter()
        .filter(|asset| asset.format == "PNG" && asset.in_source_folder(Some(&godot_path)))
        .collect::<Vec<_>>();
    assert_eq!(selected.len(), 1);
    assert!(matches!(selected[0].origin, Origin::Pck(_)));
    let target = jobs::output_dir(temp.path())?;
    let export = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: selected,
            format: Format::Png,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(export.progress.done, 1);
    assert_eq!(export.progress.warnings, 0);
    let manifest = read_json(&target.join("manifest.json"))?;
    assert_eq!(manifest["assets"].as_array().unwrap().len(), 1);

    let manual = catalog::database(&temp.path().join("manual.sqlite3"))?;
    let (assets, _) = scan(vec![unity], &manual)?;
    assert!(assets.iter().any(|asset| asset.name == "launcher.png"));
    assert!(assets.iter().any(|asset| asset.name == "player.log"));
    Ok(())
}

#[test]
fn automatic_export_converts_mixed_assets_and_keeps_undecodable_bytes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let picture = RgbaImage::from_pixel(4, 2, Rgba([38, 167, 216, 103]));
    let original_png = temp.path().join("original.png");
    picture.save(&original_png)?;
    let png_bytes = fs::read(&original_png)?;
    let packed = temp.path().join("art.ctex");
    fs::write(&packed, ctex_fixture::wrap(1, 5, 4, 2, &[&png_bytes]))?;
    let broken = temp.path().join("broken.ctex");
    fs::write(&broken, b"GST2invalid")?;
    let json = temp.path().join("meta.json");
    fs::write(&json, br#"{"name":"sample"}"#)?;
    let mesh = temp.path().join("mesh.assets");
    let raw = unity_mesh_fixture::pack(false, 0, 3);
    fs::write(
        &mesh,
        serialized_fixture::pack(22, false, false, &[(43, 1, &raw)]),
    )?;
    let db = catalog::database(&temp.path().join("auto.sqlite3"))?;
    let (mut assets, _) = scan(vec![original_png, packed, broken, json, mesh], &db)?;
    assets.retain(|asset| asset.name != "mesh.assets");
    let target = jobs::output_dir(temp.path())?;
    let job = Job::Export {
        target: target.clone(),
        assets,
        format: Format::Auto,
    };
    for _ in 0..2 {
        let result = jobs::execute(&db, &job, &Control::default(), |_| {})?;
        assert_eq!(result.progress.done, 5);
        assert_eq!(result.progress.warnings, 1);
        assert!(result.log[0].contains("Đã xuất nguyên bản"));
    }
    let manifest = read_json(&target.join("manifest.json"))?;
    let rows = manifest["assets"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    let row = |name: &str| rows.iter().find(|row| row["name"] == name).unwrap();
    let path = |entry: &Value| target.join(entry["path"].as_str().unwrap());
    assert_eq!(row("art.ctex")["format"], "PNG");
    assert_eq!(image::open(path(row("art.ctex")))?.to_rgba8(), picture);
    assert_eq!(fs::read(path(row("original.png")))?, png_bytes);
    assert_eq!(fs::read(path(row("meta.json")))?, br#"{"name":"sample"}"#);
    assert_eq!(row("broken.ctex")["format"], "CTEX");
    assert!(row("broken.ctex")["fallback"]
        .as_str()
        .unwrap()
        .contains("PNG"));
    assert!(row("broken.ctex")["error"].is_null());
    assert_eq!(fs::read(path(row("broken.ctex")))?, b"GST2invalid");
    let glb = row("Mesh-1.unityobj");
    assert_eq!(glb["format"], "GLB");
    assert_eq!(gltf::Gltf::open(path(glb))?.meshes().count(), 1);
    let saved = catalog::assets(&db)?;
    assert!(saved
        .iter()
        .find(|asset| asset.name == "broken.ctex")
        .unwrap()
        .sha256
        .is_some());
    assert!(saved
        .iter()
        .find(|asset| asset.name == "art.ctex")
        .unwrap()
        .sha256
        .is_none());
    Ok(())
}

#[test]
fn unity_mesh_embeds_local_base_color_materials_and_rejects_ambiguous_slots() -> Result<()> {
    use gltf::image::Source;
    let temp = tempfile::tempdir()?;
    let mesh = unity_mesh_fixture::pack(false, 0, 3);
    let renderer = unity_rig_fixture::renderer_with_materials(107, &[], &[(0, 801), (0, 802)]);
    let conflict = unity_rig_fixture::renderer_with_materials(107, &[], &[(0, 802), (0, 801)]);
    let warm = unity_rig_fixture::material(
        "Màu nóng",
        "_BaseMap",
        (0, 901),
        [1., 0.5, 0.25, 1.],
        [2., 1.25, 0.125, 0.25],
    );
    let cool = unity_rig_fixture::material(
        "Màu lạnh",
        "_MainTex",
        (0, 901),
        [0.25, 0.5, 1., 1.],
        [1., 1., 0., 0.],
    );
    use model::WrappingMode::{ClampToEdge, MirroredRepeat, Repeat};
    for (case, (ambiguous, wrap_uv, expected_wrap)) in [
        (false, [2, 1], [MirroredRepeat, ClampToEdge]),
        (false, [0, 2], [Repeat, MirroredRepeat]),
        (false, [3, 0], [Repeat, Repeat]),
        (true, [1, 2], [ClampToEdge, MirroredRepeat]),
    ]
    .into_iter()
    .enumerate()
    {
        let texture = unity_texture_fixture::pack(
            true,
            unity_texture_fixture::Texture {
                width: 2,
                height: 2,
                format: 4,
                mips: 1,
                wrap_uv,
                stream: None,
                pixels: &[
                    210, 35, 57, 192, 65, 82, 121, 255, 79, 61, 12, 255, 24, 196, 88, 255,
                ],
            },
        );
        let mut objects: Vec<(i32, i64, &[u8])> = vec![
            (43, 107, &mesh),
            (137, 701, &renderer),
            (21, 801, &warm),
            (21, 802, &cool),
            (28, 901, &texture),
        ];
        if ambiguous {
            objects.push((137, 702, &conflict));
        }
        let serialized = serialized_fixture::pack(22, false, false, &objects);
        let path = temp.path().join(format!("material-{case}.bundle"));
        fs::write(
            &path,
            unity_fixture::pack(7, "2022.3.20f1", 0x203, &[("CAB-Mat", &serialized, 4)]),
        )?;
        let db = catalog::database(&temp.path().join(format!("material-{case}.sqlite3")))?;
        let (assets, _) = scan(vec![path], &db)?;
        let mesh = assets
            .iter()
            .find(|asset| model::is_unity_mesh(asset))
            .unwrap();
        let texture = assets
            .iter()
            .find(|asset| asset.name == "Texture2D-901.unityobj")
            .unwrap();
        let expected = game_asset_studio::media::decode(texture)?;
        let bytes = model::unity_mesh_glb(mesh)?;
        let glb = gltf::Gltf::from_slice(&bytes)?;
        let primitives = glb
            .meshes()
            .next()
            .unwrap()
            .primitives()
            .collect::<Vec<_>>();
        assert_eq!(primitives.len(), 2);
        if ambiguous {
            assert_eq!(glb.materials().len(), 0);
            assert_eq!(glb.images().len(), 0);
            continue;
        }
        assert_eq!(glb.images().len(), 1);
        let Source::View { view, mime_type } = glb.images().next().unwrap().source() else {
            panic!("Texture phải được nhúng trong GLB");
        };
        assert_eq!(mime_type, "image/png");
        assert_eq!(view.offset() % 4, 0);
        let blob = glb.blob.as_ref().unwrap();
        let decoded = image::load_from_memory(&blob[view.offset()..view.offset() + view.length()])?
            .to_rgba8();
        assert_eq!(decoded, expected);
        assert_eq!(glb.textures().len(), 1);
        assert_eq!(glb.samplers().len(), 1);
        let sampler = glb.textures().next().unwrap().sampler();
        assert_eq!([sampler.wrap_s(), sampler.wrap_t()], expected_wrap);
        let expected_uv = [
            [[0.125, 0.75], [1.125, -0.5], [2.125, 0.75]],
            [[0., 1.], [0.5, 0.], [1., 1.]],
        ];
        for (i, primitive) in primitives.iter().enumerate() {
            let uv = primitive
                .reader(|_| Some(blob.as_slice()))
                .read_tex_coords(0)
                .unwrap()
                .into_f32()
                .collect::<Vec<_>>();
            assert_eq!(uv, expected_uv[i].repeat(2));
            let material = primitive.material();
            assert_eq!(material.name(), Some(["Màu nóng", "Màu lạnh"][i]));
            assert!(material.double_sided());
            let pbr = material.pbr_metallic_roughness();
            assert_eq!(
                pbr.base_color_factor(),
                [[1., 0.5, 0.25, 1.], [0.25, 0.5, 1., 1.]][i]
            );
            assert_eq!(
                pbr.base_color_texture().unwrap().texture().source().index(),
                0
            );
        }
        let preview = model::preview(mesh)?;
        assert_eq!(preview.appearance.material(Some(0)).texture, Some(0));
        let texture = &preview.appearance.textures[&0];
        assert_eq!([texture.wrap_s, texture.wrap_t], expected_wrap);
        let preview = preview.surface_pose(None, 0., false);
        assert_eq!(preview.surfaces.len(), 2);
        for (surface, [a, b, c]) in preview.surfaces.iter().zip(expected_uv) {
            let uv = surface
                .vertices
                .iter()
                .map(|vertex| vertex.uv)
                .collect::<Vec<_>>();
            assert_eq!(uv, [a, c, b]);
        }
    }
    Ok(())
}

#[path = "fixture/mpk.rs"]
mod mpk_fixture;

#[test]
fn messiah_mpk_indexes_shards_and_exports_bounded_ranges() -> Result<()> {
    use game_asset_studio::media;
    let temp = tempfile::tempdir()?;
    let folder = temp.path().join("GameMau");
    fs::create_dir_all(&folder)?;
    let path = folder.join("Resources.mpkinfo");
    let first = folder.join("Resources.mpk");
    let second = folder.join("Resources123.MPK");
    let mut png = std::io::Cursor::new(Vec::new());
    media::Format::Png.encode(
        image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255])),
        &mut png,
    )?;
    let png = png.into_inner();
    let data = [b"unlisted".as_slice(), png.as_slice(), b"tail"].concat();
    fs::write(&first, data)?;
    fs::write(&second, b"EZSTopaque")?;
    let records = [
        (4, 0, 10, 123 << 1),
        (0x1122334401020304, 8, png.len() as u32, 0),
        (6, 10, u32::MAX, 0),
        (7, 0, 1, 18 << 1),
        (8, 0, 0, 1),
    ];
    let db = catalog::database(&temp.path().join("mpk.sqlite3"))?;
    for padded in [false, true] {
        fs::write(&path, mpk_fixture::index(&records, padded))?;
        let summary = jobs::execute(
            &db,
            &Job::ScanGame {
                roots: vec![folder.clone()],
            },
            &Control::default(),
            |_| {},
        )?;
        let assets = catalog::assets(&db)?;
        assert_eq!(
            assets
                .iter()
                .filter(|asset| matches!(asset.origin, Origin::Mpk(_)))
                .count(),
            2
        );
        assert!(summary.log.iter().any(|line| line.contains("vượt phạm vi")));
        assert!(summary.log.iter().any(|line| line.contains("thiếu 1 phần")));
        assert!(summary
            .log
            .iter()
            .any(|line| line.contains("Resources.mpkinfo")
                && line.contains("Nhận diện 0 mô hình 3D, 1 ảnh hoặc texture")
                && line.contains("1 mục chưa nhận diện nội dung")));
        let image = assets
            .iter()
            .find(|asset| matches!(asset.origin, Origin::Mpk(_)) && asset.format == "PNG")
            .unwrap();
        assert_eq!(media::decode(image)?.get_pixel(0, 0).0, [1, 2, 3, 255]);
        let target = jobs::output_dir(temp.path())?;
        let export = jobs::execute(
            &db,
            &Job::Export {
                target: target.clone(),
                assets: vec![image.clone()],
                format: media::Format::Original,
            },
            &Control::default(),
            |_| {},
        )?;
        assert_eq!(export.progress.warnings, 0);
        assert_eq!(export.progress.done, 1);
        let filename = format!("{}-{}", &image.id[..20], image.name);
        assert_eq!(fs::read(target.join("Images").join(filename))?, png);
        let shard = catalog::database(&temp.path().join(format!("shard-{padded}.sqlite3")))?;
        let (entries, second_scan) = scan(vec![second.clone()], &shard)?;
        assert_eq!(second_scan.progress.done, 2);
        let packed = entries
            .iter()
            .find(|asset| matches!(asset.origin, Origin::Mpk(_)) && asset.format == "EZST")
            .unwrap();
        assert_eq!(game_asset_studio::source::bytes(packed, 10)?, b"EZSTopaque");
    }
    let bare = folder.join("Unknown.mpk");
    fs::write(&bare, b"data")?;
    let (_, missing) = scan(vec![bare], &db)?;
    assert!(missing
        .log
        .iter()
        .any(|line| line.contains("Thiếu tệp .mpkinfo")));
    fs::write(&second, b"short")?;
    let packed = catalog::assets(&db)?
        .into_iter()
        .find(|asset| matches!(asset.origin, Origin::Mpk(_)) && asset.format == "EZST")
        .unwrap();
    assert!(game_asset_studio::source::bytes(&packed, 10).is_err());
    Ok(())
}

#[test]
fn messiah_folder_scan_pairs_each_shard_with_its_longest_index_stem() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let library = temp.path().join("Games");
    let folder = library.join("GameMau").join("Data");
    fs::create_dir_all(&folder)?;
    let shared_index = folder.join("Resources.mpkinfo");
    let exact_index = folder.join("Resources12.MPKINFO");
    let shard = folder.join("resources12.MpK");
    let numbered = folder.join("Resources123.mpk");
    let orphan = folder.join("Other.mpk");
    let mesh = mpk_fixture::zzz4(&messiah_mesh_fixture::pack(
        true,
        [0, 1, 2, 3, 4, 5],
        48,
        Some(&messiah_mesh_fixture::TANGENT_FRAMES),
    ));
    let texture = messiah_texture_fixture::pack(
        18,
        5,
        3,
        &[messiah_texture_fixture::Mip {
            width: 5,
            height: 3,
            pixels: &messiah_texture_fixture::BC1_BLOCKS,
            encrypted: false,
        }],
    );
    let base = [b"mesh".as_slice(), &texture].concat();
    fs::write(
        &shared_index,
        mpk_fixture::index(&[(1, 0, 4, 12 << 1)], false),
    )?;
    fs::write(
        &exact_index,
        mpk_fixture::index(
            &[
                (2, 0, 4, 0),
                (3, 0, mesh.len() as u32, 3 << 1),
                (5, 4, texture.len() as u32, 0),
            ],
            true,
        ),
    )?;
    fs::write(&shard, base)?;
    fs::write(&numbered, &mesh)?;
    fs::write(folder.join("Extra.mpk"), &mesh)?;
    fs::write(
        folder.join("Extra.mpkinfo"),
        mpk_fixture::index(&[(4, 0, mesh.len() as u32, 0)], false),
    )?;
    fs::write(&orphan, b"data")?;

    let db = catalog::database(&temp.path().join("folder.sqlite3"))?;
    let summary = jobs::execute(
        &db,
        &Job::ScanGame {
            roots: vec![library],
        },
        &Control::default(),
        |_| {},
    )?;
    let ids = |assets: &[Asset]| {
        let mut ids: Vec<_> = assets
            .iter()
            .filter_map(|asset| match &asset.origin {
                Origin::Mpk(entry) => Some(entry.file_id),
                _ => None,
            })
            .collect();
        ids.sort_unstable();
        ids
    };
    let assets = catalog::assets(&db)?;
    assert_eq!(ids(&assets), [2, 3, 4, 5]);
    let mut persisted = serde_json::to_value(&summary)?;
    let reopened: jobs::Summary = serde_json::from_value(persisted.clone())?;
    let (line, report) = reopened
        .mpk_results
        .iter()
        .find(|(_, report)| report.source.ends_with("Resources12.MPKINFO"))
        .unwrap();
    assert_eq!(reopened.log[*line], report.to_string());
    assert_eq!(report.archives.len(), 2);
    let scoped: Vec<_> = report.visual_assets(&assets).cloned().collect();
    assert_eq!(ids(&scoped), [3, 5]);
    persisted.as_object_mut().unwrap().remove("mpk_results");
    assert!(serde_json::from_value::<jobs::Summary>(persisted)?
        .mpk_results
        .is_empty());
    let target = jobs::output_dir(temp.path())?;
    let export = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: scoped,
            format: game_asset_studio::media::Format::Auto,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(export.progress.warnings, 0);
    assert_eq!(export.progress.done, 2);
    let manifest = read_json(&target.join("manifest.json"))?;
    let entries = manifest["assets"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries
        .iter()
        .all(|entry| entry["error"].is_null() && entry["fallback"].is_null()));
    let image_file = fs::read_dir(target.join("Images"))?.next().unwrap()?.path();
    assert_eq!(image_file.extension().unwrap(), "png");
    assert_eq!(image::open(image_file)?.to_rgba8().dimensions(), (5, 3));
    let model_file = fs::read_dir(target.join("Models"))?.next().unwrap()?.path();
    let glb = gltf::Gltf::open(model_file)?;
    assert_eq!(glb.meshes().next().unwrap().primitives().count(), 2);
    assert!(catalog::source_folders(&db)?.contains(&folder.canonicalize()?));
    assert!(summary
        .log
        .iter()
        .any(|line| line.contains("Other.mpk") && line.contains("Thiếu tệp .mpkinfo")));
    assert!(summary
        .log
        .iter()
        .any(|line| line.contains("Resources.mpkinfo") && line.contains("thiếu 1 phần")));

    assert!(summary
        .log
        .iter()
        .any(|line| line.contains("Resources12.MPKINFO")
            && line.contains("3 mục đã lập chỉ mục")
            && line.contains("Nhận diện 1 mô hình 3D, 1 ảnh hoặc texture")
            && line.contains("1 mục chưa nhận diện nội dung")));

    let explicit = catalog::database(&temp.path().join("explicit.sqlite3"))?;
    let (_, shared_summary) = scan(vec![shared_index], &explicit)?;
    assert!(shared_summary
        .log
        .iter()
        .any(|line| line.contains("thiếu 1 phần")));
    assert!(ids(&catalog::assets(&explicit)?).is_empty());
    let (assets, shard_summary) = scan(vec![numbered], &explicit)?;
    assert_eq!(ids(&assets), [3]);
    let report = shard_summary.mpk_results.values().next().unwrap();
    assert!(report.source.ends_with("Resources123.mpk"));
    assert_eq!(report.archives.len(), 1);
    assert!(report.contains(assets.iter().find(|a| a.format == "MESSIAH MESH").unwrap()));
    assert!(shard_summary
        .log
        .iter()
        .any(|line| line.contains("Resources123.mpk")
            && line.contains("Nhận diện 1 mô hình 3D, 0 ảnh hoặc texture")
            && line.contains("0 mục chưa nhận diện nội dung")));
    Ok(())
}

#[test]
fn mpk_scan_history_survives_exports_and_replaces_the_older_scan() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("jobs.sqlite3");
    let db = catalog::database(&path)?;
    let first = temp.path().join("First.mpkinfo");
    let second = temp.path().join("Second.mpkinfo");
    for index in [&first, &second] {
        fs::write(index.with_extension("mpk"), b"data")?;
        fs::write(index, mpk_fixture::index(&[(1, 0, 4, 0)], false))?;
    }
    let (_, scan_summary) = scan(vec![first.clone()], &db)?;
    // A scan from versions that saved only the latest job is promoted when replaced.
    catalog::set_state(&db, jobs::LAST_RUN, &scan_summary)?;
    for _ in 0..2 {
        let assets = catalog::assets(&db)?
            .into_iter()
            .filter(|asset| matches!(asset.origin, Origin::Mpk(_)))
            .collect();
        let request = Job::Export {
            target: jobs::output_dir(temp.path())?,
            assets,
            format: game_asset_studio::media::Format::Original,
        };
        catalog::set_state(&db, jobs::PENDING, &request)?;
        let export = jobs::execute(&db, &request, &Control::default(), |_| {})?;
        jobs::persist_summary(&db, &export)?;
        assert!(catalog::get_state::<Job>(&db, jobs::PENDING)?.is_none());
    }
    drop(db);
    let db = catalog::database(&path)?;
    let remembered = catalog::get_state::<jobs::Summary>(&db, jobs::LAST_MPK_SCAN)?.unwrap();
    assert_eq!(
        remembered.mpk_results.values().next().unwrap().source,
        first.canonicalize()?
    );
    let latest = catalog::get_state::<jobs::Summary>(&db, jobs::LAST_RUN)?.unwrap();
    assert!(latest.output.is_some());

    let (_, newer_scan) = scan(vec![second.clone()], &db)?;
    jobs::persist_summary(&db, &newer_scan)?;
    jobs::persist_summary(&db, &latest)?;
    let remembered = catalog::get_state::<jobs::Summary>(&db, jobs::LAST_MPK_SCAN)?.unwrap();
    assert_eq!(
        remembered.mpk_results.values().next().unwrap().source,
        second.canonicalize()?
    );
    Ok(())
}

#[test]
fn messiah_zzz4_previews_and_exports_inner_data_or_keeps_bad_blocks() -> Result<()> {
    use game_asset_studio::media;
    let temp = tempfile::tempdir()?;
    let index = temp.path().join("Resources.mpkinfo");
    let pack = temp.path().join("Resources.mpk");
    let mut png = std::io::Cursor::new(Vec::new());
    media::Format::Png.encode(
        image::RgbaImage::from_pixel(1, 1, image::Rgba([32, 80, 240, 255])),
        &mut png,
    )?;
    let png = png.into_inner();
    let unknown = b"payload with no recognized signature";
    let bad_block = b"ZZZ4\x40\x00\x00\x00\x00";
    let bad_size = b"ZZZ4\xff\xff\xff\xff\x00";
    let mut wrong_length = mpk_fixture::zzz4(unknown);
    wrong_length[4..8].copy_from_slice(&(unknown.len() as u32 + 1).to_le_bytes());
    let blocks = [
        mpk_fixture::zzz4(&png),
        bad_block.to_vec(),
        bad_size.to_vec(),
        wrong_length,
        mpk_fixture::zzz4(unknown),
    ];
    let mut bytes = Vec::new();
    let mut records = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        records.push((i as u64, bytes.len() as u32, block.len() as u32, 0));
        bytes.extend(block);
    }
    fs::write(&index, mpk_fixture::index(&records, false))?;
    fs::write(&pack, bytes)?;
    let db = catalog::database(&temp.path().join("catalog.sqlite3"))?;
    let (assets, summary) = scan(vec![index.clone()], &db)?;
    assert!(summary.log.iter().any(|line| line.contains("giữ nguyên 3")));
    let image = assets.iter().find(|asset| asset.format == "PNG").unwrap();
    assert_eq!(image.size, png.len() as u64);
    assert_eq!(media::decode(image)?.get_pixel(0, 0).0, [32, 80, 240, 255]);
    let target = jobs::output_dir(temp.path())?;
    let export = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![image.clone()],
            format: media::Format::Auto,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(export.progress.warnings, 0);
    let filename = format!("{}-{}", &image.id[..20], image.name);
    assert_eq!(fs::read(target.join("Images").join(filename))?, png);
    for (i, block) in blocks.iter().enumerate().take(4).skip(1) {
        let name = format!("{i:016x}.zzz4");
        let asset = assets.iter().find(|asset| asset.name == name).unwrap();
        assert_eq!(game_asset_studio::source::bytes(asset, 1024)?, *block);
    }
    let opaque = assets
        .iter()
        .find(|asset| asset.name == "0000000000000004.bin")
        .unwrap();
    assert_eq!(game_asset_studio::source::bytes(opaque, 1024)?, unknown);

    let mut legacy = image.clone();
    let Origin::Mpk(entry) = &mut legacy.origin else {
        unreachable!()
    };
    legacy.size = entry.stored_size.take().unwrap();
    legacy.name = "0000000000000000.zzz4".to_owned();
    legacy.format = "ZZZ4".to_owned();
    catalog::put(&db, &legacy)?;
    legacy.favorite = true;
    catalog::preferences(&db, &legacy)?;
    catalog::set_hash(&db, &legacy.id, "stored-byte-hash")?;
    let restored = catalog::assets(&db)?
        .into_iter()
        .find(|asset| asset.id == legacy.id)
        .unwrap();
    assert_eq!(
        game_asset_studio::source::bytes(&restored, 1024)?,
        blocks[0]
    );
    let (rescanned, _) = scan(vec![index], &db)?;
    let upgraded = rescanned
        .iter()
        .find(|asset| asset.id == legacy.id)
        .unwrap();
    assert!(upgraded.favorite);
    assert!(upgraded.sha256.is_none());
    assert_eq!(game_asset_studio::source::bytes(upgraded, 1024)?, png);
    Ok(())
}

#[path = "fixture/messiah_texture.rs"]
mod messiah_texture_fixture;

#[test]
fn messiah_textures_preview_and_export_largest_available_zstd_mip() -> Result<()> {
    use game_asset_studio::media;
    use messiah_texture_fixture::{pack, Mip, BC1_BLOCKS};
    let temp = tempfile::tempdir()?;
    let mut mip = Mip {
        width: 5,
        height: 3,
        pixels: &BC1_BLOCKS,
        encrypted: false,
    };
    let bc1 = pack(18, 5, 3, &[mip]);
    let compressed = mpk_fixture::zzz4(&bc1);
    let archive = temp.path().join("Texture.mpk");
    fs::write(&archive, &compressed)?;
    fs::write(
        temp.path().join("Texture.mpkinfo"),
        mpk_fixture::index(&[(3, 0, compressed.len() as u32, 0)], false),
    )?;
    let rgba = pack(
        3,
        4,
        2,
        &[
            Mip {
                width: 1,
                height: 1,
                pixels: &[1, 2, 3, 4],
                encrypted: false,
            },
            Mip {
                width: 2,
                height: 1,
                pixels: &[5, 6, 7, 8, 9, 10, 11, 12],
                encrypted: false,
            },
            Mip {
                width: 4,
                height: 2,
                pixels: &[0; 32],
                encrypted: true,
            },
        ],
    );
    let available = temp.path().join("Available.texture");
    fs::write(&available, rgba)?;
    mip = Mip {
        width: 5,
        height: 3,
        pixels: &BC1_BLOCKS,
        encrypted: true,
    };
    let encrypted = temp.path().join("Encrypted.texture");
    let payload = pack(18, 5, 3, &[mip]);
    fs::write(&encrypted, &payload)?;
    let corrupt = temp.path().join("Corrupt.texture");
    let mut oversized_window = bc1.clone();
    oversized_window[68] = 0;
    oversized_window[69] = 0xf8;
    fs::write(&corrupt, oversized_window)?;
    let db = catalog::database(&temp.path().join("texture.sqlite3"))?;
    let (assets, _) = scan(vec![archive, available, encrypted, corrupt], &db)?;
    let asset = assets
        .iter()
        .find(|a| matches!(a.origin, Origin::Mpk(_)))
        .unwrap();
    assert_eq!(asset.format, "MESSIAH TEXTURE");
    assert_eq!(asset.name, "0000000000000003.texture");
    let preview = media::decode(asset)?;
    assert_eq!(preview.dimensions(), (5, 3));
    assert_eq!(preview.get_pixel(0, 2).0, [255, 0, 0, 255]);
    assert_eq!(preview.get_pixel(4, 0).0, [0, 255, 0, 255]);

    let available = assets
        .iter()
        .find(|a| a.name == "Available.texture")
        .unwrap();
    let preview = media::decode(available)?;
    assert_eq!(preview.dimensions(), (2, 1));
    assert_eq!(preview.as_raw(), &[5, 6, 7, 8, 9, 10, 11, 12]);
    let encrypted = assets
        .iter()
        .find(|a| a.name == "Encrypted.texture")
        .unwrap();
    assert!(media::decode(encrypted)
        .unwrap_err()
        .to_string()
        .contains("EZST"));
    let corrupt = assets.iter().find(|a| a.name == "Corrupt.texture").unwrap();
    assert!(media::decode(corrupt)
        .unwrap_err()
        .to_string()
        .contains("64 MiB"));

    let target = jobs::output_dir(temp.path())?;
    let result = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![asset.clone(), encrypted.clone()],
            format: media::Format::Auto,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(result.progress.done, 2);
    let png = target
        .join("Images")
        .join(format!("{}-0000000000000003.png", &asset.id[..20]));
    assert_eq!(
        image::open(png)?.to_rgba8().get_pixel(4, 2).0,
        [0, 255, 0, 255]
    );
    let original = target
        .join("Images")
        .join(format!("{}-Encrypted.texture", &encrypted.id[..20]));
    assert_eq!(fs::read(original)?, payload);
    Ok(())
}

#[test]
fn messiah_mpk_decodes_zstd_entries_and_preserves_invalid_frames() -> Result<()> {
    use game_asset_studio::media;
    let temp = tempfile::tempdir()?;
    let pack = temp.path().join("Resource.mpk");
    let mut png = std::io::Cursor::new(Vec::new());
    media::Format::Png.encode(
        image::RgbaImage::from_pixel(1, 1, image::Rgba([8, 145, 251, 190])),
        &mut png,
    )?;
    let png = png.into_inner();
    let good = messiah_texture_fixture::zstd(&png);
    let mut bad = good.clone();
    bad[12] |= 4;
    bad.extend([0; 4]);
    let mut trailing = good.clone();
    trailing.push(0);
    let raw = b"plain-to-check-next-offset";
    let mut bytes = Vec::new();
    let mut records = Vec::new();
    for (index, data) in [good.as_slice(), &bad, &trailing, raw]
        .into_iter()
        .enumerate()
    {
        records.push((index as u64, bytes.len() as u32, data.len() as u32, 0));
        bytes.extend(data);
    }
    fs::write(&pack, bytes)?;
    fs::write(
        temp.path().join("Resource.mpkinfo"),
        mpk_fixture::index(&records, false),
    )?;
    let db = catalog::database(&temp.path().join("catalog.sqlite3"))?;
    let (assets, summary) = scan(vec![pack], &db)?;
    assert!(summary.log.iter().any(|line| line.contains("giữ nguyên 2")));
    let image = assets.iter().find(|asset| asset.format == "PNG").unwrap();
    assert!(image.detail.as_deref().unwrap().contains("ZSTD"));
    assert_eq!(media::decode(image)?.get_pixel(0, 0).0, [8, 145, 251, 190]);
    let target = jobs::output_dir(temp.path())?;
    let export = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![image.clone()],
            format: media::Format::Original,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(export.progress.warnings, 0);
    let filename = format!("{}-{}", &image.id[..20], image.name);
    assert_eq!(fs::read(target.join("Images").join(filename))?, png);
    for (name, expected) in [
        ("0000000000000001.zstd", bad.as_slice()),
        ("0000000000000002.zstd", trailing.as_slice()),
        ("0000000000000003.bin", raw.as_slice()),
    ] {
        let asset = assets.iter().find(|asset| asset.name == name).unwrap();
        assert_eq!(game_asset_studio::source::bytes(asset, 1024)?, expected);
    }
    Ok(())
}

#[path = "fixture/messiah_mesh.rs"]
mod messiah_mesh_fixture;

#[test]
fn messiah_static_mesh_previews_and_exports_geometry_and_subgrids() -> Result<()> {
    use game_asset_studio::media;
    let temp = tempfile::tempdir()?;
    let mesh = messiah_mesh_fixture::pack(true, [0, 1, 2, 3, 4, 5], 48, None);
    let compressed = mpk_fixture::zzz4(&mesh);
    let mpk = temp.path().join("Static.mpk");
    fs::write(&mpk, &compressed)?;
    fs::write(
        temp.path().join("Static.mpkinfo"),
        mpk_fixture::index(&[(0x445566, 0, compressed.len() as u32, 0)], false),
    )?;
    let loose = temp.path().join("IndexLast.mesh");
    fs::write(
        &loose,
        messiah_mesh_fixture::pack(false, [0, 1, 2, 3, 4, 5], 32, None),
    )?;
    let invalid = temp.path().join("BadSubgrid.mesh");
    let invalid_bytes = messiah_mesh_fixture::pack(true, [0, 1, 2, 3, 4, 6], 24, None);
    fs::write(&invalid, &invalid_bytes)?;
    let short = temp.path().join("CompactSubgrid.mesh");
    fs::write(
        &short,
        messiah_mesh_fixture::pack(false, [0, 1, 2, 3, 4, 5], 16, None),
    )?;
    let unaligned = temp.path().join("BadTableSize.mesh");
    fs::write(
        &unaligned,
        messiah_mesh_fixture::pack(true, [0, 1, 2, 3, 4, 5], 21, None),
    )?;
    let overlong = temp.path().join("UnexpectedExtraData.mesh");
    fs::write(
        &overlong,
        messiah_mesh_fixture::pack(true, [0, 1, 2, 3, 4, 5], 132, None),
    )?;
    let rig = temp.path().join("Skeleton.mesh");
    let mut rig_data = mesh.clone();
    rig_data[8..12].copy_from_slice(&1u32.to_le_bytes());
    fs::write(&rig, rig_data)?;

    let db = catalog::database(&temp.path().join("mesh.sqlite3"))?;
    let (assets, _) = scan(
        vec![mpk, loose, invalid, short, unaligned, overlong, rig],
        &db,
    )?;
    let bundled = assets
        .iter()
        .find(|a| matches!(a.origin, Origin::Mpk(_)))
        .unwrap();
    let loose = assets.iter().find(|a| a.name == "IndexLast.mesh").unwrap();
    assert_eq!(bundled.name, "0000000000445566.mesh");
    let short = assets
        .iter()
        .find(|a| a.name == "CompactSubgrid.mesh")
        .unwrap();
    for asset in [bundled, loose, short] {
        assert_eq!(asset.format, "MESSIAH MESH");
        let preview = model::preview(asset)?;
        assert_eq!(preview.surface_pose(None, 0.0, false).surfaces.len(), 2);
        let glb = gltf::Gltf::from_slice(&model::mesh_glb(asset)?)?;
        let meshes: Vec<_> = glb.meshes().collect();
        assert_eq!(meshes.len(), 1);
        for (i, primitive) in meshes[0].primitives().enumerate() {
            let reader = primitive.reader(|_| glb.blob.as_deref());
            let positions: Vec<_> = reader.read_positions().unwrap().collect();
            assert_eq!(positions.len(), 6);
            assert_eq!(positions[0], [-2., -1., 0.]);
            let normals: Vec<_> = reader.read_normals().unwrap().collect();
            assert!(normals[0][2] > 0.99);
            let uv: Vec<_> = reader.read_tex_coords(0).unwrap().into_f32().collect();
            assert_eq!(uv[2], [0.5, 0.0]);
            let colors: Vec<_> = reader.read_colors(0).unwrap().into_rgba_u8().collect();
            assert_eq!(colors[0], [230, 65, 45, 255]);
            let indices: Vec<_> = reader.read_indices().unwrap().into_u32().collect();
            let first = (i * 3) as u32;
            assert_eq!(indices, [first, first + 1, first + 2]);
        }
    }
    let rig = assets.iter().find(|a| a.name == "Skeleton.mesh").unwrap();
    assert_eq!(rig.group, Group::Unknown);
    let invalid = assets.iter().find(|a| a.name == "BadSubgrid.mesh").unwrap();
    assert!(model::mesh_glb(invalid).is_err());
    for name in ["BadTableSize.mesh", "UnexpectedExtraData.mesh"] {
        let asset = assets.iter().find(|a| a.name == name).unwrap();
        let error = model::mesh_glb(asset).unwrap_err();
        assert!(format!("{error:#}").contains("Kích thước bảng subgrid"));
    }
    let target = jobs::output_dir(temp.path())?;
    let summary = jobs::execute(
        &db,
        &Job::Export {
            target: target.clone(),
            assets: vec![bundled.clone(), invalid.clone()],
            format: media::Format::Auto,
        },
        &Control::default(),
        |_| {},
    )?;
    assert_eq!(summary.progress.done, 2);
    let glb_name = format!("{}-0000000000445566.glb", &bundled.id[..20]);
    assert_eq!(
        gltf::Gltf::open(target.join("Models").join(glb_name))?
            .meshes()
            .len(),
        1
    );
    let original = format!("{}-BadSubgrid.mesh", &invalid.id[..20]);
    assert_eq!(
        fs::read(target.join("Models").join(original))?,
        invalid_bytes
    );
    Ok(())
}

#[test]
fn messiah_mpk_streams_large_zstd_entries_and_keeps_truncated_frames() -> Result<()> {
    // Raw-block Zstandard frame with a 4-byte content size, split at the 128 KiB block limit.
    fn zstd(data: &[u8]) -> Vec<u8> {
        let size = data.len() as u32;
        let mut bytes = b"ZSTD".to_vec();
        bytes.extend(size.to_le_bytes());
        bytes.extend([0x28, 0xb5, 0x2f, 0xfd, 0xa0]);
        bytes.extend(size.to_le_bytes());
        let mut blocks = data.chunks(128 * 1024).peekable();
        while let Some(block) = blocks.next() {
            let last = u32::from(blocks.peek().is_none());
            bytes.extend(&(((block.len() as u32) << 3) | last).to_le_bytes()[..3]);
            bytes.extend(block);
        }
        bytes
    }

    let temp = tempfile::tempdir()?;
    let pack = temp.path().join("Resource.mpk");
    let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
    let good = zstd(&data);
    let truncated = good[..good.len() - 10].to_vec();
    let mut bytes = Vec::new();
    let mut records = Vec::new();
    for (index, entry) in [good.as_slice(), &truncated].into_iter().enumerate() {
        records.push((index as u64, bytes.len() as u32, entry.len() as u32, 0));
        bytes.extend(entry);
    }
    fs::write(&pack, bytes)?;
    fs::write(
        temp.path().join("Resource.mpkinfo"),
        mpk_fixture::index(&records, false),
    )?;
    let db = catalog::database(&temp.path().join("catalog.sqlite3"))?;
    let (assets, summary) = scan(vec![pack], &db)?;
    assert!(summary.log.iter().any(|line| line.contains("giữ nguyên 1")));
    let decoded = assets
        .iter()
        .find(|asset| asset.name == "0000000000000000.bin")
        .unwrap();
    assert_eq!(decoded.size, data.len() as u64);
    assert!(decoded.detail.as_deref().unwrap().contains("ZSTD"));
    assert_eq!(game_asset_studio::source::bytes(decoded, 1 << 20)?, data);
    let kept = assets
        .iter()
        .find(|asset| asset.name == "0000000000000001.zstd")
        .unwrap();
    assert_eq!(game_asset_studio::source::bytes(kept, 1 << 20)?, truncated);
    Ok(())
}

#[test]
fn messiah_mesh_exports_normalized_tangents_and_skips_invalid_frames() -> Result<()> {
    use messiah_mesh_fixture::{pack, TANGENT_FRAMES};
    let temp = tempfile::tempdir()?;
    let mut nonfinite = TANGENT_FRAMES;
    nonfinite[1][0] = 0x7e00;
    let mut mixed = TANGENT_FRAMES;
    mixed[0] = mixed[3];
    let mut zero_bitangent = TANGENT_FRAMES;
    zero_bitangent[5][5] = 0;
    let mut paths = Vec::new();
    for (i, frames) in [TANGENT_FRAMES, nonfinite, mixed, zero_bitangent]
        .iter()
        .enumerate()
    {
        let path = temp.path().join(format!("tangent-{i}.mesh"));
        fs::write(
            &path,
            pack(i.is_multiple_of(2), [0, 1, 2, 3, 4, 5], 48, Some(frames)),
        )?;
        paths.push(path);
    }
    let db = catalog::database(&temp.path().join("tangent.sqlite3"))?;
    let (assets, _) = scan(paths, &db)?;
    assert_eq!(assets.len(), 4);
    for asset in assets {
        let pre = model::preview(&asset)?;
        assert_eq!(pre.surface_pose(None, 0.0, false).surfaces.len(), 2);
        let glb = gltf::Gltf::from_slice(&model::mesh_glb(&asset)?)?;
        let mesh = glb.meshes().next().unwrap();
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|_| glb.blob.as_deref());
            let tangent = reader.read_tangents();
            if asset.name != "tangent-0.mesh" {
                assert!(tangent.is_none());
                continue;
            }
            let tangents: Vec<_> = tangent.unwrap().collect();
            let normals: Vec<_> = reader.read_normals().unwrap().collect();
            assert_eq!(tangents.len(), 6);
            for (i, ([x, y, z, sign], normal)) in tangents.into_iter().zip(normals).enumerate() {
                let axis = glam::Vec3::new(x, y, z);
                assert!((axis.length() - 1.).abs() < 1e-5);
                assert!(axis.dot(glam::Vec3::from_array(normal)).abs() < 1e-5);
                assert!(x > 0.99);
                assert_eq!(sign, if i < 3 { 1. } else { -1. });
            }
        }
    }
    Ok(())
}

#[test]
fn messiah_mpk_standard_zstd_end_to_end_image_and_mesh() -> Result<()> {
    fn raw_zstd_frame(data: &[u8]) -> Vec<u8> {
        let size = data.len() as u32;
        let mut bytes = vec![0x28, 0xb5, 0x2f, 0xfd, 0xa0];
        bytes.extend(size.to_le_bytes());
        let mut blocks = data.chunks(128 * 1024).peekable();
        while let Some(block) = blocks.next() {
            let last = u32::from(blocks.peek().is_none());
            bytes.extend(&(((block.len() as u32) << 3) | last).to_le_bytes()[..3]);
            bytes.extend(block);
        }
        bytes
    }

    let temp = tempfile::tempdir()?;
    let png_path = temp.path().join("sample.png");
    png(&png_path)?;
    let png = fs::read(&png_path)?;
    let mesh = messiah_mesh_fixture::pack(true, [0, 1, 2, 3, 4, 5], 48, None);
    let zstd_png = raw_zstd_frame(&png);
    let zstd_mesh = raw_zstd_frame(&mesh);
    let truncated = zstd_png[..zstd_png.len() - 4].to_vec();

    let mut blob = Vec::new();
    let mut records = Vec::new();
    for (id, entry) in [
        (0x10u64, zstd_png.as_slice()),
        (0x20u64, zstd_mesh.as_slice()),
        (0x30u64, truncated.as_slice()),
    ] {
        records.push((id, blob.len() as u32, entry.len() as u32, 0));
        blob.extend_from_slice(entry);
    }

    let pack = temp.path().join("StandardZstd.mpk");
    fs::write(&pack, &blob)?;
    fs::write(
        temp.path().join("StandardZstd.mpkinfo"),
        mpk_fixture::index(&records, false),
    )?;

    let db = catalog::database(&temp.path().join("standard_zstd.sqlite3"))?;
    let (assets, summary) = scan(vec![pack], &db)?;
    assert_eq!(assets.len(), 4);
    assert!(summary.log.iter().any(|line| line.contains("giữ nguyên 1")));

    let image = assets
        .iter()
        .find(|asset| asset.group == Group::Image)
        .expect("PNG entry decoded from standard Zstandard frame");
    assert_eq!(image.format, "PNG");
    let decoded = game_asset_studio::media::decode(image)?;
    assert!(decoded.width() > 0 && decoded.height() > 0);
    assert_eq!(game_asset_studio::source::bytes(image, 1 << 20)?, png);

    let model_asset = assets
        .iter()
        .find(|asset| asset.group == Group::Model)
        .expect("Messiah mesh entry decoded from standard Zstandard frame");
    let preview = model::preview(model_asset)?;
    assert_eq!(preview.surface_pose(None, 0.0, false).surfaces.len(), 2);
    assert_eq!(
        game_asset_studio::source::bytes(model_asset, 1 << 20)?,
        mesh
    );

    let kept = assets
        .iter()
        .find(|asset| asset.name.starts_with("0000000000000030."))
        .expect("Truncated frame preserved");
    assert_eq!(game_asset_studio::source::bytes(kept, 1 << 20)?, truncated);

    let out_dir = temp.path().join("out");
    fs::create_dir_all(&out_dir)?;
    let control = Control::default();
    jobs::execute(
        &db,
        &Job::Export {
            assets: vec![image.clone(), model_asset.clone()],
            target: out_dir.clone(),
            format: Format::Original,
        },
        &control,
        |_| {},
    )?;
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out_dir.join("manifest.json"))?)?;
    let exported = manifest["assets"].as_array().unwrap();
    assert_eq!(exported.len(), 2);
    let exported_png = out_dir.join(exported[0]["path"].as_str().unwrap());
    let exported_mesh = out_dir.join(exported[1]["path"].as_str().unwrap());
    assert_eq!(fs::read(exported_png)?, png);
    assert_eq!(fs::read(exported_mesh)?, mesh);

    // Verify batched hash updates were persisted in SQLite
    let reloaded = catalog::assets(&db)?;
    for id in [&image.id, &model_asset.id] {
        let found = reloaded.iter().find(|a| &a.id == id).unwrap();
        assert!(found.sha256.is_some());
    }
    Ok(())
}
