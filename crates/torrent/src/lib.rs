//! Torrent streaming for Marquee.
//!
//! [`Engine`] wraps a librqbit session. [`Engine::open`] resolves a torrent
//! (from its info hash, through DHT and trackers), picks the file to play,
//! downloads only that file, and returns a `http://127.0.0.1:…` URL the
//! player can open. librqbit fetches pieces in order around whatever the
//! player is reading, so playback starts once the first pieces arrive and
//! seeking jumps the download to the new spot.
//!
//! Files go to a cache folder, one sub-folder per torrent, kept under a size
//! limit by removing the least recently used. Uploading while watching is
//! on unless turned off when the engine starts.

mod pick;
mod server;

use std::collections::HashSet;
use std::net::{Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ListenerOptions, ManagedTorrent, Session,
    SessionOptions,
};
use serde::Serialize;

pub use pick::{Candidate, Want, is_video, normalise_info_hash, pick, trackers};
use server::{Target, Targets};

/// How long to look for the torrent's file list before giving up. Without
/// peers or seeds, a magnet never resolves.
const METADATA_TIMEOUT: Duration = Duration::from_secs(60);
const DEFAULT_CACHE_LIMIT: u64 = 10 * 1024 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("that isn't a valid torrent (bad info hash)")]
    BadHash,
    #[error("couldn't find any peers for this torrent. It may have no seeders right now.")]
    NoPeers,
    #[error("this torrent has no video file to play")]
    NoVideo,
    #[error("torrent engine: {0}")]
    Engine(String),
    #[error("torrent engine couldn't start: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

fn engine_err(e: impl std::fmt::Display) -> Error {
    Error::Engine(format!("{e:#}"))
}

#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub cache_dir: PathBuf,
    /// Upload to other peers while a torrent is open.
    pub upload: bool,
    /// Total size of downloaded files to keep, in bytes.
    pub cache_limit: u64,
}

impl EngineOptions {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            upload: true,
            cache_limit: DEFAULT_CACHE_LIMIT,
        }
    }
}

/// A torrent stream to open, as an addon describes it.
#[derive(Debug, Clone, Default)]
pub struct Request {
    pub info_hash: String,
    pub file_idx: Option<usize>,
    /// `behaviorHints.filename`, when the addon gives one.
    pub file_name: Option<String>,
    /// The addon's `sources` (`tracker:…`, `dht:…`).
    pub sources: Vec<String>,
    /// For picking an episode out of a season pack.
    pub season: Option<u32>,
    pub episode: Option<u32>,
    /// Peers to try straight away, besides those DHT and trackers find.
    pub peers: Vec<SocketAddr>,
}

/// An opened torrent file, ready to play.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    /// Where the player reads it, on 127.0.0.1.
    pub url: String,
    pub info_hash: String,
    pub file_name: String,
    pub file_len: u64,
    /// The stream's token, for sharing it on the home network.
    #[serde(skip)]
    pub token: String,
}

/// Live numbers for one open torrent.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub peers: u32,
    pub seeders: u32,
    /// Bytes per second.
    pub download_speed: u64,
    pub upload_speed: u64,
    /// Bytes of the chosen file on disk and checked.
    pub downloaded: u64,
    pub file_len: u64,
    pub uploaded: u64,
    pub finished: bool,
    pub state: String,
}

struct Opening {
    torrent: Arc<ManagedTorrent>,
    file_id: usize,
    file_len: u64,
}

pub struct Engine {
    session: Arc<Session>,
    addr: SocketAddr,
    /// Home-network listener, started the first time a stream is shared.
    lan_addr: tokio::sync::Mutex<Option<SocketAddr>>,
    targets: Targets,
    /// Open torrents: info hash → (torrent, chosen file, file length).
    open: Mutex<std::collections::HashMap<String, Opening>>,
    opts: EngineOptions,
}

