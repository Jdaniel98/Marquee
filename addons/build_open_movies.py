#!/usr/bin/env python3
"""Builds the Marquee Open Movies test addon as static JSON files.

Every video here is free to stream: the Blender Foundation's open movies
(Creative Commons) and Jellyfin's public codec test clips. The files are
served straight from GitHub, so the addon needs no server:

  https://raw.githubusercontent.com/Jdaniel98/Marquee/main/addons/open-movies/manifest.json

Run this script after editing the lists below.
"""

import json
import pathlib

OUT = pathlib.Path(__file__).parent / "open-movies"
# Google moved its sample bucket in Jan 2026; the old host is kept as a fallback.
GTV = "https://storage.googleapis.com/androiddevelopers/samples_assets/gtv-videos-bucket/sample"
GTV_OLD = "https://commondatastorage.googleapis.com/gtv-videos-bucket/sample"
BLENDER = "https://download.blender.org"
JF = "https://repo.jellyfin.org/test-videos"


def poster(imdb):
    return f"https://images.metahub.space/poster/medium/{imdb}/img"


def background(imdb):
    return f"https://images.metahub.space/background/medium/{imdb}/img"


# The same films as torrents (Creative Commons), from WebTorrent's free
# torrents list. They only play while regular BitTorrent peers share them.
TORRENT_TRACKERS = [
    "tracker:udp://tracker.opentrackr.org:1337/announce",
    "tracker:udp://explodie.org:6969/announce",
    "tracker:udp://tracker.empire-js.us:1337/announce",
]
TORRENTS = {
    "tt1254207": "dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c",  # Big Buck Bunny
    "tt1727587": "08ada5a7a6183aae1e09d831df6748d566095a10",  # Sintel
    "tt2285752": "209c8226b299b308beaf2b9cd3fb49212dbd13ec",  # Tears of Steel
}


def torrent(info_hash, group=None):
    s = {
        "infoHash": info_hash,
        "name": "Open Movies\nTorrent",
        "description": "BitTorrent · Creative Commons · plays while peers share it",
        "sources": TORRENT_TRACKERS,
    }
    if group:
        s["behaviorHints"] = {"bingeGroup": group}
    return s


def stream(url, quality, details, group=None):
    s = {"url": url, "name": f"Open Movies\n{quality}", "description": details}
    if group:
        s["behaviorHints"] = {"bingeGroup": group}
    return s


# Blender open movies, by IMDb id so Cinemeta supplies the details.
MOVIES = {
    "tt0807840": ("Elephants Dream", 2006, [
        stream(f"{GTV}/ElephantsDream.mp4", "720p", "MP4 · H.264 · needs ~2–3 Mbps · Google sample bucket"),
        stream(f"{GTV_OLD}/ElephantsDream.mp4", "720p", "MP4 · H.264 · old Google bucket (fallback)"),
    ]),
    "tt1254207": ("Big Buck Bunny", 2008, [
        stream(f"{GTV}/BigBuckBunny.mp4", "720p", "MP4 · H.264 · needs ~2–3 Mbps · Google sample bucket"),
        stream(f"{GTV_OLD}/BigBuckBunny.mp4", "720p", "MP4 · H.264 · old Google bucket (fallback)"),
    ]),
    "tt1727587": ("Sintel", 2010, [
        stream(f"{BLENDER}/durian/movies/Sintel.2010.1080p.mkv", "1080p", "MKV · H.264 · embedded subtitles · blender.org"),
        stream(f"{GTV}/Sintel.mp4", "720p", "MP4 · H.264 · needs ~2–3 Mbps · Google sample bucket"),
    ]),
    "tt2285752": ("Tears of Steel", 2012, [
        stream(f"{BLENDER}/demo/movies/ToS/tearsofsteel_4k.mov", "4K", "MOV · 4096×1714 · needs ~75 Mbps · blender.org"),
        stream(f"{BLENDER}/demo/movies/ToS/ToS-4k-1920.mov", "1080p", "MOV · from the 4K master · needs ~8 Mbps · blender.org"),
        stream(f"{BLENDER}/demo/movies/ToS/tears_of_steel_1080p.webm", "1080p", "WebM · VP8 · needs ~6 Mbps · blender.org"),
        stream(f"{BLENDER}/demo/movies/ToS/tears_of_steel_720p.mov", "720p", "MOV · H.264 · needs ~4 Mbps · blender.org"),
    ]),
}

