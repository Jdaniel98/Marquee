//! My List and playlists.
//!
//! Saved titles keep a small copy of their display details (name, poster,
//! background) in `titles`, so the library opens instantly and offline
//! instead of asking addons for every card.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::Core;
use crate::db::now;
use crate::error::{Error, Result};

const MAX_NAME: usize = 80;
const MAX_DESCRIPTION: usize = 500;
const MAX_PLAYLISTS: i64 = 500;
const MAX_ITEMS: i64 = 2000;

/// A title as the library shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleRef {
    pub meta_id: String,
    pub kind: String,
    pub name: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub release_info: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTitle {
    #[serde(flatten)]
    pub title: TitleRef,
    pub added_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub count: i64,
    /// Up to four posters, for the cover mosaic.
    pub posters: Vec<String>,
    pub updated_at: i64,
}

/// Where a title is saved, for the toggles on its details page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memberships {
    pub in_library: bool,
    pub playlist_ids: Vec<i64>,
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("Give the playlist a name.".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(Error::Invalid(format!(
            "Playlist names can be up to {MAX_NAME} characters."
        )));
    }
    Ok(name.to_owned())
}

fn clean_description(d: Option<&str>) -> Result<Option<String>> {
    let d = d.map(str::trim).filter(|d| !d.is_empty());
    if d.is_some_and(|d| d.chars().count() > MAX_DESCRIPTION) {
        return Err(Error::Invalid(format!(
            "Descriptions can be up to {MAX_DESCRIPTION} characters."
        )));
    }
    Ok(d.map(str::to_owned))
}

fn check_title(t: &TitleRef) -> Result<()> {
    if t.meta_id.trim().is_empty() || t.meta_id.len() > 200 || t.name.trim().is_empty() {
        return Err(Error::Invalid("This title is missing an id or name.".into()));
    }
    Ok(())
}

fn upsert_title(conn: &rusqlite::Connection, t: &TitleRef) -> Result<()> {
    conn.execute(
        "INSERT INTO titles (meta_id, kind, name, poster, background, release_info, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(meta_id) DO UPDATE SET
            kind = excluded.kind, name = excluded.name, poster = excluded.poster,
            background = excluded.background, release_info = excluded.release_info,
            updated_at = excluded.updated_at",
        params![
            t.meta_id,
            t.kind,
            t.name,
            t.poster,
            t.background,
            t.release_info,
            now()
        ],
    )?;
    Ok(())
}

fn row_to_saved(r: &rusqlite::Row<'_>) -> rusqlite::Result<SavedTitle> {
    Ok(SavedTitle {
        title: TitleRef {
            meta_id: r.get(0)?,
            kind: r.get(1)?,
            name: r.get(2)?,
            poster: r.get(3)?,
            background: r.get(4)?,
            release_info: r.get(5)?,
        },
        added_at: r.get(6)?,
    })
}

impl Core {
    // ---------- My List ----------

