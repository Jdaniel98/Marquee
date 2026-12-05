//! Marquee's app core.
//!
//! [`Core`] owns the local database and the addon client. It keeps the list
//! of installed addons, remembers what you're watching, and combines
//! catalogs, details and streams from every addon that can answer.
//!
//! The UI never talks to addons directly: it asks the core, which decides
//! which addons to ask, in what order, and with what time limits.

mod aggregate;
mod db;
mod diary;
mod error;
mod library;
mod next;
mod quality;
mod ratings;
mod skip;
mod store;
mod subtitles;
mod tmdb;
mod torrents;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use addon_client::{AddonClient, ClientConfig, Meta};

pub use aggregate::{CatalogRow, StreamGroup, StreamItem};
pub use db::Db;
pub use diary::{DiaryEdit, DiaryEntry, DiaryInput, DiaryStats};
pub use error::{Error, Result};
pub use library::{Memberships, Playlist, SavedTitle, TitleRef};
pub use next::{UpNext, UpNextStream, next_video};
pub use quality::Quality;
pub use ratings::{Rating, RatingSource};
pub use skip::{Segment, SegmentKind, SegmentSource, SkipPrefs, SkipQuery, segments_from_chapters};
pub use store::{InstalledAddon, Progress, ProgressUpdate};
pub use subtitles::{SubtitlePrefs, SubtitleSource};
pub use tmdb::EpisodeArt;
pub use torrents::TorrentPrefs;

/// The app core. Cheap to clone.
#[derive(Clone)]
pub struct Core {
    inner: Arc<Inner>,
}

struct Inner {
    db: Db,
    client: AddonClient,
    /// Recently fetched details, keyed by `kind/id`, so reopening a title
    /// or looking up the next episode doesn't refetch.
    meta_cache: Mutex<HashMap<String, (Instant, Meta)>>,
    /// For metadata services other than addons (TMDB, skip databases).
    http: reqwest::Client,
    services: Services,
    tmdb_cache: tmdb::TmdbCache,
    skip_cache: skip::SkipCache,
}

/// Base URLs of the outside services the core talks to. Tests point these
/// at mock servers.
#[derive(Debug, Clone)]
pub struct Services {
    pub tmdb_api: String,
    pub theintrodb_api: String,
    pub introdb_api: String,
    pub mdblist_api: String,
}

impl Default for Services {
    fn default() -> Self {
        Self {
            tmdb_api: tmdb::DEFAULT_API.to_owned(),
            theintrodb_api: skip::THEINTRODB_API.to_owned(),
            introdb_api: skip::INTRODB_API.to_owned(),
            mdblist_api: ratings::DEFAULT_API.to_owned(),
        }
    }
}

impl Core {
    /// Open (or create) the database at `path`.
    pub fn open(path: &Path, client: ClientConfig) -> Result<Self> {
        Self::with_db(Db::open(path)?, client)
    }

    /// An in-memory core, for tests.
    pub fn in_memory(client: ClientConfig) -> Result<Self> {
        Self::with_db(Db::open_in_memory()?, client)
    }

    fn with_db(db: Db, client: ClientConfig) -> Result<Self> {
        Self::build(db, client, Services::default())
    }

    /// An in-memory core that talks to the given services, for tests.
    pub fn in_memory_with(client: ClientConfig, services: Services) -> Result<Self> {
        Self::build(Db::open_in_memory()?, client, services)
    }

    /// An in-memory core that talks to TMDB at `tmdb_api`, for tests.
    pub fn in_memory_with_tmdb(client: ClientConfig, tmdb_api: &str) -> Result<Self> {
        Self::in_memory_with(
            client,
            Services {
                tmdb_api: tmdb_api.trim_end_matches('/').to_owned(),
                ..Services::default()
            },
        )
    }

    fn build(db: Db, client: ClientConfig, services: Services) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(client.user_agent.clone())
            .connect_timeout(client.connect_timeout)
            .build()
            .map_err(|e| Error::Invalid(e.to_string()))?;
        let client = AddonClient::new(client)?;
        store::seed_defaults(&db)?;
        Ok(Self {
            inner: Arc::new(Inner {
                db,
                client,
                meta_cache: Mutex::new(HashMap::new()),
                http,
                services,
                tmdb_cache: tmdb::TmdbCache::default(),
                skip_cache: skip::SkipCache::default(),
            }),
        })
    }

    pub fn db(&self) -> &Db {
        &self.inner.db
    }

    pub fn client(&self) -> &AddonClient {
        &self.inner.client
    }
}
