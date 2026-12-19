use super::Run;
use crate::catalog;
use anyhow::{anyhow, ensure, Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
use walkdir::WalkDir;

pub const XCE_RIG_TIERS: [u32; 7] = [20, 56, 64, 96, 128, 192, 256];
const MAX_OUTPUT_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum XceProfile {
    RealFemale,
    RealMale,
    Male,
    Creature,
}

pub const XCE_PROFILES: [XceProfile; 4] = [
    XceProfile::RealFemale,
    XceProfile::RealMale,
    XceProfile::Male,
    XceProfile::Creature,
];

impl XceProfile {
    pub fn cli_name(self) -> &'static str {
        match self {
            Self::RealFemale => "real-female",
            Self::RealMale => "real-male",
            Self::Male => "male",
            Self::Creature => "creature",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::RealFemale => "Nữ tả thực (real-female)",
            Self::RealMale => "Nam tả thực (real-male)",
            Self::Male => "Nam mẫu (male)",
            Self::Creature => "Sinh vật (creature)",
        }
    }

    pub fn supports_rig_bones(self) -> bool {
        !matches!(self, Self::Creature)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct XceRequest {
    pub executable: PathBuf,
    pub profile: XceProfile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rig_bones: Option<u32>,
    #[serde(default = "default_count")]
    pub count: u32,
    #[serde(default = "default_size")]
    pub size: u32,
}

fn default_count() -> u32 {
    4
}

fn default_size() -> u32 {
    256
}

pub(super) fn build_args(request: &XceRequest, target: &Path) -> Result<Vec<String>> {
    ensure!(
        !request.executable.as_os_str().is_empty(),
        "Chưa cấu hình đường dẫn XCE CLI trong Cài đặt"
    );
    ensure!(
        (1..=16).contains(&request.count),
        "Số clip XCE phải nằm trong khoảng 1–16"
    );
    ensure!(
        (64..=4096).contains(&request.size),
        "Kích thước XCE phải nằm trong khoảng 64–4096"
    );
    let target_str = target
        .to_str()
        .ok_or_else(|| anyhow!("Đường dẫn thư mục đầu ra không phải UTF-8 hợp lệ"))?;
    let mut args = vec![
        "produce".to_owned(),
        request.profile.cli_name().to_owned(),
        target_str.to_owned(),
        "--delivery".to_owned(),
        "3d".to_owned(),
        "--count".to_owned(),
        request.count.to_string(),
        "--size".to_owned(),
        request.size.to_string(),
    ];
    if request.profile.supports_rig_bones() {
        if let Some(bones) = request.rig_bones {
            ensure!(
                XCE_RIG_TIERS.contains(&bones),
                "Bậc xương XCE không hợp lệ: {bones}"
            );
            args.push("--rig-bones".to_owned());
            args.push(bones.to_string());
        }
    }
    Ok(args)
}

pub(super) fn produce(
    db: &Connection,
    request: &XceRequest,
    target: &Path,
    run: &mut Run<'_, impl FnMut(super::Progress)>,
) -> Result<(PathBuf, Option<String>)> {
    let args = build_args(request, target)?;
    if request.executable.components().count() > 1 {
        ensure!(
            request.executable.is_file(),
            "Không tìm thấy tệp thực thi XCE tại {}",
            request.executable.display()
        );
    }
    fs::create_dir_all(target)?;
    run.progress.total = Some(2);
    run.progress.done = 0;
    run.record(format!(
        "Gọi XCE CLI: {} {}",
        request.executable.display(),
        args.join(" ")
    ));
    run.change(format!(
        "Đang dựng mẫu {} bằng XCE…",
        request.profile.cli_name()
    ));

    let mut command = Command::new(&request.executable);
    command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().with_context(|| {
        format!(
            "Không khởi chạy được XCE CLI ({}). Kiểm tra đường dẫn trong Cài đặt.",
            request.executable.display()
        )
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_task = thread::spawn(move || read_bounded(stdout_pipe));
    let stderr_task = thread::spawn(move || read_bounded(stderr_pipe));

    let status = loop {
        if let Err(err) = run.control.check() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err);
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(50));
    };

    let stdout = stdout_task.join().unwrap_or_default();
    let stderr = stderr_task.join().unwrap_or_default();
    if !stderr.trim().is_empty() {
        for line in stderr.lines().take(8) {
            run.record(format!("XCE stderr: {line}"));
        }
    }
    if !status.success() {
        let detail = stderr
            .lines()
            .rev()
            .chain(stdout.lines().rev())
            .find(|line| !line.trim().is_empty())
            .unwrap_or("không có thông báo chi tiết");
        return Err(anyhow!(
            "XCE CLI kết thúc với mã lỗi {:?}: {detail}",
            status.code()
        ));
    }

    let glb_path = find_generated_glb(target, &stdout)?;
    run.progress.done = 1;
    run.record(format!("Đã tạo GLB: {}", glb_path.display()));
    run.change(format!("Đang nạp {} vào thư viện…", glb_path.display()));

    super::scan(db, std::slice::from_ref(&glb_path), false, run)?;
    let imported = catalog::assets(db)?
        .into_iter()
        .find(|asset| {
            matches!(
                &asset.origin,
                catalog::Origin::File(path)
                    if path == &glb_path || same_file::is_same_file(path, &glb_path).unwrap_or(false)
            )
        })
        .map(|asset| asset.id);
    run.progress.done = 2;
    run.change(glb_path.display().to_string());
    Ok((target.to_path_buf(), imported))
}

fn read_bounded(pipe: Option<impl Read>) -> String {
    let Some(pipe) = pipe else {
        return String::new();
    };
    let mut bytes = Vec::new();
    let _ = pipe.take(MAX_OUTPUT_BYTES).read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

pub(super) fn find_generated_glb(target: &Path, stdout: &str) -> Result<PathBuf> {
    if let Ok(canon_target) = target.canonicalize() {
        if let Some(from_json) = glb_from_stdout_json(&canon_target, stdout) {
            return Ok(from_json);
        }
    }
    for candidate in [
        target.join("master").join("master.glb"),
        target.join("master.glb"),
    ] {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    for entry in WalkDir::new(target)
        .max_depth(4)
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.file_type().is_file()
            && entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"))
        {
            return Ok(entry.into_path());
        }
    }
    Err(anyhow!(
        "XCE CLI chạy xong nhưng không tìm thấy tệp GLB trong {}",
        target.display()
    ))
}

fn glb_from_stdout_json(canon_target: &Path, stdout: &str) -> Option<PathBuf> {
    let parsed: Value = serde_json::from_str(stdout.trim()).ok().or_else(|| {
        stdout
            .lines()
            .rev()
            .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
    })?;
    let candidates = [
        parsed.get("glb").and_then(Value::as_str).map(PathBuf::from),
        parsed
            .get("master")
            .and_then(Value::as_str)
            .map(|dir| PathBuf::from(dir).join("master.glb")),
    ];
    for path in candidates.into_iter().flatten() {
        let resolved = if path.is_absolute() {
            path
        } else {
            canon_target.join(path)
        };
        if let Ok(canon) = resolved.canonicalize() {
            if canon.starts_with(canon_target) && canon.is_file() {
                return Some(canon);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_xce_cli_args_and_omits_rig_bones_for_creature() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let human = XceRequest {
            executable: PathBuf::from("xce"),
            profile: XceProfile::RealFemale,
            rig_bones: Some(56),
            count: 4,
            size: 256,
        };
        let args = build_args(&human, temp.path())?;
        assert_eq!(args[0], "produce");
        assert_eq!(args[1], "real-female");
        assert!(args.windows(2).any(|pair| pair == ["--rig-bones", "56"]));

        let creature = XceRequest {
            executable: PathBuf::from("xce"),
            profile: XceProfile::Creature,
            rig_bones: Some(56),
            count: 4,
            size: 256,
        };
        let creature_args = build_args(&creature, temp.path())?;
        assert_eq!(creature_args[1], "creature");
        assert!(!creature_args.iter().any(|arg| arg == "--rig-bones"));

        let bad_tier = XceRequest {
            rig_bones: Some(99),
            ..human
        };
        assert!(build_args(&bad_tier, temp.path()).is_err());
        Ok(())
    }

    #[test]
    fn finds_glb_from_stdout_json_within_target_only() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let master = temp.path().join("custom_master");
        fs::create_dir_all(&master)?;
        let glb = master.join("master.glb");
        fs::write(&glb, b"glTF")?;
        let stdout = serde_json::json!({ "master": master.to_string_lossy() }).to_string();
        let found = find_generated_glb(temp.path(), &stdout)?;
        assert_eq!(found.canonicalize()?, glb.canonicalize()?);
        Ok(())
    }

    #[test]
    fn produce_xce_runs_cli_imports_glb_and_reports_errors() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let db = catalog::database(&temp.path().join("xce.sqlite3"))?;
        let sample_glb = temp.path().join("fixture.glb");
        // Minimal valid GLB header + JSON chunk for detection and catalog import.
        let json = br#"{"asset":{"version":"2.0"}} "#;
        let mut glb = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2_u32.to_le_bytes());
        glb.extend_from_slice(&((12 + 8 + json.len()) as u32).to_le_bytes());
        glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F_534A_u32.to_le_bytes());
        glb.extend_from_slice(json);
        fs::write(&sample_glb, &glb)?;

        #[cfg(unix)]
        let (ok_cli, fail_cli) = {
            use std::os::unix::fs::PermissionsExt as _;
            let ok = temp.path().join("xce_ok.sh");
            fs::write(
                &ok,
                format!(
                    "#!/bin/sh\nmkdir -p \"$3/master\"\ncp \"{}\" \"$3/master/master.glb\"\necho '{{\"master\":\"'\"$3/master\"'\"}}'\n",
                    sample_glb.display()
                ),
            )?;
            fs::set_permissions(&ok, fs::Permissions::from_mode(0o755))?;

            let fail = temp.path().join("xce_fail.sh");
            fs::write(
                &fail,
                "#!/bin/sh\necho 'missing factory deps' >&2\nexit 2\n",
            )?;
            fs::set_permissions(&fail, fs::Permissions::from_mode(0o755))?;
            (ok, fail)
        };

        #[cfg(windows)]
        let (ok_cli, fail_cli) = {
            let ok = temp.path().join("xce_ok.cmd");
            fs::write(
                &ok,
                format!(
                    "@echo off\r\nmkdir \"%~3\\master\" >nul 2>&1\r\ncopy /Y \"{}\" \"%~3\\master\\master.glb\" >nul\r\n",
                    sample_glb.display()
                ),
            )?;
            let fail = temp.path().join("xce_fail.cmd");
            fs::write(
                &fail,
                "@echo off\r\necho missing factory deps 1>&2\r\nexit /b 2\r\n",
            )?;
            (ok, fail)
        };

        let out_ok = temp.path().join("out_ok");
        let job = super::super::Job::ProduceXce {
            target: out_ok.clone(),
            request: XceRequest {
                executable: ok_cli,
                profile: XceProfile::RealFemale,
                rig_bones: Some(56),
                count: 4,
                size: 256,
            },
        };
        let summary = super::super::execute(&db, &job, &super::super::Control::default(), |_| {})?;
        let imported_id = summary.imported_asset.expect("imported GLB asset id");
        let assets = catalog::assets(&db)?;
        let imported = assets
            .iter()
            .find(|asset| asset.id == imported_id)
            .expect("asset in catalog");
        assert_eq!(imported.format, "GLB");

        let out_fail = temp.path().join("out_fail");
        let failing = super::super::Job::ProduceXce {
            target: out_fail,
            request: XceRequest {
                executable: fail_cli,
                profile: XceProfile::Creature,
                rig_bones: None,
                count: 4,
                size: 256,
            },
        };
        let err = super::super::execute(&db, &failing, &super::super::Control::default(), |_| {})
            .unwrap_err();
        assert!(err.to_string().contains("missing factory deps"));
        Ok(())
    }
}
