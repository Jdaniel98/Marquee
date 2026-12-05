use std::sync::{Arc, Mutex};
use std::time::Duration;

use addon_client::ClientConfig;
use marquee_core::Core;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn core() -> Core {
    let core = Core::in_memory(ClientConfig {
        allow_private_hosts: true,
        timeout: Duration::from_millis(800),
        ..ClientConfig::default()
    })
    .unwrap();
    // Tests run offline: drop the seeded Cinemeta.
    core.remove_addon(addon_client::CINEMETA_URL).unwrap();
    core
}

async fn json(server: &MockServer, at: &str, body: serde_json::Value) {
    Mock::given(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

async fn metadata_addon() -> MockServer {
    let s = MockServer::start().await;
    json(
        &s,
        "/manifest.json",
        serde_json::json!({
            "id": "meta", "version": "1", "name": "Meta Addon",
            "types": ["movie", "series"], "idPrefixes": ["tt"],
            "resources": ["catalog", "meta"],
            "catalogs": [
                {"type": "movie", "id": "top", "name": "Popular", "extra": [{"name": "search"}]},
                {"type": "movie", "id": "find", "name": "Find", "extra": [{"name": "search", "isRequired": true}]}
            ]
        }),
    )
    .await;
    json(
        &s,
        "/catalog/movie/top.json",
        serde_json::json!({"metas": [{"id": "tt1", "type": "movie", "name": "One"}]}),
    )
    .await;
    json(
        &s,
        "/catalog/movie/top/search=steel.json",
        serde_json::json!({"metas": [{"id": "tt2285752", "type": "movie", "name": "Tears of Steel"}]}),
    )
    .await;
    json(
        &s,
        "/catalog/movie/find/search=steel.json",
        serde_json::json!({"metas": []}),
    )
    .await;
    json(
        &s,
        "/meta/movie/tt1.json",
        serde_json::json!({"meta": {"id": "tt1", "type": "movie", "name": "One"}}),
    )
    .await;
    s
}

async fn stream_addon(name: &str, delay_ms: u64, body: serde_json::Value) -> MockServer {
    let s = MockServer::start().await;
    json(
        &s,
        "/manifest.json",
        serde_json::json!({
            "id": name, "version": "1", "name": name,
            "types": ["movie"], "idPrefixes": ["tt"], "resources": ["stream"]
        }),
    )
    .await;
    Mock::given(path("/stream/movie/tt1.json"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(body)
                .set_delay(Duration::from_millis(delay_ms)),
        )
        .mount(&s)
        .await;
    s
}

#[tokio::test]
async fn installs_reorders_and_builds_home_rows() {
    let c = core();
    let meta = metadata_addon().await;
    let fast = stream_addon("Fast", 0, serde_json::json!({"streams": []})).await;

    c.install_addon(&format!("{}/manifest.json", meta.uri()))
        .await
        .unwrap();
    c.install_addon(&fast.uri()).await.unwrap();
    // Reinstalling keeps one entry.
    c.install_addon(&fast.uri()).await.unwrap();
    assert_eq!(c.addons().unwrap().len(), 2);

    let rows = c.home_rows().unwrap();
    assert_eq!(rows.len(), 1, "search-only catalogs aren't Home rows");
    assert_eq!(rows[0].title, "Popular Movies");

    c.reorder_addons(&[fast.uri()]).unwrap();
    assert_eq!(c.addons().unwrap()[0].name(), "Fast");

    let items = c.catalog(&rows[0].addon_url, "movie", "top", &[]).await.unwrap();
    assert_eq!(items[0].name, "One");
    assert!(
        c.catalog("https://not-installed.test", "movie", "top", &[])
            .await
            .is_err()
    );

    c.set_addon_enabled(&meta.uri(), false).unwrap();
    assert!(c.home_rows().unwrap().is_empty());
}

#[tokio::test]
async fn searches_and_fetches_meta() {
    let c = core();
    let meta = metadata_addon().await;
    c.install_addon(&meta.uri()).await.unwrap();

    let results = c.search("steel").await.unwrap();
    assert_eq!(results.len(), 1, "empty search rows are dropped");
    assert_eq!(results[0].1[0].name, "Tears of Steel");

    assert_eq!(c.meta("movie", "tt1").await.unwrap().name, "One");
    assert!(c.meta("movie", "kitsu:1").await.is_err());
}

#[tokio::test]
async fn streams_arrive_per_addon_fastest_first() {
    let c = core();
    let slow = stream_addon(
        "Slow",
        300,
        serde_json::json!({"streams": [{"url": "https://cdn.test/slow.mkv", "name": "Slow\n1080p"}]}),
    )
    .await;
    let fast = stream_addon(
        "Fast",
        0,
        serde_json::json!({"streams": [
            {"url": "https://cdn.test/fast.mkv", "name": "Fast\n4K HDR"},
            {"infoHash": "0123456789abcdef0123456789abcdef01234567"}
        ]}),
    )
    .await;
    let stuck = stream_addon("Stuck", 5000, serde_json::json!({"streams": []})).await;
    for s in [&slow, &fast, &stuck] {
        c.install_addon(&s.uri()).await.unwrap();
    }

    let seen = Arc::new(Mutex::new(vec![]));
    let sink = seen.clone();
    let asked = c
        .streams("movie", "tt1", move |g| sink.lock().unwrap().push(g))
        .await
        .unwrap();
    assert_eq!(asked, 3);

    let groups = seen.lock().unwrap();
    let names: Vec<_> = groups.iter().map(|g| g.addon_name.as_str()).collect();
    assert_eq!(names, vec!["Fast", "Slow", "Stuck"]);
    assert_eq!(groups[0].items[0].quality.resolution, Some(2160));
    assert_eq!(groups[0].hidden_torrents, 1);
    assert!(
        groups[2].error.is_some(),
        "the stuck addon times out instead of blocking"
    );
}

#[tokio::test]
async fn static_addon_404_means_no_sources_not_an_error() {
    let c = core();
    // Only serves tt1, so tt2 gets wiremock's default 404, as a static
    // addon hosted on GitHub would.
    let static_addon = stream_addon("Static", 0, serde_json::json!({"streams": []})).await;
    let broken = MockServer::start().await;
    json(
        &broken,
        "/manifest.json",
        serde_json::json!({
            "id": "broken", "version": "1", "name": "Broken",
            "types": ["movie"], "idPrefixes": ["tt"], "resources": ["stream"]
        }),
    )
    .await;
    Mock::given(path("/stream/movie/tt2.json"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&broken)
        .await;
    c.install_addon(&static_addon.uri()).await.unwrap();
    c.install_addon(&broken.uri()).await.unwrap();

    let seen = Arc::new(Mutex::new(vec![]));
    let sink = seen.clone();
    c.streams("movie", "tt2", move |g| sink.lock().unwrap().push(g))
        .await
        .unwrap();
    let groups = seen.lock().unwrap();
    let by = |n: &str| groups.iter().find(|g| g.addon_name == n).unwrap();
    assert!(by("Static").error.is_none() && by("Static").items.is_empty());
    assert!(by("Broken").error.is_some(), "real failures still show");
}

#[tokio::test]
async fn up_next_keeps_the_same_source() {
    let c = core();
    let meta = MockServer::start().await;
    json(
        &meta,
        "/manifest.json",
        serde_json::json!({
            "id": "m", "version": "1", "name": "Meta",
            "types": ["series"], "idPrefixes": ["tt"], "resources": ["meta"]
        }),
    )
    .await;
    json(
        &meta,
        "/meta/series/tt9.json",
        serde_json::json!({"meta": {"id": "tt9", "type": "series", "name": "Show", "videos": [
            {"id": "tt9:1:1", "season": 1, "episode": 1},
            {"id": "tt9:1:2", "season": 1, "episode": 2, "title": "Second"}
        ]}}),
    )
    .await;
    let streams = MockServer::start().await;
    json(
        &streams,
        "/manifest.json",
        serde_json::json!({
            "id": "s", "version": "1", "name": "Streams",
            "types": ["series"], "idPrefixes": ["tt"], "resources": ["stream"]
        }),
    )
    .await;
    json(
        &streams,
        "/stream/series/tt9:1:2.json",
        serde_json::json!({"streams": [
            {"url": "https://cdn.test/e2-720.mkv", "name": "S\n720p", "behaviorHints": {"bingeGroup": "s-720"}},
            {"url": "https://cdn.test/e2-4k.mkv", "name": "S\n4K", "behaviorHints": {"bingeGroup": "s-4k"}}
        ]}),
    )
    .await;
    c.install_addon(&meta.uri()).await.unwrap();
    c.install_addon(&streams.uri()).await.unwrap();

    let next = c
        .up_next("series", "tt9", "tt9:1:1", Some("s-4k"), Some(&streams.uri()))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(next.video.id, "tt9:1:2");
    let s = next.stream.unwrap();
    assert_eq!(s.addon_name, "Streams");
    assert_eq!(s.item.binge_group.as_deref(), Some("s-4k"));

    let no_match = c
        .up_next("series", "tt9", "tt9:1:1", Some("other"), None)
        .await
        .unwrap()
        .unwrap();
    assert!(
        no_match.stream.is_none(),
        "no matching source means the viewer picks"
    );

    assert!(
        c.up_next("series", "tt9", "tt9:1:2", None, None)
            .await
            .unwrap()
            .is_none(),
        "last episode"
    );

    // Details come from the cache after the first fetch.
    let meta_calls = meta
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == "/meta/series/tt9.json")
        .count();
    assert_eq!(meta_calls, 1);
}

#[tokio::test]
async fn episode_art_from_tmdb() {
    use wiremock::matchers::{header, query_param};
    let tmdb = MockServer::start().await;
    Mock::given(path("/configuration"))
        .and(query_param("api_key", "0123456789abcdef0123456789abcdef"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&tmdb)
        .await;
    Mock::given(path("/configuration"))
        .and(header("authorization", "Bearer bad-key-0123456789"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&tmdb)
        .await;
    Mock::given(path("/find/tt0903747"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"tv_results": [{"id": 1396}]})),
        )
        .mount(&tmdb)
        .await;
    Mock::given(path("/tv/1396/season/1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"episodes": [
            {"episode_number": 1, "still_path": "/ydlY3iPfeOAvu8gVqrxPoMvzNCn.jpg", "runtime": 58, "air_date": "2008-01-20"},
            {"episode_number": 2, "still_path": null, "runtime": 0, "air_date": ""},
            {"episode_number": 3, "still_path": "https://evil.test/x.jpg"}
        ]})))
        .expect(1)
        .mount(&tmdb)
        .await;

    let c = Core::in_memory_with_tmdb(ClientConfig::default(), &tmdb.uri()).unwrap();
    assert!(!c.tmdb_configured().unwrap());
    assert!(
        c.episode_art("tt0903747", 1).await.unwrap().is_none(),
        "no key, no lookup"
    );

    assert!(c.tmdb_set_key("short").await.is_err());
    assert!(
        c.tmdb_set_key("bad-key-0123456789-but-long-enough-to-be-a-bearer-token-x")
            .await
            .is_err()
    );
    c.tmdb_set_key("0123456789abcdef0123456789abcdef").await.unwrap();
    assert!(c.tmdb_configured().unwrap());

    let art = c.episode_art("tt0903747", 1).await.unwrap().unwrap();
    assert_eq!(art.len(), 3);
    assert_eq!(
        art[0].still.as_deref(),
        Some("https://image.tmdb.org/t/p/original/ydlY3iPfeOAvu8gVqrxPoMvzNCn.jpg")
    );
    assert_eq!(art[0].runtime, Some(58));
    assert_eq!(
        (
            art[1].still.as_deref(),
            art[1].runtime,
            art[1].air_date.as_deref()
        ),
        (None, None, None)
    );
    assert!(art[2].still.is_none(), "absolute URLs from TMDB are refused");

    // Cached: the season endpoint is hit once (checked by `expect(1)`).
    c.episode_art("tt0903747", 1).await.unwrap();
    assert!(
        c.episode_art("kitsu:1", 1).await.unwrap().is_none(),
        "non-IMDb ids are skipped"
    );

    c.tmdb_clear_key().unwrap();
    assert!(!c.tmdb_configured().unwrap());
}

