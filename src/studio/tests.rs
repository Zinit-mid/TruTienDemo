use super::*;
use anyhow::{Context, Result};
use serde_json::Value;
use std::path::Path;

#[path = "../../tests/fixture/rig.rs"]
mod rig_fixture;

fn paint_inspector(
    studio: &mut Studio,
    ctx: &egui::Context,
    destination: &Path,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1320.0, 1100.0),
            )),
            events,
            ..Default::default()
        },
        |ctx| studio.inspector(ctx, || Some(destination.to_owned())),
    )
}

fn label_position(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
    match shape {
        egui::Shape::Text(text) if text.galley.text() == label => {
            Some(text.pos + text.galley.rect.center().to_vec2())
        }
        egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| label_position(shape, label)),
        _ => None,
    }
}

fn click_sprite_control(
    studio: &mut Studio,
    ctx: &egui::Context,
    destination: &Path,
    label: &str,
) -> Result<()> {
    let output = paint_inspector(studio, ctx, destination, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| {
            label_position(&shape.shape, label).filter(|pos| shape.clip_rect.contains(*pos))
        })
        .with_context(|| format!("Không tìm thấy nút {label}"))?;
    for pressed in [true, false] {
        paint_inspector(
            studio,
            ctx,
            destination,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    Ok(())
}

fn poll_until(
    studio: &mut Studio,
    ctx: &egui::Context,
    ready: impl Fn(&Studio) -> bool,
) -> Result<()> {
    let started = Instant::now();
    loop {
        studio.poll(ctx);
        if ready(studio) {
            return Ok(());
        }
        anyhow::ensure!(
            started.elapsed() < Duration::from_secs(10),
            "Tác vụ chưa hoàn tất: {}",
            studio.message
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn thumbnails_are_loaded_in_background_and_keep_image_aspect_ratio() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("wide.png");
    image::RgbaImage::from_pixel(180, 90, image::Rgba([40, 160, 230, 160])).save(&path)?;
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, temp.path().join("studio"));
    studio.open_inputs(vec![path], &ctx);
    poll_until(&mut studio, &ctx, |studio| {
        studio.job.is_none() && !studio.assets.is_empty()
    })?;
    let image = &studio.assets[0];
    assert!(studio.thumbnails.get(image).is_none());
    let started = Instant::now();
    loop {
        studio.thumbnails.poll(&ctx);
        if let Some(texture) = studio.thumbnails.get(image) {
            assert_eq!(texture.size(), [72, 36]);
            break;
        }
        anyhow::ensure!(
            started.elapsed() < Duration::from_secs(10),
            "Không nạp được ảnh thu nhỏ"
        );
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

#[test]
fn image_editor_removes_border_color_crops_resizes_and_focuses_the_new_png() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("sprite-background.png");
    let background = image::Rgba([253, 4, 250, 255]);
    let foreground = image::Rgba([9, 20, 147, 181]);
    let mut image = image::RgbaImage::from_pixel(7, 7, background);
    for y in 2..5 {
        for x in 2..5 {
            image.put_pixel(x, y, foreground);
        }
    }
    image.put_pixel(3, 3, background);
    image.save(&path)?;
    let original = fs::read(&path)?;
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, temp.path().join("studio"));
    studio.open_inputs(vec![path.clone()], &ctx);
    poll_until(&mut studio, &ctx, |studio| {
        studio.job.is_none() && !studio.assets.is_empty()
    })?;
    studio.focus(0);
    poll_until(&mut studio, &ctx, |studio| {
        matches!(studio.photo, Preview::Picture(_))
    })?;
    click_sprite_control(&mut studio, &ctx, temp.path(), "Chỉnh ảnh 2D")?;
    studio.image_edit = ImageEdit {
        trim_transparent: true,
        background: Some(ColorKey {
            rgb: [255, 0, 255],
            tolerance: 5,
        }),
        resize: Some([6, 6]),
    };
    for _ in 0..15 {
        paint_inspector(&mut studio, &ctx, temp.path(), Vec::new());
    }
    click_sprite_control(&mut studio, &ctx, temp.path(), "Lưu ảnh đã chỉnh…")?;
    poll_until(&mut studio, &ctx, |studio| {
        studio.job.is_none()
            && studio
                .focused
                .is_some_and(|i| studio.assets[i].name == "Anh-da-chinh.png")
            && matches!(studio.photo, Preview::Picture(_))
    })?;
    let target = studio
        .summary
        .as_ref()
        .and_then(|s| s.output.as_ref())
        .context("Thiếu thư mục ảnh")?;
    let pixels = image::open(target.join("Anh-da-chinh.png"))?.into_rgba8();
    assert_eq!(pixels.dimensions(), (6, 6));
    for (x, y, pixel) in pixels.enumerate_pixels() {
        let expected = if (2..4).contains(&x) && (2..4).contains(&y) {
            background
        } else {
            foreground
        };
        assert_eq!(*pixel, expected);
    }
    let manifest: Value = serde_json::from_slice(&fs::read(target.join("image-edit.json"))?)?;
    assert_eq!(manifest["source_rect"], serde_json::json!([2, 2, 3, 3]));
    assert_eq!(manifest["source_size"], serde_json::json!([7, 7]));
    assert_eq!(manifest["size"], serde_json::json!([6, 6]));
    assert_eq!(fs::read(path)?, original);
    Ok(())
}

#[test]
fn rar_extraction_loads_individual_files_and_opens_image_preview() -> Result<()> {
    use rar_rs::{
        ArchiveVersion, ArchiveWriter, CompressionLevel, EntryWriteOptions, WriterOptions,
    };

    let temp = tempfile::tempdir()?;
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(3, 2, image::Rgba([14, 121, 32, 255]))
        .write_to(&mut png, image::ImageFormat::Png)?;
    let pack_data = b"Du lieu goi thu nghiem".repeat(1024);
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, temp.path().join("studio"));
    for (file, version) in [
        ("pak4.rar", ArchiveVersion::V29),
        ("pak5.rar", ArchiveVersion::V50),
    ] {
        let rar = temp.path().join(file);
        let mut writer =
            ArchiveWriter::create_with(&rar, WriterOptions::default().compression(version))?;
        let compressed = EntryWriteOptions::new().compression_level(CompressionLevel::NORMAL);
        writer.add_bytes("sprites/hero.png", png.get_ref(), compressed)?;
        writer.add_bytes("data/test.pak", &pack_data, compressed)?;
        writer.finish()?;
        let original = fs::read(&rar)?;
        assert!(rar_rs::ArchiveReader::open(&rar)?
            .entries()
            .any(|entry| entry.compressed_size() < entry.size()));

        studio.open_inputs(vec![rar.clone()], &ctx);
        poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
        let asset = studio
            .assets
            .iter()
            .find(|asset| asset.name == file)
            .unwrap()
            .clone();
        let target = jobs::output_dir(temp.path())?;
        studio.filter = "từ khóa cũ".into();
        studio.start(
            Job::ExtractRar {
                asset: Box::new(asset),
                target: target.clone(),
            },
            &ctx,
        );
        poll_until(&mut studio, &ctx, |studio| {
            studio.job.is_none() && matches!(studio.photo, Preview::Picture(_))
        })?;
        let folder = target.canonicalize()?;
        assert_eq!(studio.settings.source_folder.as_ref(), Some(&folder));
        assert!(studio.filter.is_empty());
        assert_eq!(studio.assets[studio.focused.unwrap()].name, "hero.png");
        assert!(studio
            .assets
            .iter()
            .any(|item| item.name == "test.pak" && studio.in_source(item)));
        assert_eq!(fs::read(target.join("sprites/hero.png"))?, *png.get_ref());
        assert_eq!(fs::read(target.join("data/test.pak"))?, pack_data);
        assert_eq!(fs::read(rar)?, original);
    }
    Ok(())
}

#[test]
fn installed_game_scan_uses_the_selected_folder_and_existing_queue() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let game = temp.path().join("Game A");
    fs::create_dir(&game)?;
    image::RgbaImage::new(2, 2).save(game.join("sprite.png"))?;
    image::RgbaImage::new(1, 1).save(temp.path().join("outside.png"))?;
    let game = game.canonicalize()?;
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, temp.path().join("studio"));
    studio.queue_paused = true;
    studio.set_view(View::InstalledGames);
    studio.scan_installed_game(game.clone(), &ctx);
    assert!(matches!(studio.view, View::All));
    assert_eq!(studio.settings.source_folder.as_ref(), Some(&game));
    assert_eq!(studio.waiting_jobs.len(), 1);
    assert!(studio.job.is_none());
    studio.queue_paused = false;
    studio.advance_queue(&ctx);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    assert_eq!(studio.assets.len(), 1);
    assert_eq!(studio.assets[0].name, "sprite.png");
    assert!(studio.waiting_jobs.is_empty());
    Ok(())
}

