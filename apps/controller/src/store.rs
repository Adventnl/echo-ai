mod import;

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::ring::{Palettes, Phase};

pub use import::{Import, import_dot, tls};

#[derive(Clone)]
pub struct Store(PathBuf);

pub struct Dot {
    pub id: String,
    pub label: String,
    pub firmware: String,
    pub token: String,
    pub config: Map<String, Value>,
    pub cert: Vec<u8>,
    pub key: Vec<u8>,
}

#[derive(Serialize)]
pub struct Log {
    pub ts: i64,
    pub level: String,
    pub source: String,
    pub message: String,
}

pub enum Update {
    Log(Log),
    Volume(u8),
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    fn connection(&self) -> Result<Connection> {
        let conn = Connection::open_with_flags(&self.0, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .context("open controller state; run import-dot first")?;
        conn.busy_timeout(Duration::from_secs(2))?;
        Ok(conn)
    }

    pub fn dot(&self) -> Result<Dot> {
        let conn = self.connection()?;
        let mut dot = conn
            .query_row(
                "SELECT id, label, firmware, token, config, cert, key FROM dot",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get::<_, String>(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .map(
                |(id, label, firmware, token, config, cert, key)| -> Result<Dot> {
                    Ok(Dot {
                        id,
                        label,
                        firmware,
                        token,
                        config: serde_json::from_str(&config)?,
                        cert,
                        key,
                    })
                },
            )??;
        if let Some(level) = conn
            .query_row("SELECT level FROM volume", [], |row| row.get::<_, u8>(0))
            .optional()?
        {
            dot.config.insert("startupVolume".into(), level.into());
        }
        Ok(dot)
    }

    pub fn palettes(&self) -> Result<Palettes> {
        let conn = self.connection()?;
        let mut query = conn.prepare("SELECT phase, colors FROM palettes")?;
        let mut rows = query.query([])?;
        let mut palettes = Palettes::new();
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            let phase = Phase::ALL
                .into_iter()
                .find(|phase| phase.name() == name)
                .context("invalid stored ring phase")?;
            let colors: String = row.get(1)?;
            palettes.insert(
                phase,
                colors.split_whitespace().map(str::to_owned).collect(),
            );
        }
        Ok(palettes)
    }

    pub fn save_palette(&self, phase: Phase, colors: Option<&[String]>) -> Result<()> {
        let conn = self.connection()?;
        if let Some(colors) = colors {
            conn.execute(
                "INSERT OR REPLACE INTO palettes VALUES (?1, ?2)",
                params![phase.name(), colors.join(" ")],
            )?;
        } else {
            conn.execute("DELETE FROM palettes WHERE phase = ?1", [phase.name()])?;
        }
        Ok(())
    }

    pub fn password_ready(&self) -> Result<()> {
        let exists: bool =
            self.connection()?
                .query_row("SELECT EXISTS(SELECT 1 FROM admin)", [], |row| row.get(0))?;
        ensure!(
            exists,
            "run set-admin-password before starting the dashboard"
        );
        Ok(())
    }

    pub fn set_password(&self, password: &str) -> Result<()> {
        ensure!(
            (1..=72).contains(&password.len()) && !password.contains('\0'),
            "use a password of 1 to 72 bytes without NUL"
        );
        let hash = bcrypt::hash(password, bcrypt::DEFAULT_COST)?;
        let mut conn = self.connection()?;
        let transaction = conn.transaction()?;
        transaction.execute("INSERT OR REPLACE INTO admin VALUES (1, ?1)", [&hash])?;
        transaction.execute("DELETE FROM sessions", [])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn login(&self, username: &str, password: &str) -> Result<Option<String>> {
        if username != "admin" || !(1..=72).contains(&password.len()) || password.contains('\0') {
            return Ok(None);
        }
        let conn = self.connection()?;
        let hash: String = conn.query_row("SELECT hash FROM admin", [], |row| row.get(0))?;
        if !bcrypt::verify(password, &hash)? {
            return Ok(None);
        }
        let token = Uuid::new_v4().to_string();
        let now = now_ms();
        conn.execute("DELETE FROM sessions WHERE expires <= ?1", [now])?;
        let inserted = conn.execute(
            "INSERT INTO sessions SELECT ?1, ?2 FROM admin WHERE hash = ?3",
            params![token, now + 86_400_000, hash],
        )?;
        Ok((inserted == 1).then_some(token))
    }

    pub fn session(&self, token: Uuid) -> Result<bool> {
        Ok(self.connection()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE id = ?1 AND expires > ?2)",
            params![token.to_string(), now_ms()],
            |row| row.get(0),
        )?)
    }

    pub fn logout(&self, token: Uuid) -> Result<()> {
        self.connection()?
            .execute("DELETE FROM sessions WHERE id = ?1", [token.to_string()])?;
        Ok(())
    }

    pub fn logs(&self, before: i64, limit: u16) -> Result<Vec<Log>> {
        let conn = self.connection()?;
        let mut stmt = conn.prepare(
            "SELECT ts, level, source, message FROM logs WHERE ts < ?1 ORDER BY ts DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![before, limit], |row| {
            Ok(Log {
                ts: row.get(0)?,
                level: row.get(1)?,
                source: row.get(2)?,
                message: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn writer(&self, mut updates: tokio::sync::mpsc::Receiver<Update>) -> Result<()> {
        let conn = self.connection()?;
        while let Some(update) = updates.blocking_recv() {
            let result = match update {
                Update::Volume(level) => {
                    conn.execute("INSERT OR REPLACE INTO volume VALUES(1, ?1)", [level])
                }
                Update::Log(entry) => insert_log(&conn, entry),
            };
            if let Err(error) = result {
                tracing::warn!(%error, "could not persist device update");
            }
        }
        Ok(())
    }
}

fn insert_log(conn: &Connection, log: Log) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO logs SELECT max(?1, coalesce(max(ts) + 1, 0)), ?2, ?3, ?4 FROM logs",
        params![log.ts, log.level, log.source, log.message],
    )?;
    conn.execute("DELETE FROM logs WHERE ts <= coalesce((SELECT ts FROM logs ORDER BY ts DESC LIMIT 1 OFFSET 2000), -1)", [])
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn read_only(path: &Path) -> Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("open {}", path.display()))
}