impl Engine {
    pub async fn start(opts: EngineOptions) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&opts.cache_dir)?;
        // Dual-stack first; machines without IPv6 get IPv4 only.
        let session =
            match Session::new_with_opts(opts.cache_dir.clone(), session_options(&opts, false)).await {
                Ok(s) => s,
                Err(e) => {
                    tracing::info!(error = %e, "dual-stack sockets unavailable, using IPv4 only");
                    Session::new_with_opts(opts.cache_dir.clone(), session_options(&opts, true))
                        .await
                        .map_err(engine_err)?
                }
            };
        let targets: Targets = Arc::default();
        let addr = server::start(targets.clone()).await?;
        tracing::info!(%addr, upload = opts.upload, "torrent engine ready");
        let engine = Arc::new(Self {
            session,
            addr,
            lan_addr: tokio::sync::Mutex::new(None),
            targets,
            open: Mutex::default(),
            opts,
        });
        engine.enforce_cache_limit();
        Ok(engine)
    }

    pub fn options(&self) -> &EngineOptions {
        &self.opts
    }

    /// Resolve the torrent, pick the file and start downloading it. Returns
    /// the URL to play. Opening the same torrent again reuses it.
    pub async fn open(&self, req: &Request) -> Result<Opened> {
        let info_hash = normalise_info_hash(&req.info_hash).ok_or(Error::BadHash)?;
        let want = Want {
            file_idx: req.file_idx,
            file_name: req.file_name.as_deref(),
            season: req.season,
            episode: req.episode,
        };
        let opening = match self.session.get(librqbit::api::TorrentIdOrHash::Hash(
            info_hash.parse().map_err(|_| Error::BadHash)?,
        )) {
            Some(t) => self.reuse(t, &want).await?,
            None => self.add(&info_hash, req, &want).await?,
        };
        let path = opening
            .torrent
            .with_metadata(|m| {
                m.file_infos[opening.file_id]
                    .relative_filename
                    .to_string_lossy()
                    .into_owned()
            })
            .map_err(engine_err)?;
        let token = uuid::Uuid::new_v4().simple().to_string();
        let name = path.rsplit(['/', '\\']).next().unwrap_or("video").to_owned();
        let url_name: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
        self.targets.lock().unwrap_or_else(|e| e.into_inner()).insert(
            token.clone(),
            Target {
                torrent: opening.torrent.clone(),
                file_id: opening.file_id,
                mime: pick::mime(&name),
                info_hash: info_hash.clone(),
                lan: false,
            },
        );
        let opened = Opened {
            url: format!("http://{}/s/{token}/{url_name}", self.addr),
            info_hash: info_hash.clone(),
            file_name: name,
            file_len: opening.file_len,
            token,
        };
        self.open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(info_hash, opening);
        Ok(opened)
    }

    /// Make an opened stream reachable from the home network, for a TV to
    /// fetch over AirPlay. Same token; other streams stay local-only.
    pub async fn share_on_lan(&self, opened: &Opened) -> Result<String> {
        let addr = {
            let mut slot = self.lan_addr.lock().await;
            match *slot {
                Some(a) => a,
                None => {
                    let ip = lan_ip().ok_or_else(|| Error::Engine("no home network address".into()))?;
                    let a = server::start_lan(self.targets.clone(), ip).await?;
                    tracing::info!(%a, "sharing torrent streams on the home network for AirPlay");
                    *slot = Some(a);
                    a
                }
            }
        };
        let mut targets = self.targets.lock().unwrap_or_else(|e| e.into_inner());
        let t = targets
            .get_mut(&opened.token)
            .ok_or_else(|| Error::Engine("that stream is closed".into()))?;
        t.lan = true;
        let local = format!("http://{}/", self.addr);
        Ok(opened.url.replacen(&local, &format!("http://{addr}/"), 1))
    }

    fn candidates(t: &ManagedTorrent) -> Result<Vec<Candidate>> {
        t.with_metadata(|m| {
            m.file_infos
                .iter()
                .enumerate()
                .map(|(index, f)| Candidate {
                    index,
                    path: f.relative_filename.to_string_lossy().replace('\\', "/"),
                    len: f.len,
                    padding: f.attrs.padding,
                })
                .collect()
        })
        .map_err(engine_err)
    }

    async fn reuse(&self, t: Arc<ManagedTorrent>, want: &Want<'_>) -> Result<Opening> {
        let files = Self::candidates(&t)?;
        let file_id = pick(&files, want).ok_or(Error::NoVideo)?;
        let mut only: HashSet<usize> = t.only_files().unwrap_or_default().into_iter().collect();
        if only.insert(file_id) {
            self.session
                .update_only_files(&t, &only)
                .await
                .map_err(engine_err)?;
        }
        if t.with_state(|s| matches!(s, librqbit::ManagedTorrentState::Paused(_))) {
            self.session.unpause(&t).await.map_err(engine_err)?;
        }
        Ok(Opening {
            file_len: files[file_id].len,
            torrent: t,
            file_id,
        })
    }

    async fn add(&self, info_hash: &str, req: &Request, want: &Want<'_>) -> Result<Opening> {
        let magnet = pick::magnet(info_hash, &trackers(&req.sources));
        // First fetch only the file list, so nothing but the chosen file is
        // ever downloaded.
        let listed = tokio::time::timeout(
            METADATA_TIMEOUT,
            self.session.add_torrent(
                AddTorrent::from_url(magnet),
                Some(AddTorrentOptions {
                    list_only: true,
                    initial_peers: (!req.peers.is_empty()).then(|| req.peers.clone()),
                    ..Default::default()
                }),
            ),
        )
        .await
        .map_err(|_| Error::NoPeers)?
        .map_err(engine_err)?;
        let AddTorrentResponse::ListOnly(listed) = listed else {
            return Err(Error::Engine("unexpected answer to a file-list request".into()));
        };
        let files: Vec<Candidate> = listed
            .info
            .iter_file_details()
            .enumerate()
            .map(|(index, f)| Candidate {
                index,
                path: f.filename.to_string().replace('\\', "/"),
                len: f.len,
                padding: f.attrs().padding,
            })
            .collect();
        let file_id = pick(&files, want).ok_or(Error::NoVideo)?;
        let folder = self.opts.cache_dir.join(info_hash);
        let added = self
            .session
            .add_torrent(
                AddTorrent::from_bytes(listed.torrent_bytes),
                Some(AddTorrentOptions {
                    only_files: Some(vec![file_id]),
                    output_folder: Some(folder.to_string_lossy().into_owned()),
                    overwrite: true,
                    initial_peers: Some(listed.seen_peers),
                    ..Default::default()
                }),
            )
            .await
            .map_err(engine_err)?;
        let torrent = added
            .into_handle()
            .ok_or_else(|| Error::Engine("torrent wasn't added".into()))?;
        touch(&folder);
        Ok(Opening {
            file_len: files[file_id].len,
            torrent,
            file_id,
        })
    }

    pub fn stats(&self, info_hash: &str) -> Option<Stats> {
        let open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let o = open.get(info_hash)?;
        let s = o.torrent.stats();
        let live = s.live.as_ref();
        Some(Stats {
            peers: live.map_or(0, |l| l.snapshot.peer_stats.live),
            seeders: live.map_or(0, |l| l.snapshot.peer_stats.live_seeders),
            download_speed: live.map_or(0, |l| l.download_speed.as_bytes()),
            upload_speed: live.map_or(0, |l| l.upload_speed.as_bytes()),
            downloaded: s.file_progress.get(o.file_id).copied().unwrap_or(0),
            file_len: o.file_len,
            uploaded: s.uploaded_bytes,
            finished: s.file_progress.get(o.file_id).copied().unwrap_or(0) >= o.file_len,
            state: s.state.to_string(),
        })
    }

    /// Stop a torrent when its video closes. The downloaded part stays in
    /// the cache, so watching again resumes from disk.
    pub async fn close(&self, info_hash: &str) {
        self.targets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, t| t.info_hash != info_hash);
        let opening = self
            .open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(info_hash);
        if let Some(o) = opening {
            let id = librqbit::api::TorrentIdOrHash::Hash(o.torrent.info_hash());
            if let Err(e) = self.session.delete(id, false).await {
                tracing::warn!(error = %e, "couldn't stop torrent");
            }
            touch(&self.opts.cache_dir.join(info_hash));
        }
        self.enforce_cache_limit();
    }

    /// Close everything and stop the session (peers, DHT, listeners).
    pub async fn shutdown(&self) {
        self.close_all().await;
        self.session.stop().await;
    }

    pub async fn close_all(&self) {
        let open: Vec<String> = self
            .open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect();
        for h in open {
            self.close(&h).await;
        }
    }

    /// Bytes used by cached torrents.
    pub fn cache_size(&self) -> u64 {
        cache_size(&self.opts.cache_dir)
    }

    /// Remove every cached torrent that isn't open right now.
    pub fn clear_cache(&self) -> u64 {
        clear_cache(&self.opts.cache_dir, &self.open_hashes())
    }

    fn open_hashes(&self) -> HashSet<String> {
        self.open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }

    /// Remove least recently used torrents until the cache fits the limit.
    fn enforce_cache_limit(&self) {
        let open = self.open_hashes();
        let mut entries = cache_entries(&self.opts.cache_dir);
        let mut total: u64 = entries.iter().map(|e| e.size).sum();
        entries.sort_by_key(|e| e.used);
        for e in entries {
            if total <= self.opts.cache_limit {
                break;
            }
            if open.contains(&e.name) {
                continue;
            }
            if std::fs::remove_dir_all(&e.path).is_ok() {
                tracing::info!(torrent = %e.name, bytes = e.size, "removed from torrent cache");
                total = total.saturating_sub(e.size);
            }
        }
    }
}

