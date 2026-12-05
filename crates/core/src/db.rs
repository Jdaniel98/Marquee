use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use crate::error::Result;

/// Schema migrations, applied in order. `PRAGMA user_version` records how
/// many have run. Never edit a shipped migration; append a new one.
const MIGRATIONS: &[&str] = &[
    // 1: addons, watch progress, settings
    "
    CREATE TABLE addons (
        url          TEXT PRIMARY KEY,
        manifest     TEXT NOT NULL,
        position     INTEGER NOT NULL,
        enabled      INTEGER NOT NULL DEFAULT 1,
        installed_at INTEGER NOT NULL -- ms since epoch
    );
    CREATE TABLE progress (
        video_id   TEXT PRIMARY KEY,
        meta_id    TEXT NOT NULL,
        kind       TEXT NOT NULL,
        name       TEXT NOT NULL,
        poster     TEXT,
        background TEXT,
        season     INTEGER,
        episode    INTEGER,
        position   REAL NOT NULL,
        duration   REAL NOT NULL,
        finished   INTEGER NOT NULL DEFAULT 0,
        updated_at INTEGER NOT NULL -- ms since epoch
    );
    CREATE INDEX progress_by_meta ON progress (meta_id, updated_at DESC);
    CREATE INDEX progress_recent ON progress (finished, updated_at DESC);
    CREATE TABLE settings (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    ",
    // 2: library, playlists, hiding titles from Continue Watching
    "
    CREATE TABLE titles (
        meta_id      TEXT PRIMARY KEY,
        kind         TEXT NOT NULL,
        name         TEXT NOT NULL,
        poster       TEXT,
        background   TEXT,
        release_info TEXT,
        updated_at   INTEGER NOT NULL
    );
    CREATE TABLE library (
        meta_id  TEXT PRIMARY KEY REFERENCES titles (meta_id),
        added_at INTEGER NOT NULL
    );
    CREATE TABLE playlists (
        id          INTEGER PRIMARY KEY,
        name        TEXT NOT NULL,
        description TEXT,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL
    );
    CREATE TABLE playlist_items (
        playlist_id INTEGER NOT NULL REFERENCES playlists (id) ON DELETE CASCADE,
        meta_id     TEXT NOT NULL REFERENCES titles (meta_id),
        position    INTEGER NOT NULL,
        added_at    INTEGER NOT NULL,
        PRIMARY KEY (playlist_id, meta_id)
    );
    CREATE INDEX playlist_items_by_title ON playlist_items (meta_id);
    ALTER TABLE progress ADD COLUMN dismissed INTEGER NOT NULL DEFAULT 0;
    ",
    // 3: ratings from MDBList, kept for a few days to spare the daily quota
    "
    CREATE TABLE ratings_cache (
        key        TEXT PRIMARY KEY,
        body       TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    );
    ",
    // 4: drop ratings cached by the first parser, which could store an
    // empty list for answers it failed to read
    "
    DELETE FROM ratings_cache;
    ",
    // 5: the Diary
    "
    CREATE TABLE diary (
        id            INTEGER PRIMARY KEY,
        meta_id       TEXT NOT NULL,
        video_id      TEXT NOT NULL,
        kind          TEXT NOT NULL,
        name          TEXT NOT NULL,
        poster        TEXT,
        background    TEXT,
        season        INTEGER,
        episode       INTEGER,
        episode_title TEXT,
        watched_at    INTEGER NOT NULL,
        rating        INTEGER CHECK (rating BETWEEN 1 AND 10),
        liked         INTEGER NOT NULL DEFAULT 0,
        note          TEXT,
        rewatch       INTEGER NOT NULL DEFAULT 0,
        runtime       INTEGER,
        auto          INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX diary_by_time ON diary (watched_at DESC);
    CREATE INDEX diary_by_title ON diary (meta_id);
    CREATE INDEX diary_by_video ON diary (video_id, watched_at);
    ",
];

/// The local SQLite database. One connection behind a mutex: Marquee's
/// writes are small and infrequent, and WAL keeps reads from blocking.
pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock leaves SQLite consistent (each
        // statement is atomic), so a poisoned lock is safe to reuse.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn schema_version(&self) -> Result<u32> {
        Ok(self
            .conn()
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let current: usize = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
        tracing::info!(version = i + 1, "database migrated");
    }
    Ok(())
}

/// Milliseconds since the Unix epoch.
pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_once_and_reopens() {
        let dir = std::env::temp_dir().join(format!("marquee-db-{}", std::process::id()));
        let path = dir.join("test.db");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            Db::open(&path).unwrap().schema_version().unwrap(),
            MIGRATIONS.len() as u32
        );
        assert_eq!(
            Db::open(&path).unwrap().schema_version().unwrap(),
            MIGRATIONS.len() as u32
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
