//! Installed addons, watch progress and settings.

use addon_client::{AddonUrl, Manifest};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::Core;
use crate::db::{Db, now};
use crate::error::{Error, Result};

/// Cinemeta's manifest, so a fresh install has catalogs and details before
/// it has ever been online. Refreshed from the network by
/// [`Core::refresh_manifests`].
const CINEMETA_MANIFEST: &str = r#"{
  "id": "com.linvo.cinemeta",
  "version": "3.0.0",
  "name": "Cinemeta",
  "description": "Catalogs and details for movies and series",
  "types": ["movie", "series"],
  "idPrefixes": ["tt"],
  "resources": ["catalog", "meta"],
  "catalogs": [
    {"type": "movie", "id": "top", "name": "Popular",
     "extra": [{"name": "genre"}, {"name": "search"}, {"name": "skip"}]},
    {"type": "series", "id": "top", "name": "Popular",
     "extra": [{"name": "genre"}, {"name": "search"}, {"name": "skip"}]},
    {"type": "movie", "id": "imdbRating", "name": "Featured",
     "extra": [{"name": "genre"}, {"name": "skip"}]},
    {"type": "series", "id": "imdbRating", "name": "Featured",
     "extra": [{"name": "genre"}, {"name": "skip"}]}
  ]
}"#;

/// Display strings from addons are clipped so a hostile manifest can't
/// flood the UI.
const MAX_LABEL: usize = 80;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledAddon {
    /// Base URL, without `/manifest.json`. The addon's identity in Marquee.
    pub url: String,
    pub manifest: Manifest,
    pub enabled: bool,
    pub position: i64,
}

impl InstalledAddon {
    pub fn addon_url(&self) -> Result<AddonUrl> {
        // Stored URLs were validated on install; private hosts may have
        // been allowed then, so don't re-apply the stricter default here.
        Ok(AddonUrl::parse_with(&self.url, true)?)
    }

    pub fn name(&self) -> &str {
        &self.manifest.name
    }
}

pub(crate) fn seed_defaults(db: &Db) -> Result<()> {
    let conn = db.conn();
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM addons", [], |r| r.get(0))?;
    let seeded: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = 'seeded'", [], |r| {
            r.get(0)
        })
        .optional()?;
    if count == 0 && seeded.is_none() {
        conn.execute(
            "INSERT INTO addons (url, manifest, position, enabled, installed_at) VALUES (?1, ?2, 0, 1, ?3)",
            params![addon_client::CINEMETA_URL, CINEMETA_MANIFEST, now()],
        )?;
    }
    // Remember seeding so removing Cinemeta on purpose sticks.
    conn.execute(
        "INSERT OR IGNORE INTO settings (key, value) VALUES ('seeded', '1')",
        [],
    )?;
    Ok(())
}

fn clip(s: &mut String) {
    if s.chars().count() > MAX_LABEL {
        *s = s.chars().take(MAX_LABEL - 1).collect::<String>() + "…";
    }
}

fn validate(mut m: Manifest) -> Result<Manifest> {
    if m.id.trim().is_empty() || m.name.trim().is_empty() {
        return Err(Error::Invalid("This addon's manifest has no id or name.".into()));
    }
    if m.resources.is_empty() && m.catalogs.is_empty() {
        return Err(Error::Invalid(
            "This addon doesn't provide anything Marquee can use.".into(),
        ));
    }
    if m.behavior_hints.configuration_required {
        return Err(Error::Invalid(
            "This addon needs to be configured first. Open its configure page, then install the link it gives you."
                .into(),
        ));
    }
    clip(&mut m.name);
    if let Some(d) = m.description.as_mut()
        && d.chars().count() > 300
    {
        *d = d.chars().take(299).collect::<String>() + "…";
    }
    for c in &mut m.catalogs {
        if let Some(n) = c.name.as_mut() {
            clip(n);
        }
    }
    Ok(m)
}