fn session_options(opts: &EngineOptions, ipv4_only: bool) -> SessionOptions {
    let listen_addr: SocketAddr = if ipv4_only {
        (std::net::Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (Ipv6Addr::UNSPECIFIED, 0).into()
    };
    SessionOptions {
        dht: Some(librqbit::DhtSessionConfig {
            persistence: Some(librqbit::dht::DhtPersistenceConfig {
                dump_interval: None,
                config_filename: Some(opts.cache_dir.join(".dht.json")),
            }),
            ..Default::default()
        }),
        listen: Some(ListenerOptions {
            listen_addr,
            enable_upnp_port_forwarding: false,
            ipv4_only,
            ..Default::default()
        }),
        ipv4_only,
        fastresume: false,
        persistence: None,
        disable_local_service_discovery: true,
        disable_upload: !opts.upload,
        ..Default::default()
    }
}

/// This machine's address on the home network: the interface the default
/// route uses. Connecting a UDP socket sends nothing; it only picks a route.
fn lan_ip() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// Bytes used by cached torrents in `dir`, without a running engine.
pub fn cache_size(dir: &Path) -> u64 {
    cache_entries(dir).iter().map(|e| e.size).sum()
}

/// Remove cached torrents in `dir`, except those in `keep` (info hashes).
/// Returns the bytes freed.
pub fn clear_cache(dir: &Path, keep: &HashSet<String>) -> u64 {
    let mut freed = 0;
    for e in cache_entries(dir) {
        if !keep.contains(&e.name) && std::fs::remove_dir_all(&e.path).is_ok() {
            freed += e.size;
        }
    }
    freed
}

struct CacheEntry {
    name: String,
    path: PathBuf,
    size: u64,
    used: SystemTime,
}

/// Torrent folders in the cache: only ones named like an info hash, so
/// nothing else in the folder is ever touched.
fn cache_entries(dir: &Path) -> Vec<CacheEntry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return vec![];
    };
    read.filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            normalise_info_hash(&name).filter(|n| *n == name)?;
            let used = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some(CacheEntry {
                size: dir_size(&e.path()),
                path: e.path(),
                name,
                used,
            })
        })
        .collect()
}

