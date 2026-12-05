use std::{env, path::PathBuf};
use winreg::{
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
    RegKey,
};

pub(super) fn launcher_paths(steam: &mut Vec<PathBuf>) -> Vec<PathBuf> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    if let Some(path) = registry_path(&user, r"Software\Valve\Steam", "SteamPath", KEY_READ) {
        steam.push(path);
    }
    for key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(folder) = env::var_os(key) {
            steam.push(PathBuf::from(folder).join("Steam"));
        }
    }
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut epic = Vec::new();
    for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
        if let Some(path) = registry_path(
            &machine,
            r"Software\Epic Games\EpicGamesLauncher",
            "AppDataPath",
            KEY_READ | view,
        ) {
            epic.push(path.join("Manifests"));
        }
    }
    if let Some(folder) = env::var_os("ProgramData") {
        epic.push(
            PathBuf::from(folder)
                .join("Epic")
                .join("EpicGamesLauncher")
                .join("Data")
                .join("Manifests"),
        );
    }
    epic
}

fn registry_path(hive: &RegKey, subkey: &str, value: &str, access: u32) -> Option<PathBuf> {
    let path = hive
        .open_subkey_with_flags(subkey, access)
        .ok()?
        .get_value::<String, _>(value)
        .ok()?;
    Some(PathBuf::from(path))
}