# Codec test clips, with Marquee's own ids and details.
CLIPS = [
    ("mqclip-hdr10", "4K HDR10 test clip", "Jellyfin test clip · HEVC 10-bit · HDR10 · needs ~40 Mbps · 30 s",
     f"{JF}/HDR/HDR10/HEVC/Test%20Jellyfin%204K%20HEVC%20HDR10%2040M.mp4", "4K HDR"),
    ("mqclip-hdr10-100", "4K HDR10 stress clip", "Jellyfin test clip · HEVC 10-bit · HDR10 · needs ~100 Mbps · 30 s",
     f"{JF}/HDR/HDR10/HEVC/Test%20Jellyfin%204K%20HEVC%20HDR10%20100M.mp4", "4K HDR"),
    ("mqclip-dv", "4K Dolby Vision test clip", "Jellyfin test clip · Dolby Vision profile 8.1 (HDR10 fallback)",
     f"{JF}/HDR/Dolby%20Vision/Test%20Jellyfin%204K%20DV%20P8.1.mp4", "4K DV"),
    ("mqclip-sdr4k", "4K SDR test clip", "Jellyfin test clip · HEVC 8-bit · SDR · needs ~40 Mbps",
     f"{JF}/SDR/HEVC%208bit/Test%20Jellyfin%204K%20HEVC%208bit%2040M.mp4", "4K"),
    ("mqclip-1080", "1080p SDR test clip", "Jellyfin test clip · HEVC 8-bit · needs ~3 Mbps",
     f"{JF}/SDR/HEVC%208bit/Test%20Jellyfin%201080p%20HEVC%208bit%203M.mp4", "1080p"),
]

# A "series" made of the films, to test Up Next, autoplay and resume. Two
# sources per episode, each with its own binge group, so autoplay can be
# checked to keep the source you picked.
SERIES_ID = "mqblender"
EPISODES = [
    ("tt0807840", "Elephants Dream", f"{GTV}/ElephantsDream.mp4", None),
    ("tt1254207", "Big Buck Bunny", f"{GTV}/BigBuckBunny.mp4", None),
    ("tt1727587", "Sintel", f"{GTV}/Sintel.mp4", f"{BLENDER}/durian/movies/Sintel.2010.1080p.mkv"),
    ("tt2285752", "Tears of Steel", f"{BLENDER}/demo/movies/ToS/tears_of_steel_720p.mov", f"{BLENDER}/demo/movies/ToS/ToS-4k-1920.mov"),
]


RAW = "https://raw.githubusercontent.com/Jdaniel98/Marquee/main/addons/open-movies"

# Our own test captions (not the films' dialogue): one line every 20
# seconds with its timestamp, so it's easy to see they're in sync and
# that delay, size and background settings work.
CAPTION_TEXT = {
    "en": ("Marquee test caption", "Press Z or X to shift me by a tenth of a second."),
    "fr": ("Sous-titre de test Marquee", "Appuyez sur Z ou X pour me décaler d'un dixième de seconde."),
}


def srt(lang, minutes):
    title, hint = CAPTION_TEXT[lang]
    ts = lambda t: f"{t // 3600:02}:{t % 3600 // 60:02}:{t % 60:02},000"
    cues = []
    for n, start in enumerate(range(0, minutes * 60, 20), start=1):
        body = f"{title} {n} · {start // 60}:{start % 60:02}"
        if n % 3 == 0:
            body += f"\n<i>{hint}</i>"
        cues.append(f"{n}\n{ts(start)} --> {ts(start + 6)}\n{body}\n")
    return "\n".join(cues)


