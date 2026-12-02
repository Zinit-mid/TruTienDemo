use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Phiên bản schema hiện tại của thư viện SQLite.
pub const SCHEMA_VERSION: i64 = 2;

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
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PckOrigin {
    pub archive: PathBuf,
    pub path: String,
    pub offset: u64,
    pub archive_size: u64,
    pub checksum: [u8; 16],
}

impl Origin {
    /// Tệp trên đĩa chứa tài nguyên: chính tệp đó hoặc gói ZIP chứa mục.
    pub fn path(&self) -> &Path {
        self.source_path()
    }

    pub fn display(&self) -> String {
        match self {
            Self::File(path) => path.display().to_string(),
            Self::Zip { archive, name, .. } => format!("{} → {name}", archive.display()),
            Self::Pck(entry) => format!("{} → res://{}", entry.archive.display(), entry.path),
        }
    }
    pub fn source_path(&self) -> &Path {
        match self {
            Self::File(path) | Self::Zip { archive: path, .. } => path,
            Self::Pck(entry) => &entry.archive,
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
    pub fn group(&self) -> Group {
        self.custom_group.unwrap_or(self.group)
    }
}

/// ID ổn định của tài nguyên. Mục ZIP dùng tên mục, không dùng thứ tự trong gói,
/// để sửa gói không làm nhân đôi thư viện.
pub fn asset_id(origin: &Origin) -> String {
    let key = match origin {
        Origin::File(path) => format!("file:{}", path.display()),
        Origin::Zip { archive, name, .. } => format!("zip:{}:{name}", archive.display()),
        Origin::Pck(entry) => format!("pck:{}:{}", entry.archive.display(), entry.path),
    };
    format!("{:x}", Sha256::digest(key.as_bytes()))
}

pub fn database(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(6))?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        bail!("Thư viện được tạo bởi phiên bản ứng dụng mới hơn");
    }
    db.execute_batch("PRAGMA journal_mode=WAL;")?;
    if version < SCHEMA_VERSION {
        migrate(&db, path, version)?;
    }
    Ok(db)
}

fn migrate(db: &Connection, path: &Path, version: i64) -> Result<()> {
    if version >= 1 {
        if let Some(parent) = path.parent() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let copy = parent.join(format!("{name}.v{version}.bak"));
            if !copy.exists() {
                let copy = copy
                    .to_str()
                    .ok_or_else(|| anyhow::anyhow!("Đường dẫn UTF-8 không hợp lệ"))?;
                db.execute("VACUUM INTO ?1", [copy])?;
            }
        }
    }
    let transaction = db.unchecked_transaction()?;
    if version < 1 {
        transaction.execute_batch(
            "CREATE TABLE IF NOT EXISTS asset (
               id TEXT PRIMARY KEY NOT NULL,
               data TEXT NOT NULL,
               favorite INTEGER NOT NULL DEFAULT 0,
               custom_group TEXT,
               sha256 TEXT
             );
             CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);",
        )?;
    }
    if version < 2 {
        transaction.execute_batch(
            "ALTER TABLE asset ADD COLUMN root TEXT;
             ALTER TABLE asset ADD COLUMN seen INTEGER NOT NULL DEFAULT 0;",
        )?;
        reindex_v2(&transaction)?;
    }
    transaction.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
    transaction.commit()?;
    Ok(())
}

/// Đổi ID sang dạng ổn định và bỏ tiền tố `\\?\` của Windows trong đường dẫn đã lưu.
fn reindex_v2(db: &Connection) -> Result<()> {
    let rows: Vec<(String, String)> = db
        .prepare("SELECT id, data FROM asset")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (old_id, data) in rows {
        let Ok(mut asset) = serde_json::from_str::<Asset>(&data) else {
            continue;
        };
        match &mut asset.origin {
            Origin::File(path) | Origin::Zip { archive: path, .. } => {
                *path = dunce::simplified(path).to_path_buf();
            }
            Origin::Pck(entry) => {
                entry.archive = dunce::simplified(&entry.archive).to_path_buf();
            }
        }
        asset.id = asset_id(&asset.origin);
        if asset.id == old_id && serde_json::to_string(&asset)? == data {
            continue;
        }
        db.execute(
            "INSERT OR IGNORE INTO asset (id, data, favorite, custom_group, sha256)
             SELECT ?2, ?3, favorite, custom_group, sha256 FROM asset WHERE id=?1",
            params![old_id, asset.id, serde_json::to_string(&asset)?],
        )?;
        if asset.id != old_id {
            db.execute("DELETE FROM asset WHERE id=?1", [&old_id])?;
        }
    }
    Ok(())
}