impl Core {
    pub fn addons(&self) -> Result<Vec<InstalledAddon>> {
        let conn = self.db().conn();
        let mut stmt = conn
            .prepare("SELECT url, manifest, enabled, position FROM addons ORDER BY position, installed_at")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        rows.map(|row| {
            let (url, manifest, enabled, position) = row?;
            Ok(InstalledAddon {
                url,
                manifest: serde_json::from_str(&manifest)?,
                enabled,
                position,
            })
        })
        .collect()
    }

    pub fn enabled_addons(&self) -> Result<Vec<InstalledAddon>> {
        Ok(self.addons()?.into_iter().filter(|a| a.enabled).collect())
    }

    /// Install from any URL shape people paste (`stremio://…`, a base URL
    /// or `…/manifest.json`). Reinstalling refreshes the manifest and keeps
    /// the addon's position.
    pub async fn install_addon(&self, input: &str) -> Result<InstalledAddon> {
        let url = self.client().parse_url(input)?;
        let manifest = validate(self.client().fetch_manifest(&url).await?)?;
        let json = serde_json::to_string(&manifest)?;
        let base = url.base();
        {
            let conn = self.db().conn();
            let next: i64 = conn.query_row("SELECT COALESCE(MAX(position) + 1, 0) FROM addons", [], |r| {
                r.get(0)
            })?;
            conn.execute(
                "INSERT INTO addons (url, manifest, position, enabled, installed_at) VALUES (?1, ?2, ?3, 1, ?4)
                 ON CONFLICT(url) DO UPDATE SET manifest = excluded.manifest",
                params![base, json, next, now()],
            )?;
        }
        self.addons()?
            .into_iter()
            .find(|a| a.url == base)
            .ok_or_else(|| Error::NotFound(base))
    }

    pub fn remove_addon(&self, url: &str) -> Result<()> {
        let n = self
            .db()
            .conn()
            .execute("DELETE FROM addons WHERE url = ?1", [url])?;
        if n == 0 {
            Err(Error::NotFound(url.into()))
        } else {
            Ok(())
        }
    }

    pub fn set_addon_enabled(&self, url: &str, enabled: bool) -> Result<()> {
        let n = self.db().conn().execute(
            "UPDATE addons SET enabled = ?2 WHERE url = ?1",
            params![url, enabled],
        )?;
        if n == 0 {
            Err(Error::NotFound(url.into()))
        } else {
            Ok(())
        }
    }