#[test]
fn restoring_library_reloads_settings_and_queue_and_saves_the_previous_state() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("studio");
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, data.clone());
    let previous = temp.path().join("library-a.png");
    image::RgbaImage::new(2, 2).save(&previous)?;
    studio.open_inputs(vec![previous.clone()], &ctx);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    let mut saved_asset = studio.assets[0].clone();
    saved_asset.favorite = true;
    saved_asset.custom_group = Some(Group::Character);
    let db = studio.db.as_ref().unwrap();
    catalog::preferences(db, &saved_asset)?;
    let mut setup = SpriteSetup::default();
    setup.grid.columns = 2;
    setup.grid.rows = 2;
    setup.grid.fps = 12;
    catalog::save_sprite_setup(db, &saved_asset.id, [2, 2], setup)?;
    studio.settings.dark = false;
    studio.save_settings(&ctx);
    studio.queue_paused = true;
    studio.open_inputs(vec![previous], &ctx);
    let backup = catalog::backup(studio.db.as_ref().unwrap(), temp.path())?;
    let original_backup = fs::read(&backup)?;

    studio.remove_waiting(studio.waiting_jobs[0].id);
    studio.queue_paused = false;
    let newer = temp.path().join("library-b.png");
    image::RgbaImage::new(1, 1).save(&newer)?;
    studio.open_inputs(vec![newer], &ctx);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    assert_eq!(studio.assets.len(), 2);
    studio.settings.dark = true;
    studio.save_settings(&ctx);

    studio.begin_restore(backup.clone(), &ctx);
    assert!(!studio.can_submit());
    poll_until(&mut studio, &ctx, |studio| studio.restore_task.is_none())?;
    assert!(
        studio.message.starts_with("Đã khôi phục thư viện"),
        "{}",
        studio.message
    );
    assert_eq!(studio.assets.len(), 1);
    assert_eq!(studio.assets[0].id, saved_asset.id);
    assert!(studio.assets[0].favorite);
    assert_eq!(studio.assets[0].group(), Group::Character);
    assert!(!studio.settings.dark);
    assert!(studio.queue_paused);
    assert_eq!(studio.waiting_jobs.len(), 1);
    assert!(studio.job.is_none());
    let db = studio.db.as_ref().unwrap();
    assert_eq!(
        catalog::load_sprite_setup(db, &saved_asset.id, [2, 2])?
            .unwrap()
            .grid
            .fps,
        12
    );
    assert_eq!(fs::read(backup)?, original_backup);

    let rollback = fs::read_dir(data.join("sao-luu-truoc-khoi-phuc"))?
        .next()
        .context("Thiếu bản dự phòng")??
        .path();
    let rollback_db = catalog::database(&rollback)?;
    assert_eq!(catalog::assets(&rollback_db)?.len(), 2);
    assert!(
        catalog::get_state::<Settings>(&rollback_db, "settings")?
            .unwrap()
            .dark
    );
    assert!(queue::waiting(&rollback_db)?.is_empty());
    drop(rollback_db);
    studio.begin_restore(rollback, &ctx);
    poll_until(&mut studio, &ctx, |studio| studio.restore_task.is_none())?;
    assert!(
        studio.message.starts_with("Đã khôi phục thư viện"),
        "{}",
        studio.message
    );
    assert_eq!(studio.assets.len(), 2);
    assert!(studio.settings.dark);
    Ok(())
}

