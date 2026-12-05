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
mod error;
mod quality;
mod store;

use std::path::Path;
use std::sync::Arc;

use addon_client::{AddonClient, ClientConfig};

pub use aggregate::{CatalogRow, StreamGroup, StreamItem};
pub use db::Db;
pub use error::{Error, Result};
pub use quality::Quality;
pub use store::{InstalledAddon, Progress, ProgressUpdate};

/// The app core. Cheap to clone.
#[derive(Clone)]
pub struct Core {
    inner: Arc<Inner>,
}

struct Inner {
    db: Db,
    client: AddonClient,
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
        let client = AddonClient::new(client)?;
        store::seed_defaults(&db)?;
        Ok(Self {
            inner: Arc::new(Inner { db, client }),
        })
    }

    pub fn db(&self) -> &Db {
        &self.inner.db
    }

    pub fn client(&self) -> &AddonClient {
        &self.inner.client
    }
}