#[tokio::test]
async fn skip_segments_from_chapters_and_databases() {
    use marquee_core::{SegmentKind, SegmentSource, Services};
    use wiremock::matchers::query_param;

    let tidb = MockServer::start().await;
    Mock::given(path("/media"))
        .and(query_param("imdb_id", "tt0903747"))
        .and(query_param("season", "1"))
        .and(query_param("episode", "2"))
        .and(query_param("tvdb_episode_id", "349233"))
        .and(query_param("duration_ms", "2905000"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tvdb_id": 81189, "type": "tv", "season": 1, "episode": 2,
            "intro": [{"start_ms": 314499, "end_ms": 331115}],
            "credits": [{"start_ms": 2848491, "end_ms": null}]
        })))
        .expect(1)
        .mount(&tidb)
        .await;
    let introdb = MockServer::start().await;
    Mock::given(path("/segments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "imdb_id": "tt0903747", "intro": {"start_ms": 1000, "end_ms": 2000},
            "recap": {"start_ms": 0, "end_ms": 45000}, "outro": null
        })))
        .mount(&introdb)
        .await;
    let meta = MockServer::start().await;
    json(
        &meta,
        "/manifest.json",
        serde_json::json!({"id": "m", "version": "1", "name": "Meta",
            "types": ["series"], "idPrefixes": ["tt"], "resources": ["meta"]}),
    )
    .await;
    json(
        &meta,
        "/meta/series/tt0903747.json",
        serde_json::json!({"meta": {"id": "tt0903747", "type": "series", "name": "Breaking Bad", "videos": [
            {"id": "tt0903747:1:2", "name": "Cat's in the Bag...", "season": 1, "number": 2, "episode": 2, "tvdb_id": 349233}
        ]}}),
    )
    .await;

    let c = Core::in_memory_with(
        ClientConfig {
            allow_private_hosts: true,
            ..ClientConfig::default()
        },
        Services {
            theintrodb_api: tidb.uri(),
            introdb_api: introdb.uri(),
            ..Services::default()
        },
    )
    .unwrap();
    c.remove_addon(addon_client::CINEMETA_URL).unwrap();
    c.install_addon(&meta.uri()).await.unwrap();

    let q = marquee_core::SkipQuery {
        kind: "series".into(),
        meta_id: "tt0903747".into(),
        season: Some(1),
        episode: Some(2),
        duration: Some(2905.0),
    };
    let segs = c.skip_segments(Some(&q), &[]).await;
    let got: Vec<_> = segs.iter().map(|s| (s.kind, s.source)).collect();
    assert_eq!(
        got,
        vec![
            (SegmentKind::Recap, SegmentSource::IntroDb), // only IntroDB has a recap
            (SegmentKind::Intro, SegmentSource::TheIntroDb),
            (SegmentKind::Credits, SegmentSource::TheIntroDb),
        ]
    );

    // Chapters in the file win for the types they mark; the lookup is cached.
    let chapters = vec![("Opening".to_owned(), 300.0), ("Episode".to_owned(), 340.0)];
    let segs = c.skip_segments(Some(&q), &chapters).await;
    let intro = segs.iter().find(|s| s.kind == SegmentKind::Intro).unwrap();
    assert_eq!(
        (intro.source, intro.start, intro.end),
        (SegmentSource::Chapters, 300.0, Some(340.0))
    );

    // Files that aren't a known title get chapter segments only.
    assert_eq!(c.skip_segments(None, &chapters).await.len(), 1);

    // Preferences round-trip.
    let mut prefs = c.skip_prefs().unwrap();
    assert!(!prefs.intro);
    prefs.intro = true;
    c.set_skip_prefs(prefs).unwrap();
    assert!(c.skip_prefs().unwrap().intro);
}