#[test]
fn restore_checks_invalid_inputs_and_supports_backups_without_queue_tables() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let live_dir = temp.path().join("live");
    fs::create_dir(&live_dir)?;
    let live = live_dir.join("library.sqlite3");
    let mut db = catalog::database(&live)?;
    catalog::set_state(&db, "fixture", &"hiện tại")?;

    let wrong = temp.path().join("wrong.sqlite3");
    let wrong_db = Connection::open(&wrong)?;
    wrong_db.execute_batch("CREATE TABLE other (id INTEGER); PRAGMA user_version=1;")?;
    drop(wrong_db);
    let truncated = temp.path().join("truncated.sqlite3");
    fs::write(&truncated, b"SQLite format 3\0")?;
    let legacy = temp.path().join("legacy.sqlite3");
    let legacy_db = catalog::database(&legacy)?;
    catalog::set_state(&legacy_db, "fixture", &"bản lưu")?;
    legacy_db.execute_batch("DROP TABLE job_history; DROP TABLE job_queue;")?;
    let schema_with_extra_object = temp.path().join("extra.sqlite3");
    let extra = catalog::database(&schema_with_extra_object)?;
    extra.execute_batch("CREATE VIEW extra_view AS SELECT id FROM asset;")?;
    drop(extra);

    for path in [&live, &wrong, &truncated, &schema_with_extra_object] {
        assert!(
            catalog::restore(&mut db, path, |_| Ok(())).is_err(),
            "{}",
            path.display()
        );
        assert_eq!(
            catalog::get_state::<String>(&db, "fixture")?.unwrap(),
            "hiện tại"
        );
    }
    assert!(catalog::restore::<()>(&mut db, &legacy, |_| anyhow::bail!(
        "fixture rejects content"
    ))
    .is_err());
    assert!(!live_dir.join("sao-luu-truoc-khoi-phuc").exists());
    let (rollback, restored) = catalog::restore(&mut db, &legacy, |checked| {
        assert!(queue::waiting(checked)?.is_empty());
        Ok(catalog::get_state::<String>(checked, "fixture")?.unwrap())
    })?;
    assert_eq!(restored, "bản lưu");
    assert_eq!(
        catalog::get_state::<String>(&db, "fixture")?.unwrap(),
        "bản lưu"
    );
    assert_eq!(
        catalog::get_state::<String>(&legacy_db, "fixture")?.unwrap(),
        "bản lưu"
    );
    assert_eq!(
        catalog::get_state::<String>(&catalog::database(&rollback)?, "fixture")?.unwrap(),
        "hiện tại"
    );
    Ok(())
}

