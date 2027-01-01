//! Map downloads over real TLS on loopback: the list, the manifest, the
//! package with ranges and validators, what the catalog refuses to list, and
//! the limit on simultaneous downloads.

mod support;

use std::fs;
use std::path::Path;
use std::time::Duration;

use companion_server::pairing::AutoApprove;
use hyper::StatusCode;
use sha2::{Digest as _, Sha256};
use support::Harness;

const MAP_ID: &str = "blake3:0123abcd";

/// Bytes that are not text and do not repeat, so a wrong slice shows.
fn package_bytes(len: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_7f4a_7c15_u64;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

fn manifest_json(map_id: &str, bytes: &[u8]) -> String {
    serde_json::json!({
        "schemaVersion": 1,
        "mapId": map_id,
        "game": "ets2",
        "module": "europe",
        "sourceMapId": format!("blake3:source-{map_id}"),
        "layerSchemaRevision": support::LAYER_REVISION,
        "profile": { "id": "416C6578", "name": "Alex" },
        "packageSize": bytes.len(),
        "sha256": hex(&Sha256::digest(bytes)),
    })
    .to_string()
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Publish a map the way `map-build` does: `.pmtiles` beside `.pmtiles.manifest.json`.
fn publish(dir: &Path, name: &str, map_id: &str, bytes: &[u8]) {
    let maps = dir.join("maps");
    fs::create_dir_all(&maps).unwrap();
    fs::write(maps.join(format!("{name}.pmtiles")), bytes).unwrap();
    fs::write(
        maps.join(format!("{name}.pmtiles.manifest.json")),
        manifest_json(map_id, bytes),
    )
    .unwrap();
}

fn package_path(map_id: &str) -> String {
    format!("/api/v1/maps/{map_id}/package")
}

async fn started() -> (Harness, String) {
    let server = Harness::start(AutoApprove).await;
    let (_, token) = server.pair_device("Tablet").await;
    (server, token)
}

#[tokio::test]
async fn maps_need_a_paired_device() {
    let (server, _) = started().await;
    publish(&server.dir, "eu", MAP_ID, &package_bytes(1000));
    let client = server.client();
    for path in [
        "/api/v1/maps".to_owned(),
        format!("/api/v1/maps/{MAP_ID}/manifest"),
        package_path(MAP_ID),
    ] {
        let reply = client.get(&path, None).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{path}");
        let reply = client.get(&path, Some("not-a-token")).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn the_list_is_empty_without_a_maps_folder_and_names_what_is_published() {
    let (server, token) = started().await;
    let client = server.client();
    let reply = client.get("/api/v1/maps", Some(&token)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["maps"], serde_json::json!([]));

    let bytes = package_bytes(5000);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    let reply = client.get("/api/v1/maps", Some(&token)).await;
    let maps = reply.json()["maps"].clone();
    assert_eq!(maps.as_array().unwrap().len(), 1);
    assert_eq!(maps[0]["mapId"], MAP_ID);
    assert_eq!(maps[0]["game"], "ets2");
    assert_eq!(maps[0]["packageSize"], 5000);
    assert_eq!(maps[0]["sha256"], hex(&Sha256::digest(&bytes)));
    assert!(
        !reply.body.contains(&*server.dir.to_string_lossy()),
        "the list leaks a path: {}",
        reply.body
    );
}

#[tokio::test]
async fn the_list_says_when_a_map_was_built_and_whether_it_has_to_be_built_again() {
    let (server, token) = started().await;
    let bytes = package_bytes(500);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    let listed = async || {
        let reply = server.client().get("/api/v1/maps", Some(&token)).await;
        reply.json()["maps"][0].clone()
    };
    let map = listed().await;
    assert_eq!(map["outdated"], false);
    let maps = server.dir.join("maps");
    let written = fs::metadata(maps.join("eu.pmtiles"))
        .and_then(|meta| meta.modified())
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    assert_eq!(
        u128::from(map["builtMs"].as_u64().unwrap()),
        written.as_millis()
    );

    // Layers of another revision, or none named: this version would build them anew.
    let other = manifest_json(MAP_ID, &bytes).replace(
        &format!("\"layerSchemaRevision\":{}", support::LAYER_REVISION),
        "\"layerSchemaRevision\":1",
    );
    fs::write(maps.join("eu.pmtiles.manifest.json"), other).unwrap();
    assert_eq!(listed().await["outdated"], true);
}

#[tokio::test]
async fn the_manifest_is_served_as_the_builder_wrote_it() {
    let (server, token) = started().await;
    let bytes = package_bytes(2000);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    let reply = server
        .client()
        .get(&format!("/api/v1/maps/{MAP_ID}/manifest"), Some(&token))
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, manifest_json(MAP_ID, &bytes));
    assert_eq!(reply.headers["content-type"], "application/json");
}

#[tokio::test]
async fn the_whole_package_arrives_byte_for_byte_with_its_validator() {
    let (server, token) = started().await;
    let bytes = package_bytes(300_000);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    let reply = server
        .client()
        .get(&package_path(MAP_ID), Some(&token))
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.bytes, bytes);
    assert_eq!(
        reply.headers["etag"],
        format!("\"{}\"", hex(&Sha256::digest(&bytes)))
    );
    assert_eq!(reply.headers["accept-ranges"], "bytes");
    assert_eq!(reply.headers["content-length"], "300000");
}

#[tokio::test]
async fn a_range_returns_exactly_those_bytes() {
    let (server, token) = started().await;
    let bytes = package_bytes(100_000);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    let client = server.client();
    let get = |range: &'static str| {
        let client = client.clone();
        let token = token.clone();
        async move {
            client
                .get_with(&package_path(MAP_ID), &token, &[("range", range)])
                .await
        }
    };

    let reply = get("bytes=10-99").await;
    assert_eq!(reply.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(reply.bytes, bytes[10..100]);
    assert_eq!(reply.headers["content-range"], "bytes 10-99/100000");
    assert_eq!(reply.headers["content-length"], "90");

    let reply = get("bytes=99000-").await;
    assert_eq!(reply.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(reply.bytes, bytes[99_000..]);
    assert_eq!(reply.headers["content-range"], "bytes 99000-99999/100000");

    let reply = get("bytes=-250").await;
    assert_eq!(reply.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(reply.bytes, bytes[99_750..]);

    // Past the end is cut to the end; one byte is allowed.
    let reply = get("bytes=99999-5000000").await;
    assert_eq!(reply.bytes, bytes[99_999..]);
    let reply = get("bytes=0-0").await;
    assert_eq!(reply.bytes, bytes[..1]);
}

#[tokio::test]
async fn a_range_outside_the_package_is_refused_and_odd_ranges_send_everything() {
    let (server, token) = started().await;
    let bytes = package_bytes(1000);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    let client = server.client();
    let path = package_path(MAP_ID);
    let get = async |range: &str| client.get_with(&path, &token, &[("range", range)]).await;

    let reply = get("bytes=1000-").await;
    assert_eq!(reply.status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(reply.headers["content-range"], "bytes */1000");
    assert_eq!(reply.error_code(), "range_not_satisfiable");
    assert_eq!(
        get("bytes=5000-6000").await.status,
        StatusCode::RANGE_NOT_SATISFIABLE
    );

    for odd in [
        "bytes=1-2,5-6",
        "items=0-9",
        "bytes=9-3",
        "bytes=a-b",
        "garbage",
    ] {
        let reply = get(odd).await;
        assert_eq!(reply.status, StatusCode::OK, "{odd}");
        assert_eq!(reply.bytes, bytes, "{odd}");
    }
}

#[tokio::test]
async fn a_resume_is_honoured_only_for_the_same_package() {
    let (server, token) = started().await;
    let bytes = package_bytes(10_000);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    let client = server.client();
    let tag = format!("\"{}\"", hex(&Sha256::digest(&bytes)));

    let reply = client
        .get_with(
            &package_path(MAP_ID),
            &token,
            &[("range", "bytes=4000-"), ("if-range", &tag)],
        )
        .await;
    assert_eq!(reply.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(reply.bytes, bytes[4000..]);

    // The client's partial file is of an older build: send the new one whole.
    let stale = format!("\"{}\"", "0".repeat(64));
    let reply = client
        .get_with(
            &package_path(MAP_ID),
            &token,
            &[("range", "bytes=4000-"), ("if-range", &stale)],
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.bytes, bytes);
}

#[tokio::test]
async fn an_unchanged_package_is_not_sent_again() {
    let (server, token) = started().await;
    let bytes = package_bytes(10_000);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    let tag = format!("\"{}\"", hex(&Sha256::digest(&bytes)));
    let reply = server
        .client()
        .get_with(&package_path(MAP_ID), &token, &[("if-none-match", &tag)])
        .await;
    assert_eq!(reply.status, StatusCode::NOT_MODIFIED);
    assert!(reply.bytes.is_empty());
    assert_eq!(reply.headers["etag"], tag);
}

#[tokio::test]
async fn an_id_is_only_ever_a_choice_among_listed_maps_never_a_path() {
    let (server, token) = started().await;
    publish(&server.dir, "eu", MAP_ID, &package_bytes(1000));
    // A file next to the maps folder that must stay unreachable.
    fs::write(server.dir.join("secret.pmtiles"), b"top secret").unwrap();
    fs::write(
        server.dir.join("secret.pmtiles.manifest.json"),
        manifest_json("blake3:secret", b"top secret"),
    )
    .unwrap();
    let client = server.client();
    for id in [
        "blake3:other",
        "..%2Fsecret",
        "..%2F..%2Fsecret",
        "%2E%2E%2Fsecret",
        "..%5Csecret",
        "eu",
        "eu.pmtiles",
        "blake3:secret",
        "",
        "%00",
    ] {
        for tail in ["manifest", "package"] {
            let reply = client
                .get(&format!("/api/v1/maps/{id}/{tail}"), Some(&token))
                .await;
            assert!(
                matches!(reply.status, StatusCode::NOT_FOUND),
                "{id}/{tail} answered {}",
                reply.status
            );
            assert!(!reply.body.contains("top secret"), "{id}/{tail}");
        }
    }
}

#[tokio::test]
async fn the_catalog_lists_only_whole_consistent_maps() {
    let (server, token) = started().await;
    let maps = server.dir.join("maps");
    fs::create_dir_all(&maps).unwrap();
    let good = package_bytes(3000);
    publish(&server.dir, "good", "blake3:good", &good);

    // A package cut short after its manifest was written.
    let cut = package_bytes(3000);
    publish(&server.dir, "cut", "blake3:cut", &cut);
    fs::write(maps.join("cut.pmtiles"), &cut[..1000]).unwrap();
    // A build still in progress: the partial file has no manifest yet.
    fs::write(maps.join("busy.pmtiles.partial"), b"half").unwrap();
    // A package with no manifest, a manifest with no package.
    fs::write(maps.join("orphan.pmtiles"), &good).unwrap();
    fs::write(
        maps.join("lost.pmtiles.manifest.json"),
        manifest_json("blake3:lost", &good),
    )
    .unwrap();
    // Manifests that are damaged, wrong, or hostile.
    fs::write(maps.join("junk.pmtiles"), &good).unwrap();
    fs::write(maps.join("junk.pmtiles.manifest.json"), "{not json").unwrap();
    for (name, patch) in [
        ("shorthash", serde_json::json!({"sha256": "abc"})),
        ("upperhash", serde_json::json!({"sha256": "A".repeat(64)})),
        ("noid", serde_json::json!({"mapId": ""})),
        ("ctlid", serde_json::json!({"mapId": "bad\nid"})),
        ("longid", serde_json::json!({"mapId": "x".repeat(500)})),
        ("wrongsize", serde_json::json!({"packageSize": 99})),
    ] {
        fs::write(maps.join(format!("{name}.pmtiles")), &good).unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_str(&manifest_json(&format!("blake3:{name}"), &good)).unwrap();
        for (key, value) in patch.as_object().unwrap() {
            manifest[key] = value.clone();
        }
        fs::write(
            maps.join(format!("{name}.pmtiles.manifest.json")),
            manifest.to_string(),
        )
        .unwrap();
    }
    // A manifest far larger than any real one.
    fs::write(maps.join("huge.pmtiles"), &good).unwrap();
    fs::write(
        maps.join("huge.pmtiles.manifest.json"),
        format!("{} ", manifest_json("blake3:huge", &good)).repeat(5000),
    )
    .unwrap();

    let reply = server.client().get("/api/v1/maps", Some(&token)).await;
    let ids: Vec<_> = reply.json()["maps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["mapId"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, ["blake3:good"], "{}", reply.body);
}

#[tokio::test]
async fn a_package_replaced_after_listing_is_not_served_as_the_old_one() {
    let (server, token) = started().await;
    let bytes = package_bytes(4000);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    // The manifest still says 4000 bytes; the file now has other content of
    // another length.
    fs::write(
        server.dir.join("maps").join("eu.pmtiles"),
        package_bytes(3000),
    )
    .unwrap();
    let reply = server
        .client()
        .get(&package_path(MAP_ID), Some(&token))
        .await;
    // The catalog notices the size no longer matches, so the map is gone.
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_slow_download_holds_a_slot_and_a_finished_one_frees_it() {
    use http_body_util::BodyExt as _;
    use hyper::Request;
    use hyper::client::conn::http1;
    use hyper_util::rt::TokioIo;

    let mut server = Harness::start_with(AutoApprove, |o| o.max_downloads = 1).await;
    let (_, token) = server.pair_device("Tablet").await;
    let bytes = package_bytes(16 * 1024 * 1024);
    publish(&server.dir, "eu", MAP_ID, &bytes);
    let client = server.client();

    // Start a download and read none of it, so the server cannot finish.
    let tls = client.connect().await.unwrap();
    let (mut sender, connection) = http1::handshake(TokioIo::new(tls)).await.unwrap();
    tokio::spawn(connection);
    let request = Request::builder()
        .uri(package_path(MAP_ID))
        .header("host", "cabpilot.local")
        .header("authorization", format!("Bearer {token}"))
        .body(String::new())
        .unwrap();
    let response = sender.send_request(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let second = client.get(&package_path(MAP_ID), Some(&token)).await;
    assert_eq!(second.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(second.error_code(), "too_many_downloads");
    // Other requests are not held up by it.
    assert_eq!(
        client.get("/api/v1/maps", Some(&token)).await.status,
        StatusCode::OK
    );

    // Reading it to the end frees the slot.
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body.len(), bytes.len());
    drop(sender);
    let mut status = StatusCode::SERVICE_UNAVAILABLE;
    for _ in 0..50 {
        status = client
            .get_with(&package_path(MAP_ID), &token, &[("range", "bytes=0-9")])
            .await
            .status;
        if status != StatusCode::SERVICE_UNAVAILABLE {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    server.stop().await;
}

#[tokio::test]
async fn a_client_that_hangs_up_mid_download_frees_its_slot() {
    use hyper::Request;
    use hyper::client::conn::http1;
    use hyper_util::rt::TokioIo;

    let mut server = Harness::start_with(AutoApprove, |o| o.max_downloads = 1).await;
    let (_, token) = server.pair_device("Tablet").await;
    publish(&server.dir, "eu", MAP_ID, &package_bytes(16 * 1024 * 1024));
    let client = server.client();

    let tls = client.connect().await.unwrap();
    let (mut sender, connection) = http1::handshake(TokioIo::new(tls)).await.unwrap();
    let task = tokio::spawn(connection);
    let request = Request::builder()
        .uri(package_path(MAP_ID))
        .header("host", "cabpilot.local")
        .header("authorization", format!("Bearer {token}"))
        .body(String::new())
        .unwrap();
    let response = sender.send_request(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    // Hang up with most of the body unread.
    drop(response);
    drop(sender);
    task.abort();

    let mut status = StatusCode::SERVICE_UNAVAILABLE;
    for _ in 0..100 {
        status = client
            .get_with(&package_path(MAP_ID), &token, &[("range", "bytes=0-9")])
            .await
            .status;
        if status != StatusCode::SERVICE_UNAVAILABLE {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        status,
        StatusCode::PARTIAL_CONTENT,
        "the slot was never released"
    );
    server.stop().await;
}

#[tokio::test]
async fn a_package_is_listed_with_its_schema_version_and_served_byte_for_byte() {
    let (server, token) = started().await;
    let bytes = package_bytes(150_000);
    publish(&server.dir, "eu", "blake3:vector", &bytes);
    let client = server.client();
    let reply = client.get("/api/v1/maps", Some(&token)).await;
    let maps = reply.json()["maps"].clone();
    assert_eq!(maps.as_array().unwrap().len(), 1, "{}", reply.body);
    assert_eq!(maps[0]["mapId"], "blake3:vector");
    assert_eq!(maps[0]["schemaVersion"], 1);
    assert_eq!(maps[0]["packageSize"], 150_000);
    assert_eq!(maps[0]["sha256"], hex(&Sha256::digest(&bytes)));
    assert!(!reply.body.contains("pmtiles"), "no file name in the list");

    // The manifest as written, and the package byte for byte, with ranges.
    let reply = client
        .get("/api/v1/maps/blake3:vector/manifest", Some(&token))
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["schemaVersion"], 1);
    let path = package_path("blake3:vector");
    let reply = client.get(&path, Some(&token)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.bytes, bytes);
    assert_eq!(
        reply.headers["etag"],
        format!("\"{}\"", hex(&Sha256::digest(&bytes)))
    );
    let reply = client
        .get_with(&path, &token, &[("range", "bytes=1000-1999")])
        .await;
    assert_eq!(reply.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(reply.bytes, bytes[1000..2000]);
    assert_eq!(reply.headers["content-range"], "bytes 1000-1999/150000");
}

#[tokio::test]
async fn only_a_pmtiles_package_of_the_one_version_is_listed() {
    let (server, token) = started().await;
    let maps = server.dir.join("maps");
    fs::create_dir_all(&maps).unwrap();
    let good = package_bytes(3000);
    publish(&server.dir, "good", "blake3:good", &good);

    let with_version = |id: &str, version: Option<u64>| {
        let mut manifest: serde_json::Value =
            serde_json::from_str(&manifest_json(id, &good)).unwrap();
        match version {
            Some(v) => manifest["schemaVersion"] = v.into(),
            None => {
                manifest.as_object_mut().unwrap().remove("schemaVersion");
            }
        }
        manifest.to_string()
    };
    // Another kind of file, and another or no version.
    for (file, id, version) in [
        ("raw.bin", "blake3:raw", Some(1)),
        ("v0.pmtiles", "blake3:v0", Some(0)),
        ("nov.pmtiles", "blake3:nov", None),
        ("v2.pmtiles", "blake3:v2", Some(2)),
    ] {
        fs::write(maps.join(file), &good).unwrap();
        fs::write(
            maps.join(format!("{file}.manifest.json")),
            with_version(id, version),
        )
        .unwrap();
    }
    let mut text: serde_json::Value =
        serde_json::from_str(&with_version("blake3:txt", Some(1))).unwrap();
    text["schemaVersion"] = "1".into();
    fs::write(maps.join("txt.pmtiles"), &good).unwrap();
    fs::write(maps.join("txt.pmtiles.manifest.json"), text.to_string()).unwrap();
    // A build in progress, and stray side files, are never packages.
    for file in [
        "busy.pmtiles.partial",
        "good.pmtiles-journal",
        "good.pmtiles.tiles.partial",
    ] {
        fs::write(maps.join(file), b"half").unwrap();
    }
    // A manifest whose package is another suffix, even with a good manifest.
    fs::write(
        maps.join("odd.pmtiles.manifest.json"),
        with_version("blake3:odd", Some(1)),
    )
    .unwrap();
    fs::write(maps.join("odd.pmtiles2"), &good).unwrap();
    fs::write(
        maps.join("raw.pmtiles.manifest.json"),
        with_version("blake3:bin", Some(1)),
    )
    .unwrap();

    let reply = server.client().get("/api/v1/maps", Some(&token)).await;
    let ids: Vec<_> = reply.json()["maps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["mapId"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, ["blake3:good"], "{}", reply.body);
}
