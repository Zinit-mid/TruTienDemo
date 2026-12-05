use super::{verify_installer, Package};
use anyhow::{ensure, Context, Result};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

pub fn launch_installer(package: &Package, path: &Path) -> Result<()> {
    verify_installer(package, path)?;
    let mut buffer = [0u16; 1024];
    // Win32 writes a NUL-terminated path within the provided buffer.
    let written = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    ensure!(
        written > 0 && written < buffer.len(),
        "Không tìm thấy Windows Installer"
    );
    let executable = PathBuf::from(OsString::from_wide(&buffer[..written])).join("msiexec.exe");
    Command::new(executable)
        .arg("/i")
        .arg(path)
        .args(["/passive", "/norestart"])
        .spawn()
        .context("Không mở được Windows Installer")?;
    Ok(())
}