#[test]
fn queued_exports_resume_in_order_after_reopening_and_removing_one() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("data");
    let source = temp.path().join("frame.png");
    image::RgbaImage::from_pixel(2, 1, image::Rgba([40, 50, 60, 128])).save(&source)?;
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, data.clone());
    studio.open_inputs(vec![source], &ctx);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    let asset = studio.assets[0].clone();
    let targets = (0..4)
        .map(|_| jobs::output_dir(temp.path()))
        .collect::<Result<Vec<_>>>()?;
    for (target, format) in
        targets
            .iter()
            .zip([Format::Png, Format::Webp, Format::Jpeg, Format::Tga])
    {
        studio.start(
            Job::Export {
                target: target.clone(),
                assets: vec![asset.clone()],
                format,
            },
            &ctx,
        );
    }
    assert!(studio.job.is_some());
    assert_eq!(studio.waiting_jobs.len(), 3);
    assert_eq!(queue::waiting(studio.db.as_ref().unwrap())?.len(), 3);
    studio.queue_paused = true;
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    assert!(
        targets[0].join("manifest.json").is_file(),
        "{}",
        studio.message
    );
    assert!(targets[1..]
        .iter()
        .all(|target| !target.join("manifest.json").exists()));
    drop(studio);

    let mut studio = Studio::new(&ctx, None, data);
    assert!(studio.queue_paused);
    assert_eq!(studio.waiting_jobs.len(), 3);
    assert!(studio.suspended.is_none());
    studio.remove_waiting(studio.waiting_jobs[1].id);
    studio.queue_paused = false;
    studio.advance_queue(&ctx);
    poll_until(&mut studio, &ctx, |studio| {
        studio.job.is_none() && studio.waiting_jobs.is_empty()
    })?;
    assert!(
        targets[1].join("manifest.json").is_file(),
        "{}",
        studio.message
    );
    assert!(!targets[2].join("manifest.json").exists());
    assert!(targets[3].join("manifest.json").is_file());
    let db = studio.db.as_ref().unwrap();
    assert!(queue::waiting(db)?.is_empty());
    assert!(catalog::get_state::<Job>(db, jobs::PENDING)?.is_none());
    let history = queue::completed(db)?
        .into_iter()
        .filter_map(|entry| entry.output)
        .collect::<Vec<_>>();
    assert_eq!(
        history,
        [targets[3].clone(), targets[1].clone(), targets[0].clone()]
    );
    Ok(())
}

#[test]
fn failed_pending_job_can_be_discarded_without_losing_the_queue() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("data");
    fs::create_dir(&data)?;
    let db = catalog::database(&data.join("thu-vien.sqlite3"))?;
    let source = temp.path().join("frame.png");
    image::RgbaImage::new(1, 1).save(&source)?;
    catalog::set_state(
        &db,
        jobs::PENDING,
        &Job::ImportAtlas {
            metadata: temp.path().join("missing.json"),
            target: jobs::output_dir(temp.path())?,
        },
    )?;
    queue::enqueue(
        &db,
        &Job::Scan {
            roots: vec![source],
        },
    )?;
    assert!(queue::promote(&db).is_err());
    assert_eq!(queue::waiting(&db)?.len(), 1);
    drop(db);

    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, data);
    assert!(studio.suspended.is_some());
    studio.resume_pending(&ctx);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    assert!(studio.suspended.is_some());
    assert!(studio.assets.is_empty());
    assert_eq!(studio.waiting_jobs.len(), 1);
    studio.discard_pending(&ctx);
    poll_until(&mut studio, &ctx, |studio| {
        studio.job.is_none() && studio.waiting_jobs.is_empty()
    })?;
    assert!(studio.suspended.is_none());
    assert_eq!(studio.assets[0].name, "frame.png");
    Ok(())
}

#[test]
fn opening_worker_database_waits_for_a_concurrent_queue_write() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("studio.sqlite3");
    let db = catalog::database(&path)?;
    let writer =
        rusqlite::Transaction::new_unchecked(&db, rusqlite::TransactionBehavior::Immediate)?;
    queue::enqueue(&writer, &Job::Scan { roots: vec![] })?;
    let (started_tx, started_rx) = mpsc::channel();
    let (result_tx, result_rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        let _ = started_tx.send(());
        let result = catalog::database(&path).and_then(|db| queue::waiting(&db));
        let _ = result_tx.send(result);
    });
    started_rx.recv_timeout(Duration::from_secs(2))?;
    let before_commit = result_rx.recv_timeout(Duration::from_millis(125));
    writer.commit()?;
    let result = match before_commit {
        Ok(result) => result?,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            result_rx.recv_timeout(Duration::from_secs(4))??
        }
        Err(error) => return Err(error.into()),
    };
    worker.join().expect("Luồng kiểm thử SQLite đã dừng");
    assert_eq!(result.len(), 1);
    Ok(())
}

