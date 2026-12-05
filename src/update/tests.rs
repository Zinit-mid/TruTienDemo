use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;

const FIXTURE: &[u8] = b"portable sample";

fn published() -> Value {
    let name = "Game-Asset-Studio-0.19.10-Windows-x64.zip";
    json!({
        "tag_name": "v0.19.10",
        "draft": false,
        "prerelease": false,
        "body": "Nội dung bản phát hành",
        "assets": [{
            "name": "other.zip",
            "state": "uploaded",
            "size": 7,
            "browser_download_url": "https://example.org/other.zip"
        }, {
            "name": name,
            "state": "uploaded",
            "size": FIXTURE.len(),
            "browser_download_url": format!("{RELEASES_PAGE}/download/v0.19.10/{name}"),
            "digest": format!("sha256:{:x}", Sha256::digest(FIXTURE))
        }]
    })
}

fn check_fixture(release: &Value, current: &str) -> Result<Option<Release>> {
    parse_release(&serde_json::to_vec(release)?, &Version::parse(current)?)
}

#[test]
fn selects_only_a_newer_stable_release_and_its_exact_windows_package() -> Result<()> {
    let mut metadata = published();
    let release = check_fixture(&metadata, "0.19.9")?.unwrap();
    assert_eq!(release.version(), &Version::new(0, 19, 10));
    assert_eq!(release.portable().unwrap().bytes(), FIXTURE.len() as u64);
    assert!(release.installer().is_none());
    assert_eq!(release.notes(), "Nội dung bản phát hành");
    assert_eq!(release.page(), format!("{RELEASES_PAGE}/tag/v0.19.10"));
    for current in ["0.19.10", "0.19.11", "1.0.0"] {
        assert!(check_fixture(&metadata, current)?.is_none());
    }
    metadata["prerelease"] = json!(true);
    assert!(check_fixture(&metadata, "0.19.9")?.is_none());
    metadata["prerelease"] = json!(false);
    metadata["draft"] = json!(true);
    assert!(check_fixture(&metadata, "0.19.9")?.is_none());
    Ok(())
}

#[test]
fn refuses_unverified_assets_and_untrusted_redirects() -> Result<()> {
    for (field, value) in [
        ("digest", json!(null)),
        ("digest", json!("sha256:abcd")),
        ("size", json!(0)),
        ("size", json!(MAX_PACKAGE_BYTES + 1)),
        ("state", json!("new")),
        (
            "browser_download_url",
            json!("https://example.org/update.zip"),
        ),
        ("name", json!("Game-Asset-Studio-0.19.10-Windows-arm64.zip")),
    ] {
        let mut info = published();
        info["assets"][1][field] = value;
        assert!(check_fixture(&info, "0.19.9").is_err(), "{field}");
    }
    let mut info = published();
    info["tag_name"] = json!("v0.19.10+custom");
    assert!(check_fixture(&info, "0.19.9").is_err());
    for url in [
        "http://github.com/file",
        "https://github.com.example.org/file",
        "https://github.com@other.example/file",
        "https://other.example@github.com/file",
        "https://example.org/file",
        "https://github.com:555/file",
        "/relative/path",
    ] {
        assert!(download_redirect(url).is_err(), "{url}");
    }
    assert!(
        download_redirect("https://release-assets.githubusercontent.com/file?sig=fixture").is_ok()
    );
    Ok(())
}

#[test]
fn publishes_only_verified_bytes_and_preserves_existing_downloads() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let release = check_fixture(&published(), "0.19.9")?.unwrap();
    let portable = release.portable().unwrap();
    let mut modified = FIXTURE.to_vec();
    modified[0] = b'!';
    let mut oversized = FIXTURE.to_vec();
    oversized.push(b'!');
    for content in [&FIXTURE[..1], modified.as_slice(), oversized.as_slice()] {
        assert!(save_package(portable, temp.path(), content).is_err());
        assert_eq!(fs::read_dir(temp.path())?.count(), 0);
    }
    let path = save_package(portable, temp.path(), FIXTURE)?;
    assert_eq!(fs::read(&path)?, FIXTURE);
    assert_eq!(save_package(portable, temp.path(), FIXTURE)?, path);
    fs::write(&path, b"already downloaded")?;
    assert!(save_package(portable, temp.path(), FIXTURE).is_err());
    assert_eq!(fs::read(path)?, b"already downloaded");
    assert_eq!(fs::read_dir(temp.path())?.count(), 1);
    Ok(())
}

#[test]
fn installer_is_selected_and_revalidated_before_launch() -> Result<()> {
    let mut metadata = published();
    let msi = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1 fixture";
    let name = "Game-Asset-Studio-0.19.10-Windows-x64.msi";
    metadata["assets"].as_array_mut().unwrap().push(json!({
        "name": name,
        "state": "uploaded",
        "size": msi.len(),
        "browser_download_url": format!("{RELEASES_PAGE}/download/v0.19.10/{name}"),
        "digest": format!("sha256:{:x}", Sha256::digest(msi))
    }));
    let release = check_fixture(&metadata, "0.19.9")?.unwrap();
    let installer = release.installer().unwrap();
    let portable = release.portable().unwrap();
    assert_eq!(installer.kind(), PackageKind::Installer);
    assert_eq!(portable.kind(), PackageKind::Portable);
    let folder = tempfile::tempdir()?;
    let file = save_package(installer, folder.path(), msi.as_slice())?;
    verify_installer(installer, &file)?;
    assert!(verify_installer(portable, &file).is_err());
    let mut changed = msi.to_vec();
    changed[8] = b'!';
    fs::write(&file, changed)?;
    assert!(verify_installer(installer, &file).is_err());
    Ok(())
}

#[test]
fn upgrade_backs_up_live_catalog_only_after_verifying_installer() -> Result<()> {
    let contents = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1 fixture";
    let installer = Package {
        kind: PackageKind::Installer,
        bytes: contents.len() as u64,
        filename: "Game-Asset-Studio-0.19.10-Windows-x64.msi".to_owned(),
        url: String::new(),
        sha256: format!("{:x}", Sha256::digest(contents)),
    };
    let directory = tempfile::tempdir()?;
    let msi = directory.path().join(&installer.filename);
    let library = directory.path().join("thu-vien.sqlite3");
    let backup_directory = directory.path().join("sao-luu-cap-nhat");
    let db = crate::catalog::database(&library)?;
    crate::catalog::set_state(&db, "fixture", &42_u32)?;

    let mut changed = *contents;
    changed[8] = b'!';
    fs::write(&msi, changed)?;
    assert!(backup_before_install(&installer, &msi, &library).is_err());
    assert!(!backup_directory.exists());

    fs::write(&msi, contents)?;
    let missing_library = directory.path().join("missing.sqlite3");
    assert!(backup_before_install(&installer, &msi, &missing_library).is_err());
    assert!(!missing_library.exists());
    fs::write(&backup_directory, b"existing file")?;
    assert!(backup_before_install(&installer, &msi, &library).is_err());
    assert_eq!(fs::read(&backup_directory)?, b"existing file");
    fs::remove_file(&backup_directory)?;

    let backup = backup_before_install(&installer, &msi, &library)?;
    assert_eq!(backup.parent(), Some(backup_directory.as_path()));
    crate::catalog::set_state(&db, "fixture", &99_u32)?;
    let snapshot = rusqlite::Connection::open(backup)?;
    assert_eq!(
        crate::catalog::get_state::<u32>(&snapshot, "fixture")?,
        Some(42)
    );
    assert_eq!(crate::catalog::get_state::<u32>(&db, "fixture")?, Some(99));
    Ok(())
}
