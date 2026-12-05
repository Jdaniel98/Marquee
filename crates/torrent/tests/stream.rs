//! End to end, offline: one session seeds a file on localhost, the engine
//! downloads it from that peer, and an HTTP client reads byte ranges
//! through the engine's private server.

use std::time::Duration;

use librqbit::{
    AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, Session, SessionOptions,
};
use marquee_torrent::{Engine, EngineOptions, Request};

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("marquee-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn streams_a_file_from_a_local_seeder() {
    // librqbit always opens an IPv6 UDP socket for trackers. macOS and CI
    // runners have IPv6; some sandboxes don't, and there this can't run.
    if std::net::UdpSocket::bind("[::]:0").is_err() {
        // CI sets this so the test can't pass by skipping.
        assert!(
            std::env::var_os("MARQUEE_TORRENT_E2E").is_none(),
            "IPv6 sockets are required here"
        );
        eprintln!("skipped: no IPv6 sockets on this machine");
        return;
    }
    // A small "film": 3 MiB of deterministic bytes, plus a text file the
    // engine must not pick.
    let seed_dir = temp("seed");
    let movie_dir = seed_dir.join("Open Film");
    std::fs::create_dir_all(&movie_dir).unwrap();
    let data: Vec<u8> = (0..3 * 1024 * 1024u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    std::fs::write(movie_dir.join("open.film.2026.mp4"), &data).unwrap();
    std::fs::write(movie_dir.join("readme.txt"), b"not a video").unwrap();

    let offline = || SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ipv4_only: true,
        listen: Some(ListenerOptions {
            listen_addr: "127.0.0.1:0".parse().unwrap(),
            ipv4_only: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let seeder = Session::new_with_opts(seed_dir.clone(), offline()).await.unwrap();
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(2);
    let created = librqbit::create_torrent(
        &movie_dir,
        CreateTorrentOptions {
            name: Some("Open Film"),
            trackers: vec![],
            piece_length: Some(64 * 1024),
        },
        &spawner,
    )
    .await
    .unwrap();
    let info_hash = created.info_hash().as_string();
    seeder
        .add_torrent(
            AddTorrent::from_bytes(created.as_bytes().unwrap()),
            Some(AddTorrentOptions {
                output_folder: Some(movie_dir.to_string_lossy().into_owned()),
                overwrite: true,
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap()
        .wait_until_completed()
        .await
        .unwrap();
    let seeder_addr = seeder.listen_addr().expect("seeder listens");

    let engine = Engine::start(EngineOptions::new(temp("cache"))).await.unwrap();
    let opened = tokio::time::timeout(
        Duration::from_secs(60),
        engine.open(&Request {
            info_hash: info_hash.to_uppercase(),
            peers: vec![seeder_addr],
            ..Default::default()
        }),
    )
    .await
    .expect("opened in time")
    .unwrap();
    assert_eq!(
        opened.file_name, "open.film.2026.mp4",
        "the video, not the readme"
    );
    assert_eq!(opened.file_len, data.len() as u64);
    assert!(opened.url.starts_with("http://127.0.0.1:"));

    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    // A range in the middle, as the player asks when seeking.
    let res = http
        .get(&opened.url)
        .header("Range", "bytes=1000000-1065535")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 206);
    assert_eq!(
        res.headers()["content-range"].to_str().unwrap(),
        format!("bytes 1000000-1065535/{}", data.len())
    );
    assert_eq!(&res.bytes().await.unwrap()[..], &data[1_000_000..1_065_536]);
    // The whole file.
    let all = http.get(&opened.url).send().await.unwrap();
    assert_eq!(all.status(), 200);
    assert_eq!(&all.bytes().await.unwrap()[..], &data[..]);

    // Guessing the token gets nothing, and neither does another Host name.
    let base = opened.url.split("/s/").next().unwrap();
    assert_eq!(
        http.get(format!("{base}/s/0000/x.mp4"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let foreign = http
        .get(&opened.url)
        .header("Host", "evil.test")
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), 403);

    // Shared for AirPlay: reachable on the home-network listener with the
    // same token, while unshared tokens aren't.
    if let Ok(lan_url) = engine.share_on_lan(&opened).await {
        assert_ne!(lan_url, opened.url);
        let lan = http
            .get(&lan_url)
            .header("Range", "bytes=0-99")
            .send()
            .await
            .unwrap();
        assert_eq!(lan.status(), 206);
        assert_eq!(&lan.bytes().await.unwrap()[..], &data[..100]);
        let lan_base = lan_url.split("/s/").next().unwrap();
        assert_eq!(
            http.get(format!("{lan_base}/s/0000/x.mp4"))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
    }

    let stats = engine.stats(&opened.info_hash).expect("stats while open");
    assert_eq!(stats.file_len, data.len() as u64);
    assert!(stats.downloaded > 0);

    engine.close(&opened.info_hash).await;
    assert!(engine.stats(&opened.info_hash).is_none());
    assert_eq!(
        http.get(&opened.url).send().await.unwrap().status(),
        404,
        "closed streams stop serving"
    );
    assert!(engine.cache_size() > 0, "the download stays cached");
    assert!(engine.clear_cache() > 0);
    assert_eq!(engine.cache_size(), 0);
}