#[test]
fn atlas_import_opens_the_restored_sheet_ready_for_sprite_export() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let metadata = temp.path().join("atlas.json");
    image::RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8, y as u8, 90, 127]))
        .save(temp.path().join("atlas.png"))?;
    fs::write(&metadata, br#"{"frames":{"test":{"frame":{"x":0,"y":0,"w":3,"h":2},"rotated":true,"trimmed":true,"spriteSourceSize":{"x":1,"y":1,"w":2,"h":3},"sourceSize":{"w":4,"h":5}}},"meta":{"image":"atlas.png"}}"#)?;
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, temp.path().join("data"));
    studio.import_atlas(&ctx, metadata, temp.path().to_owned());
    poll_until(&mut studio, &ctx, |studio| {
        studio.job.is_none() && matches!(studio.photo, Preview::Picture(_))
    })?;
    assert_eq!(
        studio.assets[studio.focused.unwrap()].name,
        "Sprite-Atlas.png"
    );
    assert!(studio.sprite_mode);
    assert_eq!(studio.sprite.clip.frames, Some([1, 1]));
    studio.sprite.clip.godot = true;
    click_sprite_control(&mut studio, &ctx, temp.path(), "Tách khung PNG + JSON")?;
    assert!(studio.job.is_some());
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    let summary = studio.summary.as_ref().context("Chưa xuất sprite")?;
    let target = summary.output.as_ref().context("Thiếu thư mục xuất")?;
    assert!(target.join("AnimatedSprite2D.tscn").is_file());
    let png = image::open(target.join("Animations/frame-00000.png"))?.into_rgba8();
    assert_eq!(png.dimensions(), (4, 5));
    assert_eq!(png.get_pixel(1, 1).0, [2, 0, 90, 127]);
    assert_eq!(png.get_pixel(2, 3).0, [0, 1, 90, 127]);
    validate_in_godot(
        temp.path(),
        target,
        "default",
        r#"
        frames.get_frame_count("default") == 1
        and frames.get_frame_texture("default", 0).get_image().get_pixel(1, 1).r8 == 2
        and frames.get_frame_texture("default", 0).get_image().get_pixel(1, 1).a8 == 127
        and sprite.offset == Vector2(0, -2.5)
    "#,
    )?;
    Ok(())
}

#[test]
fn model_sprite_button_opens_the_sheet_and_exports_godot_directions() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("model.glb");
    fs::write(&source, rig_fixture::glb(true))?;
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, temp.path().join("data"));
    studio.open_inputs(vec![source], &ctx);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    studio.focus(0);
    poll_until(&mut studio, &ctx, |studio| {
        matches!(studio.photo, Preview::Model(_))
    })?;
    studio.model_sprite.size = 128;
    studio.model_sprite.fps = 2;
    click_sprite_control(&mut studio, &ctx, temp.path(), "Chọn nhiều clip")?;
    click_sprite_control(&mut studio, &ctx, temp.path(), "Turn")?;
    click_sprite_control(&mut studio, &ctx, temp.path(), "Lặp clip")?;
    click_sprite_control(&mut studio, &ctx, temp.path(), "Lift")?;
    assert_eq!(studio.model_sprite_clips.len(), 2);
    assert_eq!(studio.model_sprite_clips.get(&1), Some(&false));
    click_sprite_control(&mut studio, &ctx, temp.path(), "Dựng sprite từ mô hình")?;
    assert!(studio.job.is_some());
    poll_until(&mut studio, &ctx, |studio| {
        studio.job.is_none() && matches!(studio.photo, Preview::Picture(_))
    })?;
    assert_eq!(studio.assets[studio.focused.unwrap()].name, "Sprite-3D.png");
    assert!(studio.sprite_mode);
    assert_eq!(studio.sprite.animations.len(), 8);
    assert_eq!(studio.sprite.clip.frames, Some([1, 4]));
    click_sprite_control(&mut studio, &ctx, temp.path(), "Xuất Godot dạng atlas")?;
    assert!(studio.settings.godot_atlas);
    click_sprite_control(&mut studio, &ctx, temp.path(), "Tự động")?;
    click_sprite_control(&mut studio, &ctx, temp.path(), "512 px")?;
    assert_eq!(studio.settings.godot_atlas_page_size, Some(512));
    click_sprite_control(&mut studio, &ctx, temp.path(), "Xuất bộ chuyển động Godot")?;
    assert!(studio.job.is_some());
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    let target = studio
        .summary
        .as_ref()
        .and_then(|summary| summary.output.as_ref())
        .context("Chưa xuất sprite")?;
    assert!(target.join("SpriteAtlas-001.png").is_file());
    assert!(target.join("SpriteAtlas-002.png").is_file());
    assert!(target.join("SpriteAtlas-003.png").is_file());
    assert!(!target.join("Animations").exists());
    studio.import_atlas(&ctx, target.join("manifest.json"), temp.path().to_owned());
    poll_until(&mut studio, &ctx, |studio| {
        studio.job.is_none()
            && studio
                .focused
                .is_some_and(|index| studio.assets[index].name == "Sprite-Atlas.png")
            && matches!(studio.photo, Preview::Picture(_))
    })?;
    assert_eq!(studio.sprite.animations.len(), 8);
    click_sprite_control(&mut studio, &ctx, temp.path(), "Xuất bộ chuyển động Godot")?;
    assert!(studio.job.is_some());
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    let target = studio
        .summary
        .as_ref()
        .and_then(|summary| summary.output.as_ref())
        .context("Chưa xuất lại sprite đã nhập")?;
    validate_in_godot(
        temp.path(),
        target,
        "Turn_huong_270",
        r#"
        frames.get_frame_count("Lift_huong_000") == 4
        and frames.get_frame_count("Turn_huong_270") == 5
        and frames.get_animation_speed("Turn_huong_180") == 2
        and frames.get_animation_loop("Lift_huong_090")
        and not frames.get_animation_loop("Turn_huong_270")
        and frames.get_frame_texture("Turn_huong_000", 0).get_image().get_size() == Vector2i(128, 128)
        and frames.get_frame_texture("Turn_huong_000", 0) is AtlasTexture
        and frames.get_frame_texture("Turn_huong_000", 0).filter_clip
        and frames.get_frame_texture("Lift_huong_000", 0).atlas == frames.get_frame_texture("Lift_huong_090", 1).atlas
        and frames.get_frame_texture("Turn_huong_270", 0).atlas != frames.get_frame_texture("Turn_huong_270", 4).atlas
        and frames.get_frame_texture("Turn_huong_270", 4).atlas.get_width() <= 512
        and sprite.offset == Vector2(0, -64)
    "#,
    )?;
    Ok(())
}