    pub fn library_add(&self, t: &TitleRef) -> Result<()> {
        check_title(t)?;
        let mut conn = self.db().conn();
        let tx = conn.transaction()?;
        upsert_title(&tx, t)?;
        tx.execute(
            "INSERT OR IGNORE INTO library (meta_id, added_at) VALUES (?1, ?2)",
            params![t.meta_id, now()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn library_remove(&self, meta_id: &str) -> Result<()> {
        self.db()
            .conn()
            .execute("DELETE FROM library WHERE meta_id = ?1", [meta_id])?;
        Ok(())
    }

    /// My List, most recently added first.
    pub fn library(&self) -> Result<Vec<SavedTitle>> {
        let conn = self.db().conn();
        let mut stmt = conn.prepare(
            "SELECT t.meta_id, t.kind, t.name, t.poster, t.background, t.release_info, l.added_at
             FROM library l JOIN titles t USING (meta_id)
             ORDER BY l.added_at DESC, l.rowid DESC",
        )?;
        Ok(stmt
            .query_map([], row_to_saved)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn memberships(&self, meta_id: &str) -> Result<Memberships> {
        let conn = self.db().conn();
        let in_library = conn
            .query_row("SELECT 1 FROM library WHERE meta_id = ?1", [meta_id], |_| Ok(()))
            .optional()?
            .is_some();
        let mut stmt = conn.prepare("SELECT playlist_id FROM playlist_items WHERE meta_id = ?1")?;
        let playlist_ids = stmt
            .query_map([meta_id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Memberships {
            in_library,
            playlist_ids,
        })
    }

    // ---------- Playlists ----------

    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let conn = self.db().conn();
        let mut stmt = conn.prepare(
            "SELECT p.id, p.name, p.description, p.updated_at,
                    (SELECT COUNT(*) FROM playlist_items i WHERE i.playlist_id = p.id)
             FROM playlists p ORDER BY p.updated_at DESC, p.id DESC",
        )?;
        let mut lists: Vec<Playlist> = stmt
            .query_map([], |r| {
                Ok(Playlist {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    updated_at: r.get(3)?,
                    count: r.get(4)?,
                    posters: vec![],
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut covers = conn.prepare(
            "SELECT t.poster FROM playlist_items i JOIN titles t USING (meta_id)
             WHERE i.playlist_id = ?1 AND t.poster IS NOT NULL
             ORDER BY i.position LIMIT 4",
        )?;
        for list in &mut lists {
            list.posters = covers
                .query_map([list.id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(lists)
    }

    pub fn playlist(&self, id: i64) -> Result<Playlist> {
        self.playlists()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| Error::NotFound(format!("playlist {id}")))
    }

    pub fn playlist_create(&self, name: &str, description: Option<&str>) -> Result<Playlist> {
        let (name, description) = (clean_name(name)?, clean_description(description)?);
        let id = {
            let conn = self.db().conn();
            let count: i64 = conn.query_row("SELECT COUNT(*) FROM playlists", [], |r| r.get(0))?;
            if count >= MAX_PLAYLISTS {
                return Err(Error::Invalid(format!(
                    "You can have up to {MAX_PLAYLISTS} playlists."
                )));
            }
            let t = now();
            conn.execute(
                "INSERT INTO playlists (name, description, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
                params![name, description, t],
            )?;
            conn.last_insert_rowid()
        };
        self.playlist(id)
    }

    pub fn playlist_update(&self, id: i64, name: &str, description: Option<&str>) -> Result<()> {
        let (name, description) = (clean_name(name)?, clean_description(description)?);
        let n = self.db().conn().execute(
            "UPDATE playlists SET name = ?2, description = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, name, description, now()],
        )?;
        if n == 0 {
            Err(Error::NotFound(format!("playlist {id}")))
        } else {
            Ok(())
        }
    }

    pub fn playlist_delete(&self, id: i64) -> Result<()> {
        let n = self
            .db()
            .conn()
            .execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        if n == 0 {
            Err(Error::NotFound(format!("playlist {id}")))
        } else {
            Ok(())
        }
    }

    /// Items in the playlist's own order.
    pub fn playlist_items(&self, id: i64) -> Result<Vec<SavedTitle>> {
        let conn = self.db().conn();
        let mut stmt = conn.prepare(
            "SELECT t.meta_id, t.kind, t.name, t.poster, t.background, t.release_info, i.added_at
             FROM playlist_items i JOIN titles t USING (meta_id)
             WHERE i.playlist_id = ?1 ORDER BY i.position, i.added_at",
        )?;
        Ok(stmt
            .query_map([id], row_to_saved)?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Add a title to the end of a playlist. Adding it again does nothing.
    pub fn playlist_add(&self, id: i64, t: &TitleRef) -> Result<()> {
        check_title(t)?;
        let mut conn = self.db().conn();
        let tx = conn.transaction()?;
        let exists = tx
            .query_row("SELECT 1 FROM playlists WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists {
            return Err(Error::NotFound(format!("playlist {id}")));
        }
        let (count, next): (i64, i64) = tx.query_row(
            "SELECT COUNT(*), COALESCE(MAX(position) + 1, 0) FROM playlist_items WHERE playlist_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if count >= MAX_ITEMS {
            return Err(Error::Invalid(format!(
                "A playlist can hold up to {MAX_ITEMS} titles."
            )));
        }
        upsert_title(&tx, t)?;
        let added = tx.execute(
            "INSERT OR IGNORE INTO playlist_items (playlist_id, meta_id, position, added_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![id, t.meta_id, next, now()],
        )?;
        if added > 0 {
            tx.execute(
                "UPDATE playlists SET updated_at = ?2 WHERE id = ?1",
                params![id, now()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn playlist_remove(&self, id: i64, meta_id: &str) -> Result<()> {
        let conn = self.db().conn();
        let n = conn.execute(
            "DELETE FROM playlist_items WHERE playlist_id = ?1 AND meta_id = ?2",
            params![id, meta_id],
        )?;
        if n > 0 {
            conn.execute(
                "UPDATE playlists SET updated_at = ?2 WHERE id = ?1",
                params![id, now()],
            )?;
        }
        Ok(())
    }

    /// Set the playlist's order. Titles not listed keep their relative
    /// order after the listed ones.
    pub fn playlist_reorder(&self, id: i64, meta_ids: &[String]) -> Result<()> {
        let mut conn = self.db().conn();
        let tx = conn.transaction()?;
        let existing: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT meta_id FROM playlist_items WHERE playlist_id = ?1 ORDER BY position, added_at",
            )?;
            stmt.query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        let ordered = meta_ids
            .iter()
            .filter(|m| existing.contains(m))
            .chain(existing.iter().filter(|m| !meta_ids.contains(m)));
        for (i, m) in ordered.enumerate() {
            tx.execute(
                "UPDATE playlist_items SET position = ?3 WHERE playlist_id = ?1 AND meta_id = ?2",
                params![id, m, i as i64],
            )?;
        }
        tx.execute(
            "UPDATE playlists SET updated_at = ?2 WHERE id = ?1",
            params![id, now()],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use addon_client::ClientConfig;

    fn core() -> Core {
        Core::in_memory(ClientConfig::default()).unwrap()
    }

    fn title(id: &str) -> TitleRef {
        TitleRef {
            meta_id: id.into(),
            kind: "movie".into(),
            name: format!("Title {id}"),
            poster: Some(format!("https://img.test/{id}.jpg")),
            background: None,
            release_info: Some("2024".into()),
        }
    }

    #[test]
    fn my_list_add_remove_and_membership() {
        let c = core();
        c.library_add(&title("tt1")).unwrap();
        c.library_add(&title("tt2")).unwrap();
        c.library_add(&title("tt1")).unwrap(); // again: no duplicate
        let list = c.library().unwrap();
        assert_eq!(
            list.iter().map(|s| s.title.meta_id.as_str()).collect::<Vec<_>>(),
            vec!["tt2", "tt1"]
        );
        assert!(c.memberships("tt1").unwrap().in_library);
        c.library_remove("tt1").unwrap();
        assert!(!c.memberships("tt1").unwrap().in_library);
        assert!(
            c.library_add(&TitleRef {
                name: " ".into(),
                ..title("x")
            })
            .is_err()
        );
    }

    #[test]
    fn playlists_round_trip() {
        let c = core();
        let p = c
            .playlist_create("  Sunday noir ", Some("Rainy day picks"))
            .unwrap();
        assert_eq!(p.name, "Sunday noir");
        for id in ["a", "b", "c"] {
            c.playlist_add(p.id, &title(id)).unwrap();
        }
        c.playlist_add(p.id, &title("a")).unwrap(); // duplicate ignored
        let ids = |c: &Core| -> Vec<String> {
            c.playlist_items(p.id)
                .unwrap()
                .into_iter()
                .map(|s| s.title.meta_id)
                .collect()
        };
        assert_eq!(ids(&c), vec!["a", "b", "c"]);

        c.playlist_reorder(p.id, &["c".into(), "a".into()]).unwrap();
        assert_eq!(ids(&c), vec!["c", "a", "b"]);

        c.playlist_remove(p.id, "a").unwrap();
        assert_eq!(ids(&c), vec!["c", "b"]);

        let listed = c.playlists().unwrap();
        assert_eq!(listed[0].count, 2);
        assert_eq!(listed[0].posters.len(), 2);
        assert_eq!(c.memberships("c").unwrap().playlist_ids, vec![p.id]);

        c.playlist_update(p.id, "Noir", None).unwrap();
        assert_eq!(c.playlist(p.id).unwrap().name, "Noir");
        assert!(c.playlist_update(p.id, "", None).is_err());

        c.playlist_delete(p.id).unwrap();
        assert!(c.playlists().unwrap().is_empty());
        assert!(
            c.memberships("c").unwrap().playlist_ids.is_empty(),
            "items go with the playlist"
        );
        assert!(c.playlist_add(p.id, &title("z")).is_err());
    }

    #[test]
    fn validates_names() {
        let c = core();
        assert!(c.playlist_create("", None).is_err());
        assert!(c.playlist_create(&"x".repeat(81), None).is_err());
        assert!(c.playlist_create("ok", Some(&"d".repeat(501))).is_err());
    }
}
