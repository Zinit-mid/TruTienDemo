use anyhow::{ensure, Context, Result};
use game_asset_studio::{
    catalog::{self, Group, Origin},
    jobs::{self, Control, Job},
    media::audio,
    source,
};
use std::{fs, process::Command};

#[path = "fixture/pck.rs"]
mod pck_fixture;

#[test]
fn reads_real_godot_packed_scene_and_compressed_audio_from_files_and_pck() -> Result<()> {
    let Some(engine) = std::env::var_os("GAME_ASSET_STUDIO_TEST_GODOT") else {
        return Ok(());
    };
    let temp = tempfile::tempdir()?;
    let project = temp.path();
    fs::write(project.join("project.godot"), "config_version=5\n")?;
    fs::write(
        project.join("generate.gd"),
        r#"extends SceneTree

func _initialize():
    var wav = AudioStreamWAV.new()
    wav.format = AudioStreamWAV.FORMAT_16_BITS
    wav.mix_rate = 22050
    var pcm := PackedByteArray()
    pcm.resize(13000)
    for i in range(pcm.size()):
        pcm[i] = i % 251
    wav.data = pcm
    var flag = ResourceSaver.FLAG_COMPRESS
    if ResourceSaver.save(wav, "res://audio.sample", flag) != OK:
        quit(1)
        return
    var scene = Node2D.new()
    scene.name = "TestRoot"
    var sprite = MeshInstance2D.new()
    sprite.mesh = QuadMesh.new()
    scene.add_child(sprite)
    sprite.owner = scene
    var player = AudioStreamPlayer.new()
    player.stream = load("res://audio.sample")
    scene.add_child(player)
    player.owner = scene
    var packed = PackedScene.new()
    var valid = packed.pack(scene) == OK
    valid = valid and ResourceSaver.save(packed, "res://uncompressed.scn") == OK
    valid = valid and ResourceSaver.save(packed, "res://compressed.scn", flag) == OK
    scene.free()
    quit(0 if valid else 1)
"#,
    )?;
    let output = Command::new(engine)
        .current_dir(project)
        .args(["--headless", "--script", "res://generate.gd"])
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let scene = fs::read(project.join("compressed.scn"))?;
    let sample = fs::read(project.join("audio.sample"))?;
    let archive = project.join("resources.pck");
    fs::write(
        &archive,
        pck_fixture::pack(
            4,
            2,
            &[
                ("resources/compressed.scn", &scene, 0),
                ("resources/audio.sample", &sample, 0),
            ],
        ),
    )?;
    let db = catalog::database(&project.join("test.sqlite3"))?;
    let roots = [
        "audio.sample",
        "uncompressed.scn",
        "compressed.scn",
        "resources.pck",
    ]
    .map(|name| project.join(name))
    .to_vec();
    jobs::execute(&db, &Job::Scan { roots }, &Control::default(), |_| {})?;
    let assets = catalog::assets(&db)?;

    let samples: Vec<_> = assets
        .iter()
        .filter(|asset| asset.name.ends_with("audio.sample"))
        .collect();
    assert_eq!(samples.len(), 2);
    assert!(samples
        .iter()
        .any(|asset| matches!(asset.origin, Origin::Pck(_))));
    let expected_pcm = (0..13_000)
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    for asset in samples {
        assert_eq!(
            (asset.group, asset.format.as_str()),
            (Group::Audio, "GODOT WAV")
        );
        let pcm = audio::decode(asset, false, || Ok(()))?;
        assert_eq!((pcm.sample_rate(), pcm.channels()), (22_050, 1));
        let mut wav = Vec::new();
        pcm.write_wav(&mut wav)?;
        assert_eq!(wav[44..], expected_pcm);
    }

    let scenes: Vec<_> = assets
        .iter()
        .filter(|asset| asset.name.ends_with(".scn"))
        .collect();
    assert_eq!(scenes.len(), 3);
    for asset in scenes {
        assert_eq!(
            (asset.group, asset.format.as_str()),
            (Group::Data, "GODOT RESOURCE")
        );
        let view = source::godot_resource::inspect(asset)?;
        assert_eq!(view["lớp_gốc"], "PackedScene");
        assert_eq!(
            view["nén_zstandard"],
            !asset.name.ends_with("uncompressed.scn")
        );
        assert_eq!(view["tài_nguyên_nhúng"][0]["loại"], "QuadMesh");
        assert_eq!(
            view["tài_nguyên_đi_kèm"][0]["đường_dẫn"],
            "res://audio.sample"
        );
    }
    let archived_scene = assets
        .iter()
        .find(|asset| asset.name.ends_with(".scn") && matches!(asset.origin, Origin::Pck(_)))
        .context("Thiếu cảnh trong PCK")?;
    assert_eq!(source::bytes(archived_scene, 1024 * 1024)?, scene);
    Ok(())
}