#[test]
fn sprite_inspector_exports_godot_and_bevy_animations_and_restores_saved_setup() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let sheet = temp.path().join("sprite.png");
    image::RgbaImage::from_fn(64, 16, |x, _| image::Rgba([x as u8, 100, 200, 127])).save(&sheet)?;
    let ctx = egui::Context::default();
    let data = temp.path().join("studio");
    let mut studio = Studio::new(&ctx, None, data.clone());
    studio.open_inputs(vec![sheet], &ctx);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    assert_eq!(studio.assets.len(), 1, "{}", studio.message);
    studio.focus(0);
    poll_until(&mut studio, &ctx, |studio| {
        matches!(studio.photo, Preview::Picture(_))
    })?;

    let destination = temp.path();
    click_sprite_control(
        &mut studio,
        &ctx,
        destination,
        "Xem chuyển động theo lưới sprite",
    )?;
    assert!(studio.sprite_mode);
    studio.sprite.grid.columns = 4;
    studio.sprite.grid.rows = 1;
    for (name, frames, fps, once) in [("idle", [1, 2], 6, false), ("đánh", [2, 4], 12, true)] {
        studio.sprite.clip.name = name.into();
        studio.sprite.clip.frames = Some(frames);
        studio.sprite.clip.play_once = once;
        studio.sprite.grid.fps = fps;
        if once {
            click_sprite_control(&mut studio, &ctx, destination, "Phát xuôi")?;
            click_sprite_control(&mut studio, &ctx, destination, "Phát qua lại")?;
            assert_eq!(studio.sprite.clip.order, SpriteOrder::PingPong);
        }
        click_sprite_control(&mut studio, &ctx, destination, "Thêm vào bộ chuyển động")?;
    }
    assert_eq!(studio.sprite.animations.len(), 2);
    click_sprite_control(&mut studio, &ctx, destination, "Xem / Sửa")?;
    assert_eq!(studio.sprite.clip.name, "idle");
    studio.sprite.grid.fps = 8;
    click_sprite_control(&mut studio, &ctx, destination, "Phát xuôi")?;
    click_sprite_control(&mut studio, &ctx, destination, "Phát ngược")?;
    assert_eq!(studio.sprite.clip.order, SpriteOrder::Reverse);
    click_sprite_control(&mut studio, &ctx, destination, "Cập nhật động tác")?;
    click_sprite_control(&mut studio, &ctx, destination, "Lưu cấu hình sprite")?;
    click_sprite_control(&mut studio, &ctx, destination, "Xuất bộ chuyển động Godot")?;
    assert!(studio.job.is_some(), "{}", studio.message);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    let target = studio
        .summary
        .as_ref()
        .and_then(|summary| summary.output.as_ref())
        .context(studio.message.clone())?
        .clone();
    let manifest: Value = serde_json::from_slice(&fs::read(target.join("manifest.json"))?)?;
    assert_eq!(
        manifest["clips"],
        serde_json::json!([
            {"name": "idle", "fps": 8, "loop": true, "source_indices": [1, 0]},
            {"name": "đánh", "fps": 12, "loop": false, "source_indices": [1, 2, 3, 2, 1]}
        ])
    );
    assert_eq!(manifest["frames"].as_array().unwrap().len(), 4);
    assert!(target.join("AnimatedSprite2D.tscn").is_file());
    assert!(target.join("SpriteFrames.tres").is_file());
    assert_eq!(
        image::open(target.join("Animations/frame-00001.png"))?
            .to_rgba8()
            .get_pixel(0, 0)
            .0,
        [16, 100, 200, 127]
    );
    validate_in_godot(
        destination,
        &target,
        "đánh",
        r#"
        frames.get_frame_count("idle") == 2
        and frames.get_frame_count("đánh") == 5
        and frames.get_animation_speed("idle") == 8
        and frames.get_animation_speed("đánh") == 12
        and frames.get_animation_loop("idle")
        and not frames.get_animation_loop("đánh")
        and frames.get_frame_texture("idle", 0) == frames.get_frame_texture("đánh", 0)
        and frames.get_frame_texture("idle", 1).get_image().get_pixel(0, 0).r8 == 0
        and frames.get_frame_texture("đánh", 2).get_image().get_pixel(0, 0).r8 == 48
        and frames.get_frame_texture("đánh", 3) == frames.get_frame_texture("đánh", 1)
        and frames.get_frame_texture("đánh", 4) == frames.get_frame_texture("đánh", 0)
        and sprite.offset == Vector2(0, -8)
    "#,
    )?;

    poll_until(&mut studio, &ctx, |studio| {
        matches!(studio.photo, Preview::Picture(_))
    })?;
    click_sprite_control(&mut studio, &ctx, destination, "Xuất bộ chuyển động Bevy")?;
    assert!(studio.job.is_some(), "{}", studio.message);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    let bevy_target = studio
        .summary
        .as_ref()
        .filter(|summary| summary.title == "Xuất các chuyển động Bevy")
        .and_then(|summary| summary.output.as_ref())
        .context(studio.message.clone())?;
    let bevy: Value = serde_json::from_slice(&fs::read(bevy_target.join("bevy-sprites.json"))?)?;
    assert_eq!(bevy["clips"], manifest["clips"]);
    assert_eq!(bevy["pivot"], "bottom_center");
    assert_eq!(
        bevy["rectangles_xyxy"],
        serde_json::json!([
            [0, 0, 16, 16],
            [16, 0, 32, 16],
            [32, 0, 48, 16],
            [48, 0, 64, 16]
        ])
    );
    assert_eq!(
        image::open(bevy_target.join("sheet.png"))?.to_rgba8(),
        image::open(destination.join("sprite.png"))?.to_rgba8()
    );
    let player = fs::read_to_string(bevy_target.join("sprite_pack.rs"))?;
    assert!(player.contains("name: \"đánh\", fps: 12, looped: false, frames: &[1, 2, 3, 2, 1]"));
    assert!(bevy_target.join("README.md").is_file());

    drop(studio);
    let mut studio = Studio::new(&ctx, None, data);
    studio.focus(0);
    poll_until(&mut studio, &ctx, |studio| {
        matches!(studio.photo, Preview::Picture(_))
    })?;
    assert!(studio.sprite_mode);
    assert_eq!(studio.sprite.animations[0].fps, 8);
    assert_eq!(studio.sprite.animations[0].clip.order, SpriteOrder::Reverse);
    assert_eq!(studio.sprite.animations[1].clip.name, "đánh");
    assert_eq!(
        studio.sprite.animations[1].clip.order,
        SpriteOrder::PingPong
    );
    Ok(())
}

