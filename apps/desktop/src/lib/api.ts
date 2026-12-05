import { Channel, invoke } from "@tauri-apps/api/core";
import type { MetaPreview } from "./player";

/** Mirrors `marquee_core::CatalogRow`. */
export interface CatalogRow {
  addonUrl: string;
  addonName: string;
  kind: string;
  id: string;
  title: string;
}

/** Mirrors `addon_client::Video` (an episode). */
export interface Video {
  id: string;
  title?: string | null;
  season?: number | null;
  episode?: number | null;
  released?: string | null;
  thumbnail?: string | null;
  overview?: string | null;
}

/** Mirrors `addon_client::Meta`. */
export interface Meta {
  id: string;
  type: string;
  name: string;
  poster?: string | null;
  background?: string | null;
  logo?: string | null;
  description?: string | null;
  releaseInfo?: string | null;
  released?: string | null;
  runtime?: string | null;
  imdbRating?: string | null;
  genres: string[];
  director: string[];
  cast: string[];
  writer: string[];
  country?: string | null;
  language?: string | null;
  videos: Video[];
}

/** Mirrors `marquee_core::Progress`. */
export interface Progress {
  videoId: string;
  metaId: string;
  kind: string;
  name: string;
  poster?: string | null;
  background?: string | null;
  season?: number | null;
  episode?: number | null;
  position: number;
  duration: number;
  finished: boolean;
  updatedAt: number;
}

export interface Quality {
  resolution: number | null;
  hdr: boolean;
  dolbyVision: boolean;
  codec: string | null;
  atmos: boolean;
  sizeBytes: number | null;
}

export type StreamKind =
  | { kind: "playable"; url: string }
  | { kind: "youTube"; id: string }
  | { kind: "external"; url: string }
  | { kind: "torrent"; infoHash: string; fileIdx: number | null }
  | { kind: "unsupported" };

export interface StreamItem {
  label: string;
  details: string | null;
  kind: StreamKind;
  quality: Quality;
  bingeGroup: string | null;
  playable: boolean;
  stream: {
    url?: string | null;
    sources?: string[];
    behaviorHints?: { proxyHeaders?: { request?: Record<string, string> }; filename?: string | null };
    subtitles?: AddonSubtitle[];
  };
}

/** Mirrors `marquee_core::Rating`: one score in the source's own scale. */
export interface Rating {
  source: "letterboxd" | "tomatoes" | "popcorn" | "imdb" | "metacritic";
  value: number;
  max: number;
  votes: number | null;
  url: string | null;
  certified: boolean;
}

export interface TorrentStats {
  peers: number;
  seeders: number;
  /** Bytes per second. */
  downloadSpeed: number;
  uploadSpeed: number;
  downloaded: number;
  fileLen: number;
  uploaded: number;
  finished: boolean;
  state: string;
}

export interface TorrentPrefs {
  enabled: boolean;
  upload: boolean;
  cacheGb: number;
}

/** What the engine needs to open a torrent source. */
function torrentSource(item: StreamItem) {
  if (item.kind.kind !== "torrent") throw new Error("not a torrent");
  const sources = [...(item.stream.sources ?? [])];
  // Trackers carried in a magnet link.
  const magnet = item.stream.url?.startsWith("magnet:?") ? item.stream.url : null;
  if (magnet) {
    for (const [k, v] of new URLSearchParams(magnet.slice("magnet:?".length))) if (k === "tr") sources.push(`tracker:${v}`);
  }
  return {
    infoHash: item.kind.infoHash,
    fileIdx: item.kind.fileIdx,
    fileName: item.stream.behaviorHints?.filename ?? null,
    sources,
  };
}

/** A subtitle file as an addon lists it. */
export interface AddonSubtitle {
  id?: string | null;
  url: string;
  lang: string;
}

/** Mirrors `marquee_core::SubtitleSource`. */
export interface SubtitleSource {
  url: string;
  lang: string;
  addonName: string;
}

/** Mirrors `marquee_core::SubtitlePrefs`. */
export interface SubtitlePrefs {
  autoSubtitles: boolean;
  language: string | null;
  audioLanguage: string | null;
  scale: number;
  background: boolean;
  position: number;
}

export interface StreamGroup {
  addonUrl: string;
  addonName: string;
  position: number;
  items: StreamItem[];
  hiddenTorrents: number;
  error: string | null;
}

export interface InstalledAddon {
  url: string;
  enabled: boolean;
  position: number;
  manifest: {
    id: string;
    name: string;
    version: string;
    description?: string | null;
    logo?: string | null;
    types: string[];
    resources: (string | { name: string })[];
  };
}

/** Mirrors `marquee_core::EpisodeArt`. */
export interface EpisodeArt {
  episode: number;
  still: string | null;
  stillSmall: string | null;
  runtime: number | null;
  airDate: string | null;
}