def write_subtitles(kind, vid, minutes):
    files = []
    for lang, code in (("en", "eng"), ("fr", "fre")):
        rel = f"subs/{vid}.{lang}.srt"
        path = OUT / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(srt(lang, minutes))
        files.append({"id": f"{vid}-{lang}", "url": f"{RAW}/{rel}", "lang": code})
    write(f"subtitles/{kind}/{vid}.json", {"subtitles": files})


def write(rel, data):
    path = OUT / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n")


def main():
    write("manifest.json", {
        "id": "org.marquee.openmovies",
        "version": "1.0.0",
        "name": "Marquee Open Movies",
        "description": "Free, legal test streams: Blender's open movies and Jellyfin's 4K HDR and Dolby Vision test clips.",
        "types": ["movie", "series"],
        "resources": [
            "catalog",
            {"name": "meta", "types": ["movie", "series"], "idPrefixes": ["mq"]},
            {"name": "stream", "types": ["movie", "series"], "idPrefixes": ["tt", "mq"]},
            {"name": "subtitles", "types": ["movie", "series"], "idPrefixes": ["tt2285752", "mqblender"]},
        ],
        "catalogs": [
            {"type": "movie", "id": "open", "name": "Open Movies"},
            {"type": "movie", "id": "clips", "name": "Test Clips"},
            {"type": "series", "id": "open", "name": "Open Movies"},
        ],
        "behaviorHints": {"configurable": False},
    })

    write("catalog/movie/open.json", {"metas": [
        {"id": imdb, "type": "movie", "name": name, "releaseInfo": str(year), "poster": poster(imdb), "background": background(imdb)}
        for imdb, (name, year, _) in MOVIES.items()
    ]})
    for imdb, (_, _, streams) in MOVIES.items():
        extra = [torrent(TORRENTS[imdb])] if imdb in TORRENTS else []
        write(f"stream/movie/{imdb}.json", {"streams": streams + extra})
    write_subtitles("movie", "tt2285752", 13)

    write("catalog/movie/clips.json", {"metas": [
        {"id": cid, "type": "movie", "name": name, "description": desc} for cid, name, desc, _, _ in CLIPS
    ]})
    for cid, name, desc, url, quality in CLIPS:
        write(f"meta/movie/{cid}.json", {"meta": {"id": cid, "type": "movie", "name": name, "description": desc, "genres": ["Test"]}})
        write(f"stream/movie/{cid}.json", {"streams": [stream(url, quality, desc)]})

    videos = []
    for n, (imdb, title, low, high) in enumerate(EPISODES, start=1):
        vid = f"{SERIES_ID}-s1e{n}"
        videos.append({
            "id": vid, "title": title, "season": 1, "episode": n,
            "thumbnail": background(imdb), "overview": f"{title}, a Blender Foundation open movie.",
        })
        streams = [stream(low, "720p", "MP4 · Google sample bucket", group="openmovies-720p")]
        if high:
            streams.insert(0, stream(high, "1080p", "blender.org", group="openmovies-1080p"))
        if imdb in TORRENTS:
            streams.append(torrent(TORRENTS[imdb], group="openmovies-torrent"))
        write(f"stream/series/{vid}.json", {"streams": streams})
        write_subtitles("series", vid, 15)
    meta = {
        "id": SERIES_ID, "type": "series", "name": "Blender Open Movies",
        "description": "The Blender Foundation's open movies as one series, for testing Up Next, autoplay and resume.",
        "poster": poster("tt1727587"), "background": background("tt2285752"),
        "releaseInfo": "2006–2012", "genres": ["Animation", "Short"], "videos": videos,
    }
    write(f"meta/series/{SERIES_ID}.json", {"meta": meta})
    write("catalog/series/open.json", {"metas": [
        {k: meta[k] for k in ("id", "type", "name", "poster", "background", "releaseInfo", "description")}
    ]})


if __name__ == "__main__":
    main()