#[tokio::test]
async fn subtitles_from_stream_and_addons_in_order() {
    let c = core();
    let subs_addon = |name: &'static str, body: serde_json::Value| async move {
        let s = MockServer::start().await;
        json(
            &s,
            "/manifest.json",
            serde_json::json!({
                "id": name, "version": "1", "name": name,
                "types": ["movie"], "idPrefixes": ["tt"], "resources": ["subtitles"]
            }),
        )
        .await;
        json(&s, "/subtitles/movie/tt1.json", body).await;
        s
    };
    let first = subs_addon(
        "First",
        serde_json::json!({"subtitles": [
            {"id": "1", "url": "https://subs.test/en.srt", "lang": "eng"},
            {"id": "2", "url": "file:///etc/passwd", "lang": "eng"},
            {"id": "3", "url": "https://subs.test/stream.srt", "lang": "eng"}
        ]}),
    )
    .await;
    let second = subs_addon(
        "Second",
        serde_json::json!({"subtitles": [{"url": "https://subs.test/fr.srt", "lang": "fre"}]}),
    )
    .await;
    // Installed second, so listed after First regardless of who answers first.
    c.install_addon(&first.uri()).await.unwrap();
    c.install_addon(&second.uri()).await.unwrap();
    // Asked for a title neither has: a 404 is just "none".
    assert!(c.subtitles("movie", "tt9", vec![]).await.unwrap().is_empty());

    let from_stream = vec![(
        "Stream".to_owned(),
        serde_json::from_value(serde_json::json!({"url": "https://subs.test/stream.srt", "lang": "eng"}))
            .unwrap(),
    )];
    let subs = c.subtitles("movie", "tt1", from_stream).await.unwrap();
    let got: Vec<_> = subs
        .iter()
        .map(|s| (s.addon_name.as_str(), s.url.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("Stream", "https://subs.test/stream.srt"),
            ("First", "https://subs.test/en.srt"),
            ("Second", "https://subs.test/fr.srt"),
        ],
        "stream subtitles first, duplicates and non-http links dropped"
    );

    let mut prefs = c.subtitle_prefs().unwrap();
    assert_eq!(prefs.language.as_deref(), Some("en"));
    prefs.auto_subtitles = true;
    prefs.scale = 1.25;
    c.set_subtitle_prefs(prefs.clone()).unwrap();
    assert_eq!(c.subtitle_prefs().unwrap(), prefs);
}

