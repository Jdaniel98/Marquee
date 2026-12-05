# Test addons

## Marquee Open Movies

A static Stremio addon made of plain JSON files, served straight from this repo. Every stream in it is free to watch: the Blender Foundation's open movies (Creative Commons) and Jellyfin's public codec test clips.

Install it in Marquee from Addons › Install with:

```
https://raw.githubusercontent.com/Jdaniel98/Marquee/main/addons/open-movies/manifest.json
```

What it gives you:

| Catalog | What it tests |
| --- | --- |
| Open Movies (movies) | Elephants Dream, Big Buck Bunny, Sintel and Tears of Steel. Details come from Cinemeta through their IMDb ids. Tears of Steel has 720p, two 1080p and a 4K source, for the source picker. |
| Test Clips (movies) | 4K HDR10 at 40 and 100 Mbps, 4K Dolby Vision 8.1, 4K SDR and 1080p SDR. |
| Torrents | Big Buck Bunny, Sintel and Tears of Steel are also offered as torrents (Creative Commons), as movies and as episodes 2–4 of the series. Turn on Torrent streaming in Addons to see them. They play only while BitTorrent peers are sharing them. |
| Subtitles | Test captions in English and French for Tears of Steel and every episode of the series. They're our own lines (a counter and timestamp every 20 seconds), not the films' dialogue, so delay and styling are easy to check. |
| Open Movies (series) | The four films as a four-episode season, for Up Next, autoplay, resume and binge groups. Each episode has a 720p source, and three of them have a 1080p one. |

To change it, edit `build_open_movies.py` and run `python3 addons/build_open_movies.py`.