fn dir_size(path: &Path) -> u64 {
    let Ok(read) = std::fs::read_dir(path) else {
        return 0;
    };
    read.filter_map(|e| e.ok())
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            // Sparse files: count what's allocated, not the declared length.
            Ok(t) if t.is_file() => allocated(&e),
            _ => 0,
        })
        .sum()
}

#[cfg(unix)]
fn allocated(e: &std::fs::DirEntry) -> u64 {
    use std::os::unix::fs::MetadataExt;
    e.metadata().map(|m| m.blocks() * 512).unwrap_or(0)
}

#[cfg(not(unix))]
fn allocated(e: &std::fs::DirEntry) -> u64 {
    e.metadata().map(|m| m.len()).unwrap_or(0)
}

/// Marks a cache folder as just used, for least-recently-used cleanup.
fn touch(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_only_counts_and_clears_hash_folders() {
        let dir = std::env::temp_dir().join(format!("marquee-torrent-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = dir.join("08ada5a7a6183aae1e09d831df6748d566095a10");
        std::fs::create_dir_all(a.join("Sintel")).unwrap();
        std::fs::write(a.join("Sintel/sintel.mp4"), vec![1u8; 64 * 1024]).unwrap();
        std::fs::create_dir_all(dir.join("not-a-torrent")).unwrap();
        std::fs::write(dir.join("not-a-torrent/keep.txt"), b"keep").unwrap();
        std::fs::write(dir.join(".dht.json"), b"{}").unwrap();

        let entries = cache_entries(&dir);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].size >= 64 * 1024);
        for e in entries {
            std::fs::remove_dir_all(e.path).unwrap();
        }
        assert!(dir.join("not-a-torrent/keep.txt").exists());
        assert!(dir.join(".dht.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
