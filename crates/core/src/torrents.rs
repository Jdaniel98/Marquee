//! Torrent streaming settings. The engine itself lives in `marquee-torrent`
//! and is run by the app; the core only needs to know whether torrent
//! sources should be offered.

use serde::{Deserialize, Serialize};

use crate::Core;
use crate::error::Result;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TorrentPrefs {
    /// Off until the person turns it on, having read what it means.
    pub enabled: bool,
    /// Upload to other peers while a torrent is playing.
    pub upload: bool,
    /// Cache size limit, in gigabytes.
    pub cache_gb: u32,
}

impl Default for TorrentPrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            upload: true,
            cache_gb: 10,
        }
    }
}

impl TorrentPrefs {
    pub fn cache_bytes(&self) -> u64 {
        u64::from(self.cache_gb.clamp(1, 2000)) * 1024 * 1024 * 1024
    }
}

impl Core {
    pub fn torrent_prefs(&self) -> Result<TorrentPrefs> {
        Ok(self
            .setting("torrent_prefs")?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub fn set_torrent_prefs(&self, prefs: TorrentPrefs) -> Result<()> {
        self.set_setting("torrent_prefs", &serde_json::to_string(&prefs)?)
    }
}
