//! The Diary: a log of what was watched and when, with the person's own
//! rating, a like and a note.
//!
//! Finishing a film or an episode (past the credits point) logs it by
//! itself; entries can also be added by hand with any date, for things
//! watched elsewhere. A title watched again gets a new entry marked as a
//! rewatch.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::Core;
use crate::db::now;
use crate::error::{Error, Result};
use crate::store::ProgressUpdate;

/// Finishing the same video again within this window (seeking back over the
/// credits, a second session that ends at the same spot) doesn't log twice.
const DEDUPE_MS: i64 = 12 * 60 * 60 * 1000;
const MAX_NOTE: usize = 2000;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiaryEntry {
    pub id: i64,
    pub meta_id: String,
    pub video_id: String,
    pub kind: String,
    pub name: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub episode_title: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub watched_at: i64,
    /// Half-stars, 1 to 10 (0.5 to 5 stars).
    pub rating: Option<u8>,
    pub liked: bool,
    pub note: Option<String>,
    pub rewatch: bool,
    /// Minutes, when the player knew the length.
    pub runtime: Option<u32>,
    /// Logged by finishing playback rather than by hand.
    pub auto: bool,
}

/// A hand-made entry, or the editable part of an existing one.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiaryInput {
    pub meta_id: String,
    /// The episode; the title itself (`meta_id`) when not an episode.
    pub video_id: Option<String>,
    pub kind: String,
    pub name: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub episode_title: Option<String>,
    /// Defaults to now.
    pub watched_at: Option<i64>,
    pub rating: Option<u8>,
    pub liked: bool,
    pub note: Option<String>,
}

/// Fields that can change on an existing entry.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiaryEdit {
    pub watched_at: Option<i64>,
    pub rating: Option<u8>,
    pub liked: bool,
    pub note: Option<String>,
    pub rewatch: bool,
}

/// Totals for a year (or all time), for the top of the Diary.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiaryStats {
    pub entries: u32,
    pub films: u32,
    pub episodes: u32,
    /// Distinct series with at least one episode logged.
    pub shows: u32,
    pub minutes: u64,
    /// Average rating in stars (0.5 to 5), over rated entries.
    pub average_rating: Option<f64>,
    pub liked: u32,
    /// Years with entries, newest first, for the year picker.
    pub years: Vec<i32>,
}

const SELECT: &str = "SELECT id, meta_id, video_id, kind, name, poster, background, season, episode,
    episode_title, watched_at, rating, liked, note, rewatch, runtime, auto FROM diary";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DiaryEntry> {
    Ok(DiaryEntry {
        id: r.get(0)?,
        meta_id: r.get(1)?,
        video_id: r.get(2)?,
        kind: r.get(3)?,
        name: r.get(4)?,
        poster: r.get(5)?,
        background: r.get(6)?,
        season: r.get(7)?,
        episode: r.get(8)?,
        episode_title: r.get(9)?,
        watched_at: r.get(10)?,
        rating: r.get(11)?,
        liked: r.get(12)?,
        note: r.get(13)?,
        rewatch: r.get(14)?,
        runtime: r.get(15)?,
        auto: r.get(16)?,
    })
}

fn check_rating(r: Option<u8>) -> Result<Option<u8>> {
    match r {
        None | Some(0) => Ok(None),
        Some(v @ 1..=10) => Ok(Some(v)),
        Some(_) => Err(Error::Invalid(
            "Ratings go from half a star to five stars.".into(),
        )),
    }
}

fn check_time(t: Option<i64>) -> Result<i64> {
    let t = t.unwrap_or_else(now);
    // Not before cinema existed, not more than a day ahead (time zones).
    if !(-2_208_988_800_000..=now() + 86_400_000).contains(&t) {
        return Err(Error::Invalid("That date isn't possible.".into()));
    }
    Ok(t)
}

fn clean_note(n: Option<String>) -> Option<String> {
    let n = n?.trim().to_owned();
    (!n.is_empty()).then(|| n.chars().take(MAX_NOTE).collect())
}