    /// Set the order addons are asked in. URLs not listed keep their
    /// relative order after the listed ones.
    pub fn reorder_addons(&self, urls: &[String]) -> Result<()> {
        let mut conn = self.db().conn();
        let tx = conn.transaction()?;
        let existing: Vec<String> = {
            let mut stmt = tx.prepare("SELECT url FROM addons ORDER BY position, installed_at")?;
            stmt.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        let ordered = urls
            .iter()
            .filter(|u| existing.contains(u))
            .chain(existing.iter().filter(|u| !urls.contains(u)));
        for (i, url) in ordered.enumerate() {
            tx.execute(
                "UPDATE addons SET position = ?2 WHERE url = ?1",
                params![url, i as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Re-fetch every installed manifest. Failures are logged and skipped,
    /// so being offline leaves the stored manifests in place.
    pub async fn refresh_manifests(&self) -> Result<usize> {
        let mut updated = 0;
        for addon in self.addons()? {
            let Ok(url) = addon.addon_url() else { continue };
            match self
                .client()
                .fetch_manifest(&url)
                .await
                .map_err(Error::from)
                .and_then(validate)
            {
                Ok(m) => {
                    self.db().conn().execute(
                        "UPDATE addons SET manifest = ?2 WHERE url = ?1",
                        params![addon.url, serde_json::to_string(&m)?],
                    )?;
                    updated += 1;
                }
                Err(e) => tracing::info!(addon = %addon.url, error = %e, "manifest refresh skipped"),
            }
        }
        Ok(updated)
    }
}

/// Where someone got to in a video.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub video_id: String,
    pub meta_id: String,
    pub kind: String,
    pub name: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub position: f64,
    pub duration: f64,
    pub finished: bool,
    pub updated_at: i64,
}

/// What the player reports while something plays.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressUpdate {
    pub video_id: String,
    pub meta_id: String,
    pub kind: String,
    pub name: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub position: f64,
    pub duration: f64,
    /// For the Diary; not kept with progress.
    #[serde(default)]
    pub episode_title: Option<String>,
}

/// Past this share of the runtime, a video counts as watched (credits).
const FINISHED_AT: f64 = 0.92;
/// Less than this, and a video doesn't show in Continue Watching.
const MIN_RESUME_SECS: f64 = 30.0;

impl Core {
    /// Saves where playback is. The first time a video passes the finish
    /// point, it's logged to the Diary, and the new entry is returned.
    pub fn save_progress(&self, u: &ProgressUpdate) -> Result<Option<crate::DiaryEntry>> {
        if !(u.position.is_finite() && u.duration.is_finite()) || u.position < 0.0 || u.duration <= 0.0 {
            return Err(Error::Invalid(
                "position and duration must be positive numbers".into(),
            ));
        }
        let finished = u.position / u.duration >= FINISHED_AT;
        let was_finished: bool = self
            .db()
            .conn()
            .query_row(
                "SELECT finished FROM progress WHERE video_id = ?1",
                [&u.video_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        self.db().conn().execute(
            "INSERT INTO progress (video_id, meta_id, kind, name, poster, background, season, episode,
                                   position, duration, finished, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(video_id) DO UPDATE SET
                meta_id = excluded.meta_id, kind = excluded.kind, name = excluded.name,
                poster = excluded.poster, background = excluded.background,
                season = excluded.season, episode = excluded.episode,
                position = excluded.position, duration = excluded.duration,
                finished = excluded.finished, updated_at = excluded.updated_at, dismissed = 0",
            params![
                u.video_id,
                u.meta_id,
                u.kind,
                u.name,
                u.poster,
                u.background,
                u.season,
                u.episode,
                u.position,
                u.duration,
                finished,
                now()
            ],
        )?;
        if finished && !was_finished {
            return self.diary_auto_log(u);
        }
        Ok(None)
    }

    pub fn progress(&self, video_id: &str) -> Result<Option<Progress>> {
        let conn = self.db().conn();
        Ok(conn
            .query_row(
                &format!("{SELECT_PROGRESS} WHERE video_id = ?1"),
                [video_id],
                row_to_progress,
            )
            .optional()?)
    }

    /// All progress for one title, newest first (episodes of a series).
    pub fn progress_for_meta(&self, meta_id: &str) -> Result<Vec<Progress>> {
        let conn = self.db().conn();
        let mut stmt = conn.prepare(&format!(
            "{SELECT_PROGRESS} WHERE meta_id = ?1 ORDER BY updated_at DESC"
        ))?;
        Ok(stmt
            .query_map([meta_id], row_to_progress)?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// The latest unfinished video of each title, most recent first.
    pub fn continue_watching(&self, limit: usize) -> Result<Vec<Progress>> {
        let conn = self.db().conn();
        let mut stmt = conn.prepare(&format!(
            "{SELECT_PROGRESS} p
             WHERE finished = 0 AND dismissed = 0 AND position >= ?1
               AND p.rowid = (SELECT q.rowid FROM progress q WHERE q.meta_id = p.meta_id
                              ORDER BY q.updated_at DESC, q.rowid DESC LIMIT 1)
             ORDER BY updated_at DESC, rowid DESC
             LIMIT ?2"
        ))?;
        Ok(stmt
            .query_map(params![MIN_RESUME_SECS, limit as i64], row_to_progress)?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Hide a title from Continue Watching. Its progress is kept, so
    /// playing it again resumes and brings it back.
    pub fn dismiss_continue(&self, meta_id: &str) -> Result<()> {
        self.db()
            .conn()
            .execute("UPDATE progress SET dismissed = 1 WHERE meta_id = ?1", [meta_id])?;
        Ok(())
    }

    pub fn clear_progress(&self, meta_id: &str) -> Result<()> {
        self.db()
            .conn()
            .execute("DELETE FROM progress WHERE meta_id = ?1", [meta_id])?;
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .conn()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.db().conn().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

const SELECT_PROGRESS: &str = "SELECT video_id, meta_id, kind, name, poster, background, season, episode,
                                      position, duration, finished, updated_at FROM progress";

fn row_to_progress(r: &rusqlite::Row<'_>) -> rusqlite::Result<Progress> {
    Ok(Progress {
        video_id: r.get(0)?,
        meta_id: r.get(1)?,
        kind: r.get(2)?,
        name: r.get(3)?,
        poster: r.get(4)?,
        background: r.get(5)?,
        season: r.get(6)?,
        episode: r.get(7)?,
        position: r.get(8)?,
        duration: r.get(9)?,
        finished: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use addon_client::ClientConfig;

    fn core() -> Core {
        Core::in_memory(ClientConfig::default()).unwrap()
    }

    fn update(video: &str, meta: &str, pos: f64) -> ProgressUpdate {
        ProgressUpdate {
            episode_title: None,
            video_id: video.into(),
            meta_id: meta.into(),
            kind: "series".into(),
            name: "Show".into(),
            poster: None,
            background: None,
            season: Some(1),
            episode: Some(1),
            position: pos,
            duration: 3000.0,
        }
    }

    #[test]
    fn fresh_install_has_cinemeta() {
        let addons = core().addons().unwrap();
        assert_eq!(addons.len(), 1);
        assert_eq!(addons[0].name(), "Cinemeta");
        assert!(addons[0].manifest.supports("meta", "movie", "tt0111161"));
    }

    #[test]
    fn removing_cinemeta_sticks() {
        let c = core();
        c.remove_addon(addon_client::CINEMETA_URL).unwrap();
        seed_defaults(c.db()).unwrap();
        assert!(c.addons().unwrap().is_empty());
    }

    #[test]
    fn continue_watching_shows_latest_unfinished_per_title() {
        let c = core();
        c.save_progress(&update("a:1:1", "a", 600.0)).unwrap();
        c.save_progress(&update("a:1:2", "a", 900.0)).unwrap();
        c.save_progress(&update("b:1:1", "b", 10.0)).unwrap(); // too short to resume
        c.save_progress(&update("c:1:1", "c", 2900.0)).unwrap(); // finished
        let cw = c.continue_watching(10).unwrap();
        assert_eq!(
            cw.iter().map(|p| p.video_id.as_str()).collect::<Vec<_>>(),
            vec!["a:1:2"]
        );
        assert!(c.progress("c:1:1").unwrap().unwrap().finished);
        assert_eq!(c.progress_for_meta("a").unwrap().len(), 2);

        // Hiding a title keeps its progress; watching again brings it back.
        c.dismiss_continue("a").unwrap();
        assert!(c.continue_watching(10).unwrap().is_empty());
        assert!(c.progress("a:1:2").unwrap().is_some());
        c.save_progress(&update("a:1:2", "a", 950.0)).unwrap();
        assert_eq!(c.continue_watching(10).unwrap().len(), 1);
    }

    #[test]
    fn rejects_nonsense_progress() {
        let c = core();
        assert!(c.save_progress(&update("x", "x", f64::NAN)).is_err());
        let mut u = update("x", "x", 10.0);
        u.duration = 0.0;
        assert!(c.save_progress(&u).is_err());
    }

    #[test]
    fn validates_and_clips_manifests() {
        let long = "x".repeat(500);
        let m: Manifest = serde_json::from_str(&format!(
            r#"{{"id":"a","version":"1","name":"{long}","resources":["stream"],"types":["movie"]}}"#
        ))
        .unwrap();
        assert_eq!(validate(m).unwrap().name.chars().count(), MAX_LABEL);
        let empty: Manifest = serde_json::from_str(r#"{"id":"a","version":"1","name":"A"}"#).unwrap();
        assert!(validate(empty).is_err());
    }

    #[test]
    fn settings_round_trip() {
        let c = core();
        assert_eq!(c.setting("k").unwrap(), None);
        c.set_setting("k", "v").unwrap();
        c.set_setting("k", "w").unwrap();
        assert_eq!(c.setting("k").unwrap().as_deref(), Some("w"));
    }
}
