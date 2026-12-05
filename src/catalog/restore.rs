use super::{backup, LIBRARY_SCHEMA, SCHEMA_VERSION};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags, Transaction, TransactionBehavior,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub fn restore<T>(
    db: &mut Connection,
    source: &Path,
    read_state: impl FnOnce(&Connection) -> Result<T>,
) -> Result<(PathBuf, T)> {
    let current = PathBuf::from(db.path().context("Thư viện không nằm trên đĩa")?);
    let directory = current
        .parent()
        .context("Không tìm thấy thư mục thư viện")?;
    ensure!(source.is_file(), "Bản sao lưu phải là một tệp SQLite");
    ensure!(
        !same_file::is_same_file(&current, source)?,
        "Hãy chọn bản sao lưu khác với thư viện đang mở"
    );
    ensure!(
        db.is_autocommit(),
        "Thư viện đang có giao dịch chưa hoàn tất"
    );

    let input = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .context("Không mở được bản sao lưu")?;
    input.busy_timeout(Duration::from_secs(6))?;
    input.pragma_update(None, "trusted_schema", false)?;
    let snapshot = Transaction::new_unchecked(&input, TransactionBehavior::Deferred)?;
    validate_schema(&snapshot).context("Bản sao lưu không hợp lệ")?;

    let staging = tempfile::Builder::new()
        .prefix(".restore-")
        .tempdir_in(directory)?;
    let mut prepared = Connection::open(staging.path().join("thu-vien.sqlite3"))?;
    copy(&snapshot, &mut prepared).context("Không đọc được bản sao lưu")?;
    snapshot.commit()?;
    prepared.pragma_update(None, "trusted_schema", false)?;
    let check: String = prepared.query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;
    ensure!(check == "ok", "Bản sao lưu SQLite bị hỏng: {check}");
    prepared.execute_batch(LIBRARY_SCHEMA)?;
    let state = read_state(&prepared).context("Không đọc được dữ liệu trong bản sao lưu")?;

    let safety_dir = directory.join("sao-luu-truoc-khoi-phuc");
    std::fs::create_dir_all(&safety_dir)?;
    let rollback = backup(db, &safety_dir).context("Không tạo được bản dự phòng")?;
    db.flush_prepared_statement_cache();
    copy(&prepared, db).with_context(|| {
        format!(
            "Không áp dụng được bản sao lưu. Bản dự phòng tại {}",
            rollback.display()
        )
    })?;
    Ok((rollback, state))
}

fn copy(source: &Connection, target: &mut Connection) -> Result<()> {
    let backup = Backup::new(source, target)?;
    let started = Instant::now();
    loop {
        match backup.step(-1)? {
            StepResult::Done => return Ok(()),
            StepResult::Busy | StepResult::Locked => {
                ensure!(
                    started.elapsed() < Duration::from_secs(6),
                    "Tệp SQLite đang được sử dụng"
                );
                std::thread::sleep(Duration::from_millis(40));
            }
            _ => bail!("SQLite chưa hoàn tất sao chép"),
        }
    }
}

fn validate_schema(input: &Connection) -> Result<()> {
    let version: i64 = input.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    ensure!(
        version == SCHEMA_VERSION,
        "Phiên bản cơ sở dữ liệu không tương thích"
    );
    let reference = Connection::open_in_memory()?;
    reference.execute_batch(LIBRARY_SCHEMA)?;
    let schema = definitions(input)?;
    let expected = definitions(&reference)?;
    ensure!(
        schema.contains_key("asset")
            && schema.contains_key("state")
            && schema
                .keys()
                .all(|name| schema.get(name) == expected.get(name)),
        "Tệp này không có cấu trúc thư viện Game Asset Studio"
    );
    Ok(())
}

fn definitions(db: &Connection) -> Result<BTreeMap<String, (String, String)>> {
    let mut query =
        db.prepare("SELECT name, type, sql FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'")?;
    let rows = query.query_map([], |row| {
        let sql: String = row.get(2)?;
        let definition: String = sql
            .split_whitespace()
            .collect::<String>()
            .to_ascii_lowercase();
        Ok((row.get(0)?, (row.get(1)?, definition)))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
