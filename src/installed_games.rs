use anyhow::{ensure, Context, Result};
use keyvalues_parser::{Obj, Value, Vdf};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, DirEntry, File},
    io::{ErrorKind, Read},
    path::{Component, Path, PathBuf},
};

#[cfg(windows)]
mod windows;

const MANIFEST_LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Launcher {
    Steam,
    Epic,
}

impl Launcher {
    pub fn label(self) -> &'static str {
        match self {
            Self::Steam => "Steam",
            Self::Epic => "Epic Games",
        }
    }
}

#[derive(Debug)]
pub struct InstalledGame {
    pub name: String,
    pub directory: PathBuf,
    pub launcher: Launcher,
}

#[derive(Default)]
pub struct Discovery {
    pub games: Vec<InstalledGame>,
    pub unreadable: usize,
}

pub fn discover() -> Discovery {
    let steam_roots = steamlocate::locate_all()
        .unwrap_or_default()
        .into_iter()
        .map(|installation| installation.path().to_owned())
        .collect::<Vec<_>>();
    #[cfg(windows)]
    {
        let mut steam_roots = steam_roots;
        let epic_manifests = windows::launcher_paths(&mut steam_roots);
        discover_from(&steam_roots, &epic_manifests)
    }
    #[cfg(not(windows))]
    {
        discover_from(&steam_roots, &[])
    }
}

pub fn discover_from(steam_roots: &[PathBuf], epic_manifests: &[PathBuf]) -> Discovery {
    let mut unreadable = 0;
    let mut games = BTreeMap::new();
    let mut libraries = BTreeSet::new();
    for root in steam_roots.iter().filter_map(|root| game_directory(root)) {
        libraries.insert(root.clone());
        let library_file = root.join("steamapps").join("libraryfolders.vdf");
        match steam_paths(&library_file) {
            Ok(paths) => libraries.extend(paths.iter().filter_map(|path| game_directory(path))),
            Err(error) if is_missing(&error) => {}
            Err(_) => unreadable += 1,
        }
    }
    for library in libraries {
        let steamapps = library.join("steamapps");
        collect(&steamapps, &mut games, &mut unreadable, |entry| {
            let filename = entry.file_name();
            let Some(id) = filename
                .to_str()
                .and_then(|name| name.strip_prefix("appmanifest_"))
                .and_then(|name| name.strip_suffix(".acf"))
                .and_then(|id| id.parse::<u32>().ok())
            else {
                return Ok(None);
            };
            steam_game(&steamapps.join("common"), &entry.path(), id)
        });
    }
    let manifest_folders = epic_manifests
        .iter()
        .map(|path| path.canonicalize().unwrap_or_else(|_| path.clone()))
        .collect::<BTreeSet<_>>();
    for dir in manifest_folders {
        collect(&dir, &mut games, &mut unreadable, |entry| {
            if entry
                .path()
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("item"))
            {
                epic_game(&entry.path())
            } else {
                Ok(None)
            }
        });
    }
    let mut games = games.into_values().collect::<Vec<_>>();
    games.sort_by_cached_key(|game| {
        (
            game.name.to_lowercase(),
            game.launcher,
            game.directory.clone(),
        )
    });
    Discovery { games, unreadable }
}

fn collect(
    folder: &Path,
    games: &mut BTreeMap<PathBuf, InstalledGame>,
    unreadable: &mut usize,
    parse: impl Fn(&DirEntry) -> Result<Option<InstalledGame>>,
) {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            *unreadable += usize::from(error.kind() != ErrorKind::NotFound);
            return;
        }
    };
    for entry in entries {
        let result = entry
            .map_err(anyhow::Error::from)
            .and_then(|entry| parse(&entry));
        match result {
            Ok(Some(game)) => {
                games.entry(game.directory.clone()).or_insert(game);
            }
            Ok(None) => {}
            Err(_) => *unreadable += 1,
        }
    }
}