pub fn assets(db: &Connection) -> Result<Vec<Asset>> {
    Ok(load_assets(db)?.0)
}

/// Đọc thư viện, bỏ qua các dòng hỏng và trả về số dòng bị bỏ qua.
pub fn load_assets(db: &Connection) -> Result<(Vec<Asset>, usize)> {
    let mut query = db.prepare("SELECT data, favorite, custom_group, sha256 FROM asset")?;
    let rows = query.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, bool>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })?;
    let mut assets = Vec::new();
    let mut skipped = 0;
    for row in rows {
        let (data, favorite, group, sha256) = row?;
        let parsed = (|| -> Result<Asset> {
            let mut asset: Asset = serde_json::from_str(&data)?;
            asset.favorite = favorite;
            asset.custom_group = group.map(|v| serde_json::from_str(&v)).transpose()?;
            asset.sha256 = sha256;
            Ok(asset)
        })();
        match parsed {
            Ok(asset) => assets.push(asset),
            Err(_) => skipped += 1,
        }
    }
    Ok((assets, skipped))
}

/// Ghi tài nguyên vừa quét, kèm thư mục gốc của lượt quét và mã lượt quét.
pub fn put(db: &Connection, asset: &Asset, root: &str, seen: i64) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO asset (id, data, root, seen) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET data=excluded.data, root=excluded.root,
           seen=excluded.seen,
           sha256=CASE WHEN asset.data=excluded.data THEN asset.sha256 ELSE NULL END",
    )?
    .execute(params![asset.id, serde_json::to_string(asset)?, root, seen])?;
    Ok(())
}

/// Mã cho một lượt quét mới, lớn hơn mọi lượt trước.
pub fn next_scan(db: &Connection) -> Result<i64> {
    Ok(
        db.query_row("SELECT COALESCE(MAX(seen), 0) + 1 FROM asset", [], |r| {
            r.get(0)
        })?,
    )
}

/// Xóa các mục nằm dưới `roots` nhưng không xuất hiện trong lượt quét `seen`.
/// Mục có đường dẫn nằm dưới `keep` (tệp hoặc thư mục đọc lỗi trong lượt này) được giữ lại.
pub fn remove_unseen(
    db: &Connection,
    roots: &[PathBuf],
    seen: i64,
    keep: &[PathBuf],
) -> Result<usize> {
    let rows: Vec<(String, String)> = db
        .prepare("SELECT id, data FROM asset WHERE seen <> ?1")?
        .query_map([seen], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut removed = 0;
    for (id, data) in rows {
        let Ok(asset) = serde_json::from_str::<Asset>(&data) else {
            continue;
        };
        let path = asset.origin.path();
        if roots.iter().any(|root| path.starts_with(root))
            && !keep.iter().any(|kept| path.starts_with(kept))
        {
            removed += db.execute("DELETE FROM asset WHERE id=?1", [id])?;
        }
    }
    Ok(removed)
}

/// Xóa các mục mà tệp nguồn (hoặc gói ZIP chứa nó) không còn trên đĩa.
pub fn remove_missing(db: &Connection, check: impl Fn() -> Result<()>) -> Result<usize> {
    let mut removed = 0;
    for asset in assets(db)? {
        check()?;
        if !asset.origin.path().is_file() {
            removed += db.execute("DELETE FROM asset WHERE id=?1", [&asset.id])?;
        }
    }
    Ok(removed)
}

pub fn preferences(db: &Connection, asset: &Asset) -> Result<()> {
    set_preferences(db, &asset.id, asset.favorite, asset.custom_group)
}

pub fn set_preferences(
    db: &Connection,
    id: &str,
    favorite: bool,
    custom_group: Option<Group>,
) -> Result<()> {
    let group = custom_group
        .map(|v| serde_json::to_string(&v))
        .transpose()?;
    db.execute(
        "UPDATE asset SET favorite=?2, custom_group=?3 WHERE id=?1",
        params![id, favorite, group],
    )?;
    Ok(())
}

pub fn set_hash(db: &Connection, id: &str, hash: &str) -> Result<()> {
    db.prepare_cached("UPDATE asset SET sha256=?2 WHERE id=?1")?
        .execute(params![id, hash])?;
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
    let backup_name = format!(
        "thu-vien-{}.sqlite3",
        &staging
            .path()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()[8..]
    );
    let path = destination.join(backup_name);
    staging.persist_noclobber(&path)?;
    Ok(path)
}

pub fn byte_label(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GiB", bytes as f64 / (1024.0 * MIB))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}
