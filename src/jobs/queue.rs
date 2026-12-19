use super::{Job, Summary, PENDING};
use crate::catalog;
use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const HISTORY_LIMIT: u32 = 16;

pub struct Waiting {
    pub id: i64,
    pub title: String,
    pub detail: String,
}

#[derive(Serialize, Deserialize)]
pub struct Completed {
    pub title: String,
    pub output: Option<PathBuf>,
    pub done: usize,
    pub warnings: usize,
    pub cancelled: bool,
}

pub fn waiting(db: &Connection) -> Result<Vec<Waiting>> {
    let mut query = db.prepare("SELECT id, title, detail FROM job_queue ORDER BY id")?;
    let rows = query.query_map([], |row| {
        Ok(Waiting {
            id: row.get(0)?,
            title: row.get(1)?,
            detail: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn enqueue(db: &Connection, job: &Job) -> Result<Waiting> {
    let title = job.label().to_owned();
    let detail = description(job);
    let request = serde_json::to_string(job)?;
    db.execute(
        "INSERT INTO job_queue (title, detail, request) VALUES (?1, ?2, ?3)",
        params![title, detail, request],
    )?;
    Ok(Waiting {
        id: db.last_insert_rowid(),
        title,
        detail,
    })
}

pub fn remove(db: &Connection, id: i64) -> Result<()> {
    db.execute("DELETE FROM job_queue WHERE id=?1", [id])?;
    Ok(())
}

pub fn promote(db: &Connection) -> Result<Option<(i64, Job)>> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let active: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM state WHERE key=?1)",
        [PENDING],
        |row| row.get(0),
    )?;
    ensure!(!active, "Còn tác vụ chưa hoàn tất");
    let first: Option<(i64, String)> = tx
        .query_row(
            "SELECT id, request FROM job_queue ORDER BY id LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((id, request)) = first else {
        return Ok(None);
    };
    let job = serde_json::from_str(&request)?;
    catalog::set_state(&tx, PENDING, &job)?;
    remove(&tx, id)?;
    tx.commit()?;
    Ok(Some((id, job)))
}

pub(super) fn record_completed(db: &Connection, summary: &Summary) -> Result<()> {
    let report = Completed {
        title: summary.title.clone(),
        output: summary.output.clone(),
        done: summary.progress.done,
        warnings: summary.progress.warnings,
        cancelled: summary.cancelled,
    };
    db.execute(
        "INSERT INTO job_history (report) VALUES (?1)",
        [serde_json::to_string(&report)?],
    )?;
    db.execute(
        "DELETE FROM job_history
         WHERE id <= (SELECT id FROM job_history ORDER BY id DESC LIMIT 1 OFFSET ?1)",
        [HISTORY_LIMIT],
    )?;
    Ok(())
}

pub fn completed(db: &Connection) -> Result<Vec<Completed>> {
    let mut query = db.prepare("SELECT report FROM job_history ORDER BY id DESC LIMIT ?1")?;
    let rows = query.query_map([HISTORY_LIMIT], |row| row.get::<_, String>(0))?;
    rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
}

fn description(job: &Job) -> String {
    let name = |path: &Path| path.display().to_string();
    match job {
        Job::Scan { roots } | Job::ScanGame { roots } => match roots.as_slice() {
            [root] => name(root),
            _ => format!("{} nguồn", roots.len()),
        },
        Job::ImportAtlas { metadata, target } => format!("{} → {}", name(metadata), name(target)),
        Job::Export {
            assets,
            format,
            target,
        } => {
            let input = match assets.as_slice() {
                [asset] => asset.name.clone(),
                _ => format!("{} tài nguyên", assets.len()),
            };
            format!("{input} · {} → {}", format.label(), name(target))
        }
        Job::RenderModelSprites { asset, target, .. }
        | Job::ExtractRar { asset, target }
        | Job::EditImage { asset, target, .. }
        | Job::Sprites { asset, target, .. }
        | Job::GodotSpriteBatch { asset, target, .. }
        | Job::BevySpriteBatch { asset, target, .. } => {
            format!("{} → {}", asset.name, name(target))
        }
        Job::ProduceXce { target, request } => {
            format!("{} → {}", request.profile.cli_name(), name(target))
        }
        Job::Hash { assets } => match assets.as_slice() {
            [asset] => asset.name.clone(),
            _ => format!("{} tài nguyên", assets.len()),
        },
    }
}