#[test]
fn model_sprite_controls_render_16_and_32_exact_headings() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("multi-angle.glb");
    fs::write(&source, rig_fixture::glb(true))?;
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, temp.path().join("studio"));
    studio.open_inputs(vec![source], &ctx);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;

    for (count, step, expected) in [(16, 22.5, "huong_022_5"), (32, 11.25, "huong_011_25")] {
        let index = studio
            .assets
            .iter()
            .position(|asset| asset.name == "multi-angle.glb")
            .unwrap();
        studio.focus(index);
        poll_until(&mut studio, &ctx, |studio| {
            matches!(studio.photo, Preview::Model(_))
        })?;
        studio.motion.clip = Some(0);
        studio.motion.repeat = false;
        studio.model_sprite.fps = 1;
        studio.model_sprite.size = 64;
        click_sprite_control(&mut studio, &ctx, temp.path(), &format!("{count} hướng"))?;
        click_sprite_control(&mut studio, &ctx, temp.path(), "Dựng sprite từ mô hình")?;
        poll_until(&mut studio, &ctx, |studio| {
            studio.job.is_none() && matches!(studio.photo, Preview::Picture(_))
        })?;
        let output = studio
            .summary
            .as_ref()
            .and_then(|r| r.output.as_ref())
            .context("Thiếu thư mục sprite")?;
        let manifest: Value = serde_json::from_slice(&fs::read(output.join("sprite-3d.json"))?)?;
        let headings = manifest["directions"]
            .as_array()
            .context("Thiếu danh sách hướng")?;
        assert_eq!(headings.len(), count);
        assert_eq!(headings[1]["name"], expected);
        assert_eq!(
            manifest["sample_seconds"],
            serde_json::json!([0.0, 1.0, 2.0])
        );
        for (index, direction) in headings.iter().enumerate() {
            assert_eq!(direction["yaw_degrees"].as_f64(), Some(index as f64 * step));
            assert_eq!(direction["first_frame"], index * 3 + 1);
            assert_eq!(direction["last_frame"], index * 3 + 3);
        }
        assert_eq!(studio.sprite.animations.len(), count);
        assert!(studio
            .sprite
            .animations
            .iter()
            .all(|animation| animation.clip.play_once));
    }
    Ok(())
}