/** Mirrors `marquee_core::Segment`. Times in seconds; `end: null` runs to the end. */
export interface Segment {
  kind: "intro" | "recap" | "credits" | "preview";
  start: number;
  end: number | null;
  source: "chapters" | "theintrodb" | "introdb";
}

export interface SkipPrefs {
  intro: boolean;
  recap: boolean;
}

export interface SkipQuery {
  kind: string;
  metaId: string;
  season: number | null;
  episode: number | null;
  duration: number | null;
}

/** Mirrors `marquee_core::UpNext`. */
export interface UpNext {
  metaId: string;
  metaName: string;
  poster?: string | null;
  background?: string | null;
  video: Video;
  stream: { addonUrl: string; addonName: string; item: StreamItem } | null;
}

/** Mirrors `marquee_core::TitleRef`: a title as the library stores it. */
export interface TitleRef {
  metaId: string;
  kind: string;
  name: string;
  poster?: string | null;
  background?: string | null;
  releaseInfo?: string | null;
}

export interface SavedTitle extends TitleRef {
  addedAt: number;
}

export interface Playlist {
  id: number;
  name: string;
  description: string | null;
  count: number;
  posters: string[];
  updatedAt: number;
}

export interface Memberships {
  inLibrary: boolean;
  playlistIds: number[];
}

export function titleRefFromMeta(m: { id: string; type: string; name: string; poster?: string | null; background?: string | null; releaseInfo?: string | null }): TitleRef {
  return { metaId: m.id, kind: m.type, name: m.name, poster: m.poster, background: m.background, releaseInfo: m.releaseInfo };
}

/** What the player needs to save progress against a title. */
export interface PlayContext {
  videoId: string;
  metaId: string;
  kind: string;
  name: string;
  poster?: string | null;
  background?: string | null;
  season?: number | null;
  episode?: number | null;
  /** For the Diary. */
  episodeTitle?: string | null;
}

/** Mirrors `marquee_core::DiaryEntry`. */
export interface DiaryEntry {
  id: number;
  metaId: string;
  videoId: string;
  kind: string;
  name: string;
  poster: string | null;
  background: string | null;
  season: number | null;
  episode: number | null;
  episodeTitle: string | null;
  /** Milliseconds since the epoch. */
  watchedAt: number;
  /** Half-stars, 1–10. */
  rating: number | null;
  liked: boolean;
  note: string | null;
  rewatch: boolean;
  runtime: number | null;
  auto: boolean;
}

export interface DiaryInput {
  metaId: string;
  videoId?: string | null;
  kind: string;
  name: string;
  poster?: string | null;
  background?: string | null;
  season?: number | null;
  episode?: number | null;
  episodeTitle?: string | null;
  watchedAt?: number | null;
  rating?: number | null;
  liked?: boolean;
  note?: string | null;
}

export interface DiaryEdit {
  watchedAt?: number | null;
  rating: number | null;
  liked: boolean;
  note: string | null;
  rewatch: boolean;
}

export interface DiaryStats {
  entries: number;
  films: number;
  episodes: number;
  shows: number;
  minutes: number;
  averageRating: number | null;
  liked: number;
  years: number[];
}