fn clean_text(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

impl Core {
    /// Logs a finished video, unless it was logged in the last few hours.
    /// Called by `save_progress` when a video first crosses the finish point.
    pub(crate) fn diary_auto_log(&self, u: &ProgressUpdate) -> Result<Option<DiaryEntry>> {
        let at = now();
        let conn = self.db().conn();
        let recent: Option<i64> = conn
            .query_row(
                "SELECT id FROM diary WHERE video_id = ?1 AND watched_at > ?2 LIMIT 1",
                params![u.video_id, at - DEDUPE_MS],
                |r| r.get(0),
            )
            .optional()?;
        if recent.is_some() {
            return Ok(None);
        }
        let seen_before: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM diary WHERE video_id = ?1)",
            [&u.video_id],
            |r| r.get(0),
        )?;
        let runtime =
            (u.duration.is_finite() && u.duration >= 60.0).then(|| (u.duration / 60.0).round() as u32);
        conn.execute(
            "INSERT INTO diary (meta_id, video_id, kind, name, poster, background, season, episode,
                                episode_title, watched_at, rewatch, runtime, auto)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1)",
            params![
                u.meta_id,
                u.video_id,
                u.kind,
                u.name,
                u.poster,
                u.background,
                u.season,
                u.episode,
                u.episode_title,
                at,
                seen_before,
                runtime
            ],
        )?;
        let id = conn.last_insert_rowid();
        Ok(conn
            .query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)
            .optional()?)
    }

    /// Log a watch by hand, for any date.
    pub fn diary_add(&self, input: DiaryInput) -> Result<DiaryEntry> {
        let meta_id = clean_text(&input.meta_id, 200);
        let name = clean_text(&input.name, 300);
        if meta_id.is_empty() || name.is_empty() {
            return Err(Error::Invalid("A diary entry needs a title.".into()));
        }
        let video_id = input
            .video_id
            .map(|v| clean_text(&v, 200))
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| meta_id.clone());
        let watched_at = check_time(input.watched_at)?;
        let rating = check_rating(input.rating)?;
        let conn = self.db().conn();
        let seen_before: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM diary WHERE video_id = ?1 AND watched_at < ?2)",
            params![video_id, watched_at],
            |r| r.get(0),
        )?;
        conn.execute(
            "INSERT INTO diary (meta_id, video_id, kind, name, poster, background, season, episode,
                                episode_title, watched_at, rating, liked, note, rewatch, auto)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 0)",
            params![
                meta_id,
                video_id,
                clean_text(&input.kind, 20),
                name,
                input.poster,
                input.background,
                input.season,
                input.episode,
                input.episode_title.map(|t| clean_text(&t, 300)),
                watched_at,
                rating,
                input.liked,
                clean_note(input.note),
                seen_before
            ],
        )?;
        let id = conn.last_insert_rowid();
        Ok(conn.query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)?)
    }

    pub fn diary_update(&self, id: i64, edit: DiaryEdit) -> Result<DiaryEntry> {
        let conn = self.db().conn();
        let current: i64 = conn
            .query_row("SELECT watched_at FROM diary WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("diary entry {id}")))?;
        let watched_at = check_time(Some(edit.watched_at.unwrap_or(current)))?;
        conn.execute(
            "UPDATE diary SET watched_at = ?2, rating = ?3, liked = ?4, note = ?5, rewatch = ?6 WHERE id = ?1",
            params![
                id,
                watched_at,
                check_rating(edit.rating)?,
                edit.liked,
                clean_note(edit.note),
                edit.rewatch
            ],
        )?;
        Ok(conn.query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)?)
    }

    pub fn diary_delete(&self, id: i64) -> Result<()> {
        self.db()
            .conn()
            .execute("DELETE FROM diary WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Entries newest first. `year` limits to one calendar year (UTC);
    /// `before` pages: pass the last entry's `watched_at`.
    pub fn diary(&self, year: Option<i32>, before: Option<i64>, limit: usize) -> Result<Vec<DiaryEntry>> {
        let (from, to) = year_range(year);
        let to = before.map_or(to, |b| b.min(to));
        let conn = self.db().conn();
        let mut stmt = conn.prepare(&format!(
            "{SELECT} WHERE watched_at >= ?1 AND watched_at < ?2 ORDER BY watched_at DESC, id DESC LIMIT ?3"
        ))?;
        Ok(stmt
            .query_map(params![from, to, limit.min(500) as i64], row)?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Every entry for one title (all its episodes), newest first.
    pub fn diary_for_title(&self, meta_id: &str) -> Result<Vec<DiaryEntry>> {
        let conn = self.db().conn();
        let mut stmt = conn.prepare(&format!(
            "{SELECT} WHERE meta_id = ?1 ORDER BY watched_at DESC, id DESC LIMIT 500"
        ))?;
        Ok(stmt.query_map([meta_id], row)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn diary_stats(&self, year: Option<i32>) -> Result<DiaryStats> {
        let (from, to) = year_range(year);
        let conn = self.db().conn();
        let mut s = conn.query_row(
            "SELECT COUNT(*),
                    SUM(kind = 'movie'),
                    SUM(kind = 'series' AND video_id != meta_id),
                    COUNT(DISTINCT CASE WHEN kind = 'series' THEN meta_id END),
                    COALESCE(SUM(runtime), 0),
                    AVG(rating) / 2.0,
                    SUM(liked)
             FROM diary WHERE watched_at >= ?1 AND watched_at < ?2",
            params![from, to],
            |r| {
                Ok(DiaryStats {
                    entries: r.get(0)?,
                    films: r.get::<_, Option<u32>>(1)?.unwrap_or(0),
                    episodes: r.get::<_, Option<u32>>(2)?.unwrap_or(0),
                    shows: r.get(3)?,
                    minutes: r.get::<_, i64>(4)?.max(0) as u64,
                    average_rating: r.get::<_, Option<f64>>(5)?.map(|a| (a * 10.0).round() / 10.0),
                    liked: r.get::<_, Option<u32>>(6)?.unwrap_or(0),
                    years: vec![],
                })
            },
        )?;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT CAST(strftime('%Y', watched_at / 1000, 'unixepoch') AS INTEGER) AS y
             FROM diary ORDER BY y DESC",
        )?;
        s.years = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(s)
    }
}

/// Millisecond bounds of a calendar year in UTC, or everything.
fn year_range(year: Option<i32>) -> (i64, i64) {
    match year {
        Some(y) if (1888..=9999).contains(&y) => {
            let start = |y: i32| -> i64 {
                // Days from 1970-01-01 to January 1 of `y` (proleptic Gregorian).
                let y = i64::from(y) - 1;
                let days = y * 365 + y / 4 - y / 100 + y / 400 - 719_162;
                days * 86_400_000
            };
            (start(y), start(y + 1))
        }
        _ => (i64::MIN, i64::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn year_bounds_are_utc_midnights() {
        assert_eq!(year_range(Some(1970)).0, 0);
        assert_eq!(year_range(Some(2026)), (1_767_225_600_000, 1_798_761_600_000));
        assert_eq!(
            year_range(Some(2024)).1 - year_range(Some(2024)).0,
            366 * 86_400_000
        );
    }

    #[test]
    fn ratings_and_notes_are_checked() {
        assert_eq!(check_rating(Some(0)).unwrap(), None);
        assert_eq!(check_rating(Some(9)).unwrap(), Some(9));
        assert!(check_rating(Some(11)).is_err());
        assert_eq!(clean_note(Some("   ".into())), None);
        assert_eq!(clean_note(Some(" ok ".into())).as_deref(), Some("ok"));
        assert!(check_time(Some(now() + 3 * 86_400_000)).is_err());
    }
}
