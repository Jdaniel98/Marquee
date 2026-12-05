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
  | { kind: "torrent" }
  | { kind: "unsupported" };

export interface StreamItem {
  label: string;
  details: string | null;
  kind: StreamKind;
  quality: Quality;
  bingeGroup: string | null;
  playable: boolean;
  stream: {
    behaviorHints?: { proxyHeaders?: { request?: Record<string, string> } };
  };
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

/** Mirrors `marquee_core::UpNext`. */
export interface UpNext {
  metaId: string;
  metaName: string;
  poster?: string | null;
  background?: string | null;
  video: Video;
  stream: { addonUrl: string; addonName: string; item: StreamItem } | null;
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