#[tokio::test]
async fn ratings_from_mdblist_are_cached() {
    let mdb = MockServer::start().await;
    let body = serde_json::json!({
        "ratings": [
            {"source": "letterboxd", "value": 4.3, "score": 86},
            {"source": "tomatoes", "value": 96},
            {"source": "imdb", "value": 9.5, "votes": 2400000}
        ]
    });
    // Key check, then one lookup for the show; the second ask is cached.
    Mock::given(path("/imdb/movie/tt0111161"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ratings": [{"source": "imdb", "value": 9.3}], "keywords": null
        })))
        .expect(1)
        .mount(&mdb)
        .await;
    Mock::given(path("/imdb/show/tt0903747"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(1)
        .mount(&mdb)
        .await;
    Mock::given(path("/imdb/movie/tt0000001"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(serde_json::json!({"error": "Daily API limit exceeded!"})),
        )
        .mount(&mdb)
        .await;

    let c = Core::in_memory_with(
        ClientConfig::default(),
        marquee_core::Services {
            mdblist_api: mdb.uri(),
            ..Default::default()
        },
    )
    .unwrap();
    // No key yet: nothing, and no request.
    assert_eq!(c.ratings("series", "tt0903747").await.unwrap(), None);
    assert!(c.mdblist_set_key("bad key!").await.is_err());
    let probe = c.mdblist_set_key("abcdefghijklmnopqrstuvwxy").await.unwrap();
    assert_eq!(probe[0].value, 9.3, "the key check shows real scores");
    assert!(c.mdblist_configured().unwrap());

    for _ in 0..2 {
        // An episode id rates its show.
        let r = c.ratings("series", "tt0903747:1:2").await.unwrap().unwrap();
        let sources: Vec<_> = r.iter().map(|r| r.source).collect();
        use marquee_core::RatingSource::*;
        assert_eq!(sources, vec![Letterboxd, Tomatoes, Imdb]);
        assert_eq!(r[0].value, 4.3);
    }
    assert_eq!(c.ratings("series", "mqblender").await.unwrap(), None);
    let err = c.ratings("movie", "tt0000001").await.unwrap_err().to_string();
    assert!(err.contains("daily limit"), "{err}");
}

#[tokio::test]
async fn diary_logs_finishes_once_and_supports_edits() {
    use marquee_core::{DiaryEdit, DiaryInput, ProgressUpdate};
    let c = core();
    let up = |video: &str, pos: f64| ProgressUpdate {
        video_id: video.into(),
        meta_id: "tt0903747".into(),
        kind: "series".into(),
        name: "Breaking Bad".into(),
        poster: None,
        background: None,
        season: Some(1),
        episode: Some(1),
        position: pos,
        duration: 3000.0,
        episode_title: Some("Pilot".into()),
    };
    // Halfway: nothing. Past the credits point: one entry. Again: nothing.
    assert!(c.save_progress(&up("tt0903747:1:1", 1500.0)).unwrap().is_none());
    let logged = c
        .save_progress(&up("tt0903747:1:1", 2900.0))
        .unwrap()
        .expect("logged on finish");
    assert_eq!(logged.episode_title.as_deref(), Some("Pilot"));
    assert_eq!(logged.runtime, Some(50));
    assert!(logged.auto && !logged.rewatch);
    assert!(c.save_progress(&up("tt0903747:1:1", 2950.0)).unwrap().is_none());
    // Watching from the start and finishing again the same day still doesn't duplicate.
    c.save_progress(&up("tt0903747:1:1", 100.0)).unwrap();
    assert!(c.save_progress(&up("tt0903747:1:1", 2990.0)).unwrap().is_none());

    // A film logged by hand last year, rated and noted.
    let last_year = 1_750_000_000_000; // June 2025
    let film = c
        .diary_add(DiaryInput {
            meta_id: "tt0111161".into(),
            kind: "movie".into(),
            name: "The Shawshank Redemption".into(),
            watched_at: Some(last_year),
            rating: Some(9),
            liked: true,
            note: Some("  Still perfect.  ".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(film.video_id, "tt0111161");
    assert_eq!(film.note.as_deref(), Some("Still perfect."));
    assert!(
        c.diary_add(DiaryInput {
            rating: Some(12),
            meta_id: "x".into(),
            name: "X".into(),
            ..Default::default()
        })
        .is_err()
    );

    let all = c.diary(None, None, 50).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].name, "Breaking Bad", "newest first");
    assert_eq!(c.diary(Some(2025), None, 50).unwrap().len(), 1);

    let edited = c
        .diary_update(
            logged.id,
            DiaryEdit {
                rating: Some(8),
                liked: true,
                note: Some("Great start".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!((edited.rating, edited.liked), (Some(8), true));
    assert_eq!(edited.watched_at, logged.watched_at, "date kept unless changed");

    let stats = c.diary_stats(None).unwrap();
    assert_eq!(
        (stats.entries, stats.films, stats.episodes, stats.shows),
        (2, 1, 1, 1)
    );
    assert_eq!(stats.average_rating, Some(4.3), "(4.5 + 4) / 2, rounded");
    assert_eq!(stats.years.len(), 2);
    assert_eq!(c.diary_for_title("tt0903747").unwrap().len(), 1);

    c.diary_delete(film.id).unwrap();
    assert_eq!(c.diary(None, None, 50).unwrap().len(), 1);
}
