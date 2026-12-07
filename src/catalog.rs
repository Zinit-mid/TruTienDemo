use crate::media::SpriteSetup;
use anyhow::{bail, ensure, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

mod restore;
pub use restore::restore;

const SCHEMA_VERSION: i64 = 1;
const LIBRARY_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS asset (
  id TEXT PRIMARY KEY NOT NULL,
  data TEXT NOT NULL,
  favorite INTEGER NOT NULL DEFAULT 0,
  custom_group TEXT,
  sha256 TEXT
);
CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS job_queue (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  detail TEXT NOT NULL,
  request TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS job_history (id INTEGER PRIMARY KEY, report TEXT NOT NULL);";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Group {
    Character,
    Monster,
    Boss,
    Animation,
    Weapon,
    Equipment,
    Image,
    Model,
    Skill,
    Map,
    Audio,
    Data,
    Archive,
    Unknown,
}

impl Group {
    pub const ALL: [Self; 14] = [
        Self::Character,
        Self::Monster,
        Self::Boss,
        Self::Animation,
        Self::Weapon,
        Self::Equipment,
        Self::Image,
        Self::Model,
        Self::Skill,
        Self::Map,
        Self::Audio,
        Self::Data,
        Self::Archive,
        Self::Unknown,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Character => "Nhân vật và NPC",
            Self::Monster => "Quái vật",
            Self::Boss => "Boss",
            Self::Animation => "Chuyển động",
            Self::Weapon => "Vũ khí",
            Self::Equipment => "Trang bị",
            Self::Image => "Hình ảnh 2D",
            Self::Model => "Mô hình 3D",
            Self::Skill => "Kỹ năng và hiệu ứng",
            Self::Map => "Bản đồ và môi trường",
            Self::Audio => "Âm thanh",
            Self::Data => "Dữ liệu",
            Self::Archive => "Gói lưu trữ",
            Self::Unknown => "Chưa phân loại",
        }
    }

    pub fn folder(self) -> &'static str {
        match self {
            Self::Character => "Characters",
            Self::Monster => "Monsters",
            Self::Boss => "Bosses",
            Self::Animation => "Animations",
            Self::Weapon => "Weapons",
            Self::Equipment => "Equipment",
            Self::Image => "Images",
            Self::Model => "Models",
            Self::Skill => "Skills",
            Self::Map => "Maps",
            Self::Audio => "Audio",
            Self::Data => "Metadata",
            Self::Archive => "Archives",
            Self::Unknown => "Unclassified",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Origin {
    File(PathBuf),
    Zip {
        archive: PathBuf,
        index: usize,
        name: String,
        crc: u32,
    },
    Pck(Box<PckOrigin>),
    Mpk(Box<MpkOrigin>),
    Unity(Box<UnityOrigin>),
    UnityObject(Box<UnityObjectOrigin>),
    StoredArchive(Box<StoredArchiveOrigin>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredArchiveOrigin {
    pub archive: PathBuf,
    pub archive_size: u64,
    pub path: String,
    pub offset: u64,
    pub preload_offset: u64,
    pub preload_size: u16,
    pub crc32: Option<u32>,
    pub part: Option<VpkPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stored_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compression: Option<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VpkPart {
    pub index: u16,
    pub size: u64,
    pub modified_ns: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PckOrigin {
    pub archive: PathBuf,
    pub path: String,
    pub offset: u64,
    pub archive_size: u64,
    pub checksum: [u8; 16],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MpkOrigin {
    pub archive: PathBuf,
    pub archive_size: u64,
    pub offset: u64,
    pub file_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stored_size: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UnityOrigin {
    pub archive: PathBuf,
    pub archive_size: u64,
    pub index: usize,
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum SerializedSource {
    File { path: PathBuf, size: u64 },
    Bundle { entry: UnityOrigin, size: u64 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UnityObjectOrigin {
    pub source: SerializedSource,
    pub path_id: i64,
    pub class_id: i32,
    pub offset: u64,
}

impl Origin {
    pub fn display(&self) -> String {
        match self {
            Self::File(path) => path.display().to_string(),
            Self::Zip { archive, name, .. } => format!("{} → {name}", archive.display()),
            Self::UnityObject(object) => {
                let path = match &object.source {
                    SerializedSource::File { path, .. } => path.display().to_string(),
                    SerializedSource::Bundle { entry, .. } => {
                        format!("{} → {}", entry.archive.display(), entry.path)
                    }
                };
                format!("{path} → Path ID {}", object.path_id)
            }
            Self::Unity(entry) => format!("{} → {}", entry.archive.display(), entry.path),
            Self::Mpk(entry) => format!("{} → {:016x}", entry.archive.display(), entry.file_id),
            Self::Pck(entry) => format!("{} → res://{}", entry.archive.display(), entry.path),
            Self::StoredArchive(entry) => format!("{} → {}", entry.archive.display(), entry.path),
        }
    }
    pub fn source_path(&self) -> &Path {
        match self {
            Self::File(path) | Self::Zip { archive: path, .. } => path,
            Self::Pck(entry) => &entry.archive,
            Self::Mpk(entry) => &entry.archive,
            Self::StoredArchive(entry) => &entry.archive,
            Self::Unity(entry) => &entry.archive,
            Self::UnityObject(object) => match &object.source {
                SerializedSource::File { path, .. } => path,
                SerializedSource::Bundle { entry, .. } => &entry.archive,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub name: String,
    pub group: Group,
    pub format: String,
    pub origin: Origin,
    pub size: u64,
    #[serde(default)]
    pub modified_ns: Option<u64>,
    pub detail: Option<String>,
    pub favorite: bool,
    pub custom_group: Option<Group>,
    pub sha256: Option<String>,
}

impl Asset {
    pub fn in_source_folder(&self, folder: Option<&Path>) -> bool {
        folder.is_none_or(|folder| self.origin.source_path().starts_with(folder))
    }

    pub fn group(&self) -> Group {
        self.custom_group.unwrap_or(self.group)
    }
}

const SOURCE_FOLDERS: &str = "source_folders";

pub fn source_folders(db: &Connection) -> Result<BTreeSet<PathBuf>> {
    Ok(get_state(db, SOURCE_FOLDERS)?.unwrap_or_default())
}

pub(crate) fn add_source_folders(db: &Connection, discovered: BTreeSet<PathBuf>) -> Result<()> {
    if !discovered.is_empty() {
        let transaction = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
        let mut folders = source_folders(&transaction)?;
        folders.extend(discovered);
        set_state(&transaction, SOURCE_FOLDERS, &folders)?;
        transaction.commit()?;
    }
    Ok(())
}

pub fn database(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(6))?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        bail!("Thư viện được tạo bởi phiên bản ứng dụng mới hơn");
    }
    db.execute_batch("PRAGMA journal_mode=WAL;")?;
    let transaction = Transaction::new_unchecked(&db, TransactionBehavior::Immediate)?;
    transaction.execute_batch(LIBRARY_SCHEMA)?;
    transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    transaction.commit()?;
    Ok(db)
}

pub fn assets(db: &Connection) -> Result<Vec<Asset>> {
    let mut query = db.prepare("SELECT data, favorite, custom_group, sha256 FROM asset")?;
    let rows = query.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, bool>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })?;
    rows.map(|row| {
        let (data, favorite, group, sha256) = row?;
        let mut asset: Asset = serde_json::from_str(&data)?;
        asset.favorite = favorite;
        asset.custom_group = group.map(|v| serde_json::from_str(&v)).transpose()?;
        asset.sha256 = sha256;
        Ok(asset)
    })
    .collect()
}

pub fn put(db: &Connection, asset: &Asset) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO asset (id, data) VALUES (?1, ?2)
         ON CONFLICT(id) DO UPDATE SET data=excluded.data,
           sha256=CASE WHEN asset.data=excluded.data THEN asset.sha256 ELSE NULL END",
    )?
    .execute(params![asset.id, serde_json::to_string(asset)?])?;
    Ok(())
}

pub fn preferences(db: &Connection, asset: &Asset) -> Result<()> {
    let group = asset
        .custom_group
        .map(|v| serde_json::to_string(&v))
        .transpose()?;
    db.execute(
        "UPDATE asset SET favorite=?2, custom_group=?3 WHERE id=?1",
        params![asset.id, asset.favorite, group],
    )?;
    Ok(())
}

pub fn set_hash(db: &Connection, id: &str, hash: &str) -> Result<()> {
    db.prepare_cached("UPDATE asset SET sha256=?2 WHERE id=?1")?
        .execute(params![id, hash])?;
    Ok(())
}

pub fn set_hashes(db: &Connection, hashes: &[(String, String)]) -> Result<()> {
    if hashes.is_empty() {
        return Ok(());
    }
    let transaction = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    {
        let mut statement = transaction.prepare_cached("UPDATE asset SET sha256=?2 WHERE id=?1")?;
        for (id, hash) in hashes {
            statement.execute(params![id, hash])?;
        }
    }
    transaction.commit()?;
    Ok(())
}

pub fn get_state<T: for<'de> Deserialize<'de>>(db: &Connection, key: &str) -> Result<Option<T>> {
    let value: Option<String> = db
        .query_row("SELECT value FROM state WHERE key=?1", [key], |r| r.get(0))
        .optional()?;
    Ok(value
        .map(|value| serde_json::from_str(&value))
        .transpose()?)
}

pub fn set_state<T: Serialize>(db: &Connection, key: &str, value: &T) -> Result<()> {
    db.execute(
        "INSERT INTO state VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, serde_json::to_string(value)?],
    )?;
    Ok(())
}

pub fn remove_state(db: &Connection, key: &str) -> Result<()> {
    db.execute("DELETE FROM state WHERE key=?1", [key])?;
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct SavedSpriteSetup {
    dimensions: [u32; 2],
    setup: SpriteSetup,
}

pub fn save_sprite_setup(
    db: &Connection,
    asset_id: &str,
    dimensions: [u32; 2],
    setup: SpriteSetup,
) -> Result<()> {
    setup.validate(dimensions)?;
    set_state(
        db,
        &format!("sprite_setup:{asset_id}"),
        &SavedSpriteSetup { dimensions, setup },
    )
}

pub fn load_sprite_setup(
    db: &Connection,
    asset_id: &str,
    dimensions: [u32; 2],
) -> Result<Option<SpriteSetup>> {
    let Some(saved) = get_state::<SavedSpriteSetup>(db, &format!("sprite_setup:{asset_id}"))?
    else {
        return Ok(None);
    };
    ensure!(
        saved.dimensions == dimensions,
        "Kích thước ảnh đã thay đổi. Hãy chỉnh lại lưới và lưu cấu hình mới."
    );
    saved.setup.validate(dimensions)?;
    Ok(Some(saved.setup))
}

pub fn backup(db: &Connection, destination: &Path) -> Result<PathBuf> {
    let staging = tempfile::Builder::new()
        .prefix(".backup-")
        .tempfile_in(destination)?;
    db.execute(
        "VACUUM INTO ?1",
        [staging
            .path()
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Đường dẫn UTF-8 không hợp lệ"))?],
    )?;
    staging.as_file().sync_all()?;
    let file_name = staging
        .path()
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let suffix = file_name.strip_prefix(".backup-").unwrap_or(&file_name);
    let backup_name = format!("thu-vien-{suffix}.sqlite3");
    let path = destination.join(backup_name);
    staging.persist_noclobber(&path)?;
    Ok(path)
}

pub fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}