#[test]
fn model_sprite_anchor_control_exports_selected_root_motion() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("root.glb");
    fs::write(&source, rig_fixture::root_motion_glb())?;
    let ctx = egui::Context::default();
    let mut studio = Studio::new(&ctx, None, temp.path().join("data"));
    studio.open_inputs(vec![source], &ctx);
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    studio.focus(0);
    poll_until(&mut studio, &ctx, |studio| {
        matches!(studio.photo, Preview::Model(_))
    })?;
    studio.motion.clip = Some(0);
    studio.motion.repeat = false;
    studio.model_sprite.size = 64;
    studio.model_sprite.fps = 2;
    click_sprite_control(&mut studio, &ctx, temp.path(), "Tắt")?;
    click_sprite_control(&mut studio, &ctx, temp.path(), "RigRoot (#1)")?;
    assert_eq!(studio.model_sprite.anchor_node, Some(1));
    click_sprite_control(&mut studio, &ctx, temp.path(), "Dựng sprite từ mô hình")?;
    assert!(studio.job.is_some());
    poll_until(&mut studio, &ctx, |studio| {
        studio.job.is_none() && matches!(studio.photo, Preview::Picture(_))
    })?;
    let target = studio
        .summary
        .as_ref()
        .and_then(|summary| summary.output.as_ref())
        .context("Chưa xuất sprite")?;
    let manifest: Value = serde_json::from_slice(&fs::read(target.join("sprite-3d.json"))?)?;
    assert_eq!(manifest["anchor_node"]["index"], 1);
    assert_eq!(manifest["root_motion_xz"][4], serde_json::json!([4.0, 3.0]));
    click_sprite_control(&mut studio, &ctx, temp.path(), "Xuất bộ chuyển động Godot")?;
    assert!(studio.job.is_some());
    poll_until(&mut studio, &ctx, |studio| studio.job.is_none())?;
    let target = studio
        .summary
        .as_ref()
        .and_then(|summary| summary.output.as_ref())
        .context("Chưa xuất bộ Godot")?;
    validate_in_godot(
        temp.path(),
        target,
        "huong_000",
        r#"
        frames.get_frame_count("huong_000") == 5
        and not frames.get_animation_loop("huong_000")
        and absi(frames.get_frame_texture("huong_000", 0).get_image().get_used_rect().position.x -
            frames.get_frame_texture("huong_000", 4).get_image().get_used_rect().position.x) <= 1
    "#,
    )?;
    Ok(())
}

fn validate_in_godot(project: &Path, target: &Path, clip: &str, predicates: &str) -> Result<()> {
    let Some(godot) = std::env::var_os("GAME_ASSET_STUDIO_TEST_GODOT") else {
        return Ok(());
    };
    let folder = target
        .file_name()
        .context("Thiếu thư mục cảnh")?
        .to_string_lossy();
    let clip = serde_json::to_string(clip)?;
    fs::write(project.join("project.godot"), "config_version=5\n")?;
    fs::write(
        project.join("verify.gd"),
        format!(
            r#"extends SceneTree

func _initialize():
    var packed = load("res://{folder}/AnimatedSprite2D.tscn")
    if not packed:
        quit(1)
        return
    var sprite = packed.instantiate()
    root.add_child(sprite)
    var frames = sprite.sprite_frames
    sprite.play({clip})
    var valid = sprite.is_playing() and sprite.animation == &{clip} and ({predicates})
    quit(0 if valid else 1)
"#
        ),
    )?;
    for args in [
        ["--headless", "--editor", "--import"],
        ["--headless", "--script", "res://verify.gd"],
    ] {
        let output = std::process::Command::new(&godot)
            .current_dir(project)
            .args(args)
            .output()?;
        anyhow::ensure!(
            output.status.success(),
            "Godot {:?}: {}\n{}",
            args,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}