fn manifest(path: &Path) -> Result<String> {
    let info = fs::symlink_metadata(path)?;
    ensure!(
        info.is_file() && info.len() <= MANIFEST_LIMIT,
        "Manifest không phải tệp thường hoặc quá 4 MiB"
    );
    let mut text = String::new();
    File::open(path)?
        .take(MANIFEST_LIMIT + 1)
        .read_to_string(&mut text)?;
    ensure!(text.len() as u64 <= MANIFEST_LIMIT, "Manifest quá 4 MiB");
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    Ok(text)
}

fn is_missing(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|io| io.kind() == ErrorKind::NotFound)
}

fn vdf_field<'a, 'v>(obj: &'a Obj<'v>, key: &str) -> Option<&'a Value<'v>> {
    obj.iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
        .and_then(|(_, values)| values.first())
}

fn steam_paths(path: &Path) -> Result<Vec<PathBuf>> {
    let text = manifest(path)?;
    let vdf = Vdf::from(keyvalues_parser::parse(&text)?);
    ensure!(
        vdf.key.eq_ignore_ascii_case("libraryfolders"),
        "Thiếu LibraryFolders"
    );
    let libraries = vdf
        .value
        .get_obj()
        .context("Danh sách thư viện Steam không hợp lệ")?;
    Ok(libraries
        .iter()
        .filter(|(key, _)| key.parse::<u32>().is_ok())
        .filter_map(|(_, records)| {
            let record = records.first()?;
            record
                .get_str()
                .or_else(|| vdf_field(record.get_obj()?, "path")?.get_str())
        })
        .map(PathBuf::from)
        .collect())
}

fn steam_game(common: &Path, path: &Path, expected_id: u32) -> Result<Option<InstalledGame>> {
    let text = manifest(path)?;
    let vdf = Vdf::from(keyvalues_parser::parse(&text)?);
    ensure!(vdf.key.eq_ignore_ascii_case("AppState"), "Thiếu AppState");
    let state = vdf.value.get_obj().context("AppState không hợp lệ")?;
    let get = |key| vdf_field(state, key).and_then(Value::get_str);
    ensure!(
        get("appid").and_then(|id| id.parse::<u32>().ok()) == Some(expected_id),
        "Mã ứng dụng Steam không khớp"
    );
    if let Some(flags) = get("StateFlags") {
        let flags = steamlocate::app::StateFlags(flags.parse()?);
        if !flags
            .flags()
            .any(|flag| flag == steamlocate::app::StateFlag::FullyInstalled)
        {
            return Ok(None);
        }
    }
    let name = get("installdir").context("Thiếu thư mục cài Steam")?;
    ensure!(
        !name.contains(['/', '\\', ':'])
            && !name.ends_with([' ', '.'])
            && matches!(
                Path::new(name).components().next(),
                Some(Component::Normal(_))
            ),
        "Tên thư mục cài Steam không hợp lệ"
    );
    Ok(resolve_game(
        &common.join(name),
        get("name"),
        Launcher::Steam,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicItem {
    install_location: Option<PathBuf>,
    display_name: Option<String>,
    app_name: Option<String>,
    main_game_app_name: Option<String>,
    #[serde(default, rename = "bIsIncompleteInstall")]
    incomplete: bool,
}

fn epic_game(path: &Path) -> Result<Option<InstalledGame>> {
    let item: EpicItem = serde_json::from_str(&manifest(path)?)?;
    let app = item.app_name.as_deref().unwrap_or_default();
    let main = item.main_game_app_name.as_deref().unwrap_or_default();
    if item.incomplete || (!app.is_empty() && !main.is_empty() && !app.eq_ignore_ascii_case(main)) {
        return Ok(None);
    }
    Ok(item
        .install_location
        .as_ref()
        .and_then(|path| resolve_game(path, item.display_name.as_deref(), Launcher::Epic)))
}

fn game_directory(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let path = path.canonicalize().ok()?;
    path.is_dir().then_some(path)
}

fn resolve_game(path: &Path, title: Option<&str>, launcher: Launcher) -> Option<InstalledGame> {
    let directory = game_directory(path)?;
    let name = match title.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => name.to_owned(),
        None => directory.file_name()?.to_string_lossy().into_owned(),
    };
    Some(InstalledGame {
        name,
        directory,
        launcher,
    })
}