export const api = {
  homeRows: () => invoke<CatalogRow[]>("home_rows"),
  catalog: (row: CatalogRow, skip?: number) =>
    invoke<MetaPreview[]>("catalog", { addonUrl: row.addonUrl, kind: row.kind, id: row.id, skip }),
  search: (query: string) => invoke<{ row: CatalogRow; items: MetaPreview[] }[]>("search", { query }),
  meta: (kind: string, id: string) => invoke<{ meta: Meta; progress: Progress[] }>("meta", { kind, id }),
  continueWatching: () => invoke<Progress[]>("continue_watching"),
  upNext: (kind: string, metaId: string, videoId: string, bingeGroup: string | null, addonUrl: string | null) =>
    invoke<UpNext | null>("up_next", { kind, metaId, videoId, bingeGroup, addonUrl }),

  /** Calls `onGroup` once per addon as answers arrive; resolves when all have answered. */
  streams: (kind: string, id: string, onGroup: (g: StreamGroup) => void) => {
    const channel = new Channel<StreamGroup>();
    channel.onmessage = onGroup;
    return invoke<number>("streams", { kind, id, onGroup: channel });
  },

  play: (url: string, item: PlayContext, headers: Record<string, string> = {}, fromStart = false) =>
    invoke<{ resumedAt: number | null }>("player_play", { req: { url, item, headers, fromStart } }),
  /** Play a source from an addon: a direct link, or a torrent through the engine. */
  playItem: (source: StreamItem, item: PlayContext, fromStart = false) => {
    if (source.kind.kind === "torrent") {
      return invoke<{ resumedAt: number | null }>("player_play", {
        req: { torrent: torrentSource(source), item, fromStart },
      });
    }
    if (source.kind.kind !== "playable") return Promise.reject(new Error("This source can't be played here."));
    return api.play(source.kind.url, item, source.stream.behaviorHints?.proxyHeaders?.request ?? {}, fromStart);
  },
  torrentStats: () => invoke<TorrentStats | null>("torrent_stats"),
  torrentPrefs: () => invoke<TorrentPrefs>("torrent_prefs"),
  setTorrentPrefs: (prefs: TorrentPrefs) => invoke<void>("set_torrent_prefs", { prefs }),
  torrentCacheSize: () => invoke<number>("torrent_cache_size"),
  torrentClearCache: () => invoke<number>("torrent_clear_cache"),

  subtitles: (kind: string, id: string, fromStream: (AddonSubtitle & { addonName: string })[]) =>
    invoke<SubtitleSource[]>("subtitles", { kind, id, fromStream }),
  addSubtitle: (url: string, label: string, lang: string, select: boolean) =>
    invoke<void>("player_add_subtitle", { url, label, lang, select }),
  subtitlePrefs: () => invoke<SubtitlePrefs>("subtitle_prefs"),
  setSubtitlePrefs: (prefs: SubtitlePrefs) => invoke<void>("set_subtitle_prefs", { prefs }),
  skipSegments: (query: SkipQuery | null) => invoke<Segment[]>("skip_segments", { query }),
  skipPrefs: () => invoke<SkipPrefs>("skip_prefs"),
  setSkipPrefs: (prefs: SkipPrefs) => invoke<void>("set_skip_prefs", { prefs }),

  episodeArt: (metaId: string, season: number) => invoke<EpisodeArt[] | null>("episode_art", { metaId, season }),
  diary: (year: number | null, before?: number | null) => invoke<DiaryEntry[]>("diary", { year, before: before ?? null }),
  diaryStats: (year: number | null) => invoke<DiaryStats>("diary_stats", { year }),
  diaryForTitle: (metaId: string) => invoke<DiaryEntry[]>("diary_for_title", { metaId }),
  diaryAdd: (input: DiaryInput) => invoke<DiaryEntry>("diary_add", { input }),
  diaryUpdate: (id: number, edit: DiaryEdit) => invoke<DiaryEntry>("diary_update", { id, edit }),
  diaryDelete: (id: number) => invoke<void>("diary_delete", { id }),
  ratings: (kind: string, id: string) => invoke<Rating[] | null>("ratings", { kind, id }),
  mdblistStatus: () => invoke<boolean>("mdblist_status"),
  mdblistSetKey: (key: string) => invoke<Rating[]>("mdblist_set_key", { key }),
  mdblistTest: () => invoke<Rating[]>("mdblist_test"),
  mdblistClearKey: () => invoke<void>("mdblist_clear_key"),
  tmdbStatus: () => invoke<boolean>("tmdb_status"),
  tmdbSetKey: (key: string) => invoke<void>("tmdb_set_key", { key }),
  tmdbClearKey: () => invoke<void>("tmdb_clear_key"),

  dismissContinue: (metaId: string) => invoke<void>("dismiss_continue", { metaId }),

  library: () => invoke<SavedTitle[]>("library_list"),
  libraryAdd: (title: TitleRef) => invoke<void>("library_add", { title }),
  libraryRemove: (metaId: string) => invoke<void>("library_remove", { metaId }),
  memberships: (metaId: string) => invoke<Memberships>("memberships", { metaId }),
  playlists: () => invoke<Playlist[]>("playlists_list"),
  playlist: (id: number) => invoke<{ playlist: Playlist; items: SavedTitle[] }>("playlist_get", { id }),
  playlistCreate: (name: string, description?: string | null) => invoke<Playlist>("playlist_create", { name, description }),
  playlistUpdate: (id: number, name: string, description?: string | null) => invoke<void>("playlist_update", { id, name, description }),
  playlistDelete: (id: number) => invoke<void>("playlist_delete", { id }),
  playlistAdd: (id: number, title: TitleRef) => invoke<void>("playlist_add", { id, title }),
  playlistRemove: (id: number, metaId: string) => invoke<void>("playlist_remove", { id, metaId }),
  playlistReorder: (id: number, metaIds: string[]) => invoke<void>("playlist_reorder", { id, metaIds }),

  addons: () => invoke<InstalledAddon[]>("addons_list"),
  installAddon: (url: string) => invoke<InstalledAddon>("addon_install", { url }),
  removeAddon: (url: string) => invoke<void>("addon_remove", { url }),
  setAddonEnabled: (url: string, enabled: boolean) => invoke<void>("addon_set_enabled", { url, enabled }),
  reorderAddons: (urls: string[]) => invoke<void>("addons_reorder", { urls }),
};

export function formatSize(bytes: number | null): string | null {
  if (!bytes) return null;
  const gb = bytes / 1024 ** 3;
  return gb >= 1 ? `${gb.toFixed(1)} GB` : `${Math.round(bytes / 1024 ** 2)} MB`;
}

export function episodeLabel(season?: number | null, episode?: number | null): string | null {
  if (season == null || episode == null) return null;
  return `S${season} · E${episode}`;
}
