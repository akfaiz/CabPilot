//! End-to-end tests of the LAN API over real TLS on loopback: pinning,
//! pairing, authentication, the telemetry stream, revocation and reconnect.

mod support;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use cabpilot_protocol::messages::{ControlsState, GameStatus, RouteStatus, StreamMessage};
use cabpilot_protocol::pairing_uri::PairingUri;
use companion_server::devices::MAX_DEVICES;
use companion_server::pairing::{ApprovalRequest, Approver, AutoApprove, AutoDeny, BoxFuture};
use companion_server::pairing_uri;
use futures_util::SinkExt as _;
use hyper::StatusCode;
use support::{Client, Harness, Socket, next_message};
use telemetry_ipc::input::{Button, HeapInput, InputReceiver};
use telemetry_ipc::region::{FrameReader, FrameWriter, HeapRegion};
use tokio_tungstenite::tungstenite::Message;

/// Never answers: the administrator walked away from the dialog.
struct NeverAnswers;

impl Approver for NeverAnswers {
    fn approve(&self, _request: ApprovalRequest) -> BoxFuture<bool> {
        Box::pin(std::future::pending())
    }
}

#[tokio::test]
async fn a_client_pinned_to_a_different_key_is_refused_and_sends_nothing() {
    let server = Harness::start(AutoApprove).await;
    let offer = server.pairing.create_offer();

    // An impostor on the same address presents some other key; here we model
    // the reverse: the app was given the wrong fingerprint.
    let wrong_pin = [7u8; 32];
    let client = Client::new(server.addr, wrong_pin);
    assert!(
        client.connect().await.is_err(),
        "the TLS handshake must fail"
    );
    let result = client
        .send(hyper::Method::GET, "/api/v1/server/info", None, None)
        .await;
    assert!(result.is_err());

    // Nothing reached the application layer: the secret is untouched.
    assert!(server.pairing.has_open_offer());
    assert!(server.registry.list().is_empty());
    let honest = server.client().pair(&offer.secret, "Tablet").await;
    assert_eq!(
        honest.status,
        StatusCode::OK,
        "the offer was still usable by the right client"
    );
}

#[tokio::test]
async fn server_info_is_minimal_and_needs_no_credential() {
    let server = Harness::start(AutoApprove).await;
    let reply = server.client().get("/api/v1/server/info", None).await;
    assert_eq!(reply.status, StatusCode::OK);
    let json = reply.json();
    assert_eq!(json["serverId"], server.identity.server_id());
    assert_eq!(json["apiMajor"], 1);
    assert_eq!(json["displayName"], "Test PC");
    let mut keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        ["apiMajor", "displayName", "schemaVersion", "serverId"],
        "no truck data, paths or secrets"
    );
    assert_eq!(reply.headers["cache-control"], "no-store");
}

#[tokio::test]
async fn the_qr_link_carries_everything_a_client_needs_and_pairing_works_from_it() {
    let server = Harness::start(AutoApprove).await;
    let offer = server.pairing.create_offer();
    let link = pairing_uri(&server.identity, "192.168.1.20", server.addr.port(), &offer).unwrap();

    // The app scans, parses, and connects with the pin from the link.
    let parsed = PairingUri::parse(&link).unwrap();
    assert_eq!(parsed.server_id, server.identity.server_id());
    assert_eq!(parsed.fingerprint, server.identity.fingerprint_text());
    assert_eq!(parsed.port, server.addr.port());

    let reply = server.client().pair(&parsed.secret, "Pixel Tablet").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let json = reply.json();
    let token = json["token"].as_str().unwrap();
    assert!(token.starts_with("cpt_"));
    assert_eq!(server.registry.list()[0].name, "Pixel Tablet");

    // The credential works, a missing or wrong one does not.
    let client = server.client();
    assert_eq!(
        client.get("/api/v1/game/status", Some(token)).await.status,
        StatusCode::OK
    );
    let anonymous = client.get("/api/v1/game/status", None).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!(anonymous.error_code(), "unauthorized");
    assert_eq!(anonymous.headers["www-authenticate"], "Bearer");
    let wrong = client
        .get(
            "/api/v1/game/status",
            Some("cpt_wrongwrongwrongwrongwrongwrongwrongwrongw"),
        )
        .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_pairing_secret_works_once_and_one_address_cannot_guess_on() {
    let server = Harness::start(AutoApprove).await;
    let client = server.client();

    let offer = server.pairing.create_offer();
    assert_eq!(
        client.pair(&offer.secret, "First").await.status,
        StatusCode::OK
    );
    let replay = client.pair(&offer.secret, "Second").await;
    assert_eq!(replay.status, StatusCode::FORBIDDEN);
    assert_eq!(replay.error_code(), "pairing_unavailable");
    assert_eq!(server.registry.list().len(), 1);

    server.pairing.create_offer();
    for _ in 0..3 {
        let guess = client.pair("definitely-not-the-secret", "Attacker").await;
        assert_eq!(guess.error_code(), "pairing_rejected");
    }
    let held_back = client.pair("definitely-not-the-secret", "Attacker").await;
    assert_eq!(held_back.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(held_back.error_code(), "too_many_requests");
    assert!(
        server.pairing.has_open_offer(),
        "one address cannot withdraw the offer of another"
    );
    assert_eq!(server.registry.list().len(), 1);
}

#[tokio::test]
async fn requests_without_a_credential_are_limited_for_each_address() {
    let server = Harness::start(AutoApprove).await;
    let (_, token) = server.pair_device("Tablet").await;
    let client = server.client();

    // Pairing was one of the thirty.
    for _ in 0..29 {
        let reply = client.get("/api/v1/server/info", None).await;
        assert_eq!(reply.status, StatusCode::OK);
    }
    let held_back = client.get("/api/v1/server/info", None).await;
    assert_eq!(held_back.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(held_back.error_code(), "too_many_requests");
    assert_eq!(
        client.pair("anything", "Tablet").await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    // A paired device is not held back.
    for _ in 0..40 {
        let reply = client.get("/api/v1/game/status", Some(&token)).await;
        assert_eq!(reply.status, StatusCode::OK);
    }
}

#[tokio::test]
async fn nobody_can_pair_while_no_offer_is_open() {
    let server = Harness::start(AutoApprove).await;
    let reply = server.client().pair("anything", "Tablet").await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.error_code(), "pairing_unavailable");
    assert!(server.registry.list().is_empty());
}

#[tokio::test]
async fn a_full_list_of_devices_is_not_reported_as_a_bad_code() {
    let server = Harness::start(AutoApprove).await;
    for i in 0..MAX_DEVICES {
        server.registry.add(&format!("Tablet {i}")).unwrap();
    }
    let offer = server.pairing.create_offer();
    let reply = server.client().pair(&offer.secret, "One more").await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.error_code(), "too_many_devices");
    assert_eq!(server.registry.list().len(), MAX_DEVICES);
}

#[tokio::test]
async fn a_denied_or_unanswered_approval_creates_no_device_and_burns_the_secret() {
    let server = Harness::start(AutoDeny).await;
    let offer = server.pairing.create_offer();
    let reply = server.client().pair(&offer.secret, "Tablet").await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.error_code(), "pairing_denied");
    assert!(server.registry.list().is_empty());
    assert_eq!(
        server
            .client()
            .pair(&offer.secret, "Tablet")
            .await
            .error_code(),
        "pairing_unavailable"
    );

    let silent = Harness::start_with(NeverAnswers, |options| {
        options.approval_timeout = Duration::from_millis(150)
    })
    .await;
    let offer = silent.pairing.create_offer();
    let reply = silent.client().pair(&offer.secret, "Tablet").await;
    assert_eq!(reply.error_code(), "pairing_denied");
    assert!(silent.registry.list().is_empty());
}

#[tokio::test]
async fn malformed_oversized_and_unknown_requests_get_structured_errors() {
    let server = Harness::start(AutoApprove).await;
    let client = server.client();

    let bad = client.post("/api/v1/pair", None, "{ not json").await;
    assert_eq!(
        (bad.status, bad.error_code().as_str()),
        (StatusCode::BAD_REQUEST, "bad_request")
    );
    let extra = client
        .post(
            "/api/v1/pair",
            None,
            r#"{"secret":"a","deviceName":"b","admin":true}"#,
        )
        .await;
    assert_eq!(extra.status, StatusCode::BAD_REQUEST);
    let empty_name = client
        .post("/api/v1/pair", None, r#"{"secret":"a","deviceName":"  "}"#)
        .await;
    assert_eq!(empty_name.status, StatusCode::BAD_REQUEST);
    let huge = client
        .post(
            "/api/v1/pair",
            None,
            &format!(r#"{{"secret":"{}","deviceName":"x"}}"#, "a".repeat(10_000)),
        )
        .await;
    assert_eq!(huge.status, StatusCode::PAYLOAD_TOO_LARGE);

    let missing = client.get("/api/v1/nothing", None).await;
    assert_eq!(
        (missing.status, missing.error_code().as_str()),
        (StatusCode::NOT_FOUND, "not_found")
    );
    // There is no admin surface on the LAN API.
    for path in [
        "/api/v1/devices",
        "/api/v1/pair/offer",
        "/api/v1/admin/revoke",
        "/api/v1/plugin/install",
    ] {
        assert_eq!(
            client.get(path, None).await.status,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
}

#[tokio::test]
async fn credentials_in_the_query_string_are_not_accepted() {
    let server = Harness::start(AutoApprove).await;
    let (_, token) = server.pair_device("Tablet").await;
    let client = server.client();
    for query in [
        format!("?token={token}"),
        format!("?access_token={token}"),
        format!("?authorization=Bearer%20{token}"),
    ] {
        let reply = client
            .get(&format!("/api/v1/game/status{query}"), None)
            .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{query}");
    }
}

#[tokio::test]
async fn refreshing_rotates_the_credential_and_tolerates_a_lost_response() {
    let server = Harness::start(AutoApprove).await;
    let (device_id, old) = server.pair_device("Tablet").await;
    let client = server.client();

    let refreshed = client.post("/api/v1/session/refresh", Some(&old), "").await;
    assert_eq!(refreshed.status, StatusCode::OK);
    let json = refreshed.json();
    assert_eq!(json["deviceId"], device_id.as_str());
    let new = json["token"].as_str().unwrap().to_owned();
    assert_ne!(new, old);

    // The response was "lost": the device still holds the old token, which still works...
    assert_eq!(
        client.get("/api/v1/game/status", Some(&old)).await.status,
        StatusCode::OK
    );
    // ...until the new token is used once.
    assert_eq!(
        client.get("/api/v1/game/status", Some(&new)).await.status,
        StatusCode::OK
    );
    assert_eq!(
        client.get("/api/v1/game/status", Some(&old)).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn snapshot_and_status_reflect_the_hub() {
    let server = Harness::start(AutoApprove).await;
    let (_, token) = server.pair_device("Tablet").await;
    let client = server.client();

    let status = client.get("/api/v1/game/status", Some(&token)).await.json();
    assert_eq!(status["status"], "disconnected");
    let snapshot = client
        .get("/api/v1/telemetry/snapshot", Some(&token))
        .await
        .json();
    assert_eq!(snapshot["gameStatus"], "disconnected");
    assert!(snapshot["position"].is_null() && snapshot["vehicle"]["speedMps"].is_null());
}

/// The whole pipeline: replay tool frames -> shared-memory region -> source
/// thread -> normalizer -> hub -> TLS WebSocket -> client.
#[tokio::test]
async fn the_stream_delivers_a_replayed_drive_at_no_more_than_20_hz() {
    use companion_server::telemetry::{SourceConfig, spawn_source};

    let server = Harness::start(AutoApprove).await;
    let (_, token) = server.pair_device("Tablet").await;

    let backing = Arc::new(HeapRegion::new());
    let mut writer = FrameWriter::initialize(Arc::clone(&backing), 21, u64::MAX);
    let reader_backing = Arc::clone(&backing);
    let _source = spawn_source(
        move || FrameReader::open(Arc::clone(&reader_backing)).ok(),
        Arc::clone(&server.hub),
        SourceConfig::default(),
    );

    let (_, records) = telemetry_replay::synthetic_drive(10);
    let expected: Vec<_> = records.iter().take(150).copied().collect();
    let drive = expected.clone();
    // 150 frames at 60 per second, about 2.5 s.
    let feeder = std::thread::spawn(move || {
        let stop = AtomicBool::new(false);
        telemetry_replay::replay(
            &mut writer,
            drive.into_iter().map(Ok),
            1.0,
            &stop,
            std::thread::sleep,
        )
        .unwrap();
    });

    let mut socket = server.client().websocket(Some(&token)).await.unwrap();
    let mut snapshots = Vec::new();
    let mut reports = Vec::new();
    let mut saw_hello = false;
    let started = tokio::time::Instant::now();
    while started.elapsed() < Duration::from_millis(3200) {
        match next_message(&mut socket, Duration::from_millis(400)).await {
            Some(StreamMessage::Hello {
                schema_version,
                server_id,
                guidance,
                ..
            }) => {
                assert!(guidance, "this server guides, and says so");
                assert_eq!(
                    (schema_version, server_id.as_str()),
                    (1, server.identity.server_id())
                );
                assert!(
                    snapshots.is_empty() && !saw_hello,
                    "hello comes first, once"
                );
                saw_hello = true;
            }
            Some(StreamMessage::GameStatus(report)) => reports.push(report),
            Some(StreamMessage::Snapshot(snapshot)) => {
                snapshots.push((started.elapsed(), snapshot))
            }
            Some(StreamMessage::Route(route)) => {
                assert_eq!(route.status, RouteStatus::Idle, "no destination, no route");
            }
            Some(StreamMessage::Controls { .. }) => {}
            Some(StreamMessage::Bye { reason }) => panic!("unexpected bye: {reason}"),
            None => {}
        }
    }
    feeder.join().unwrap();

    assert!(saw_hello);
    assert!(
        reports.iter().any(|r| r.status == GameStatus::Driving),
        "status changed to driving: {reports:?}"
    );

    // Rate: never more than 20 per second (plus the initial one and a little slack).
    let driving: Vec<_> = snapshots
        .iter()
        .filter(|(_, s)| s.game_status == GameStatus::Driving)
        .collect();
    assert!(
        driving.len() >= 20,
        "expected a steady stream, got {}",
        driving.len()
    );
    let span = (driving.last().unwrap().0 - driving.first().unwrap().0).as_secs_f64();
    let rate = (driving.len() - 1) as f64 / span;
    assert!(rate <= 22.0, "rate {rate:.1}/s exceeds 20 Hz");
    assert!(rate >= 10.0, "rate {rate:.1}/s is too low");

    // Order and content: sequences strictly increase and every state is what was recorded.
    assert!(
        driving
            .windows(2)
            .all(|pair| pair[1].1.sequence > pair[0].1.sequence)
    );
    let session = driving[0].1.session_id.clone();
    for (_, snapshot) in &driving {
        assert_eq!(snapshot.session_id, session);
        let record = &expected[snapshot.sequence as usize - 1];
        let position = snapshot.position.expect("pose is valid in the drive");
        assert!((position.x - record.frame.position_x).abs() < 1e-6);
        assert!((position.z - record.frame.position_z).abs() < 1e-6);
        assert!(
            (position.heading_rad - f64::from(record.frame.heading_turns) * std::f64::consts::TAU)
                .abs()
                < 1e-5
        );
        assert_eq!(snapshot.vehicle.speed_mps, Some(record.frame.speed_mps));
        assert_eq!(
            snapshot.navigation.remaining_distance_m, None,
            "navigation was never provided"
        );
    }
}

#[tokio::test]
async fn a_stream_without_a_valid_credential_does_not_upgrade() {
    let server = Harness::start(AutoApprove).await;
    let client = server.client();
    assert!(client.websocket(None).await.is_err());
    assert!(
        client
            .websocket(Some("cpt_wrongwrongwrongwrongwrongwrongwrongwrongw"))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn revoking_a_device_closes_its_stream_and_blocks_reconnecting() {
    let server = Harness::start(AutoApprove).await;
    let (device_id, token) = server.pair_device("Tablet").await;
    let (_, other_token) = server.pair_device("Phone").await;
    let client = server.client();

    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let mut other = client.websocket(Some(&other_token)).await.unwrap();
    assert!(matches!(
        next_message(&mut socket, Duration::from_secs(2)).await,
        Some(StreamMessage::Hello { .. })
    ));
    assert!(matches!(
        next_message(&mut other, Duration::from_secs(2)).await,
        Some(StreamMessage::Hello { .. })
    ));

    server.registry.revoke(&device_id).unwrap();

    let mut saw_bye = false;
    let mut received = Vec::new();
    while let Some(message) = next_message(&mut socket, Duration::from_secs(2)).await {
        received.push(format!("{message:?}").chars().take(60).collect::<String>());
        if let StreamMessage::Bye { reason } = message {
            assert_eq!(reason, "revoked");
            saw_bye = true;
        }
    }
    assert!(
        saw_bye,
        "the revoked device was told why; it received: {received:?}"
    );
    assert_eq!(
        client.get("/api/v1/game/status", Some(&token)).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert!(client.websocket(Some(&token)).await.is_err());

    // The other device is unaffected.
    assert_eq!(
        client
            .get("/api/v1/game/status", Some(&other_token))
            .await
            .status,
        StatusCode::OK
    );
    assert!(other.send(Message::Ping(Vec::new().into())).await.is_ok());
}

#[tokio::test]
async fn the_number_of_open_streams_is_limited() {
    let server = Harness::start_with(AutoApprove, |options| options.max_streams = 1).await;
    let (_, token) = server.pair_device("Tablet").await;
    let client = server.client();

    let mut first = client.websocket(Some(&token)).await.unwrap();
    assert!(matches!(
        next_message(&mut first, Duration::from_secs(2)).await,
        Some(StreamMessage::Hello { .. })
    ));
    assert!(
        client.websocket(Some(&token)).await.is_err(),
        "the second stream is refused"
    );

    first.close(None).await.unwrap();
    drop(first);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        client.websocket(Some(&token)).await.is_ok(),
        "the slot is free again after closing"
    );
}

#[tokio::test]
async fn pairing_survives_a_server_restart_with_the_same_identity() {
    let mut first = Harness::start(AutoApprove).await;
    let (device_id, token) = first.pair_device("Tablet").await;
    let (dir, pin, server_id) = (
        first.dir.clone(),
        first.identity.fingerprint(),
        first.identity.server_id().to_owned(),
    );
    first.stop().await;
    // Keep the directory: `first` would delete it on drop.
    std::mem::forget(first);

    let mut second = Harness::start_in(dir, AutoApprove, |_| {}).await;
    assert_eq!(
        second.identity.fingerprint(),
        pin,
        "same key, so the app's pin still holds"
    );
    assert_eq!(second.identity.server_id(), server_id);
    // The old address may differ (new random port); the credential does not.
    let client = Client::new(second.addr, pin);
    assert_eq!(
        client.get("/api/v1/game/status", Some(&token)).await.status,
        StatusCode::OK
    );
    assert_eq!(second.registry.list()[0].id, device_id);
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    assert!(matches!(
        next_message(&mut socket, Duration::from_secs(2)).await,
        Some(StreamMessage::Hello { .. })
    ));
    second.stop().await;
}

#[tokio::test]
async fn shutdown_closes_open_streams() {
    let mut server = Harness::start(AutoApprove).await;
    let (_, token) = server.pair_device("Tablet").await;
    let mut socket = server.client().websocket(Some(&token)).await.unwrap();
    assert!(matches!(
        next_message(&mut socket, Duration::from_secs(2)).await,
        Some(StreamMessage::Hello { .. })
    ));
    tokio::time::timeout(Duration::from_secs(5), server.stop())
        .await
        .expect("shutdown must not hang on open streams");
    assert!(
        server.client().connect().await.is_err(),
        "nothing listens any more"
    );
    // Whatever was already queued (the initial states) may still
    // arrive, but then the stream must end instead of staying open.
    let mut pending = 0;
    while next_message(&mut socket, Duration::from_secs(2))
        .await
        .is_some()
    {
        pending += 1;
        assert!(pending <= 4, "the stream keeps delivering after shutdown");
    }
}

/// The plugin's end of the button box in a game that drives.
struct ButtonGame(InputReceiver<Arc<HeapInput>>);

impl ButtonGame {
    fn start(server: &Harness) -> Self {
        let mut snapshot = companion_server::telemetry::disconnected_snapshot(1);
        snapshot.game_status = GameStatus::Driving;
        snapshot.session_id = "run-1".into();
        server.hub.publish(snapshot);
        let now = std::time::Instant::now();
        let receiver = InputReceiver::initialize(Arc::clone(&server.buttons), 1, now);
        receiver.set_active(true);
        Self(receiver)
    }

    /// Play frames until `count` events came or `wait` is over.
    async fn events(&mut self, count: usize, wait: Duration) -> Vec<(Button, bool)> {
        let until = std::time::Instant::now() + wait;
        let mut told = Vec::new();
        while told.len() < count && std::time::Instant::now() < until {
            let now = std::time::Instant::now();
            self.0.begin_frame(false, now);
            while let Some((at, down)) = self.0.next_event(now) {
                told.push((Button::ALL[at as usize], down));
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        told
    }
}

async fn wait_for_controls(socket: &mut Socket, wanted: ControlsState) {
    let until = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < until {
        if let Some(StreamMessage::Controls { state }) =
            next_message(socket, Duration::from_secs(2)).await
            && state == wanted
        {
            return;
        }
    }
    panic!("the button box never became {wanted:?}");
}

async fn act(socket: &mut Socket, button: &str, action: &str) {
    let text = serde_json::json!({"type": "controls.input", "button": button, "action": action});
    socket
        .send(Message::Text(text.to_string().into()))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_device_presses_buttons_and_they_are_let_go_when_it_leaves() {
    let server = Harness::start(AutoApprove).await;
    let (_, token) = server.pair_device("Tablet").await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    wait_for_controls(&mut socket, ControlsState::NoGame).await;
    let mut game = ButtonGame::start(&server);
    wait_for_controls(&mut socket, ControlsState::Ready).await;

    // Unknown buttons and messages do nothing and end nothing.
    act(&mut socket, "quickload", "press").await;
    socket.send(Message::Text("not json".into())).await.unwrap();
    act(&mut socket, "horn", "press").await;
    assert_eq!(
        game.events(1, Duration::from_secs(2)).await,
        [(Button::Horn, true)]
    );
    act(&mut socket, "horn", "release").await;
    assert_eq!(
        game.events(1, Duration::from_secs(2)).await,
        [(Button::Horn, false)]
    );

    // The connection breaks with a finger on the horn.
    act(&mut socket, "horn", "press").await;
    assert_eq!(game.events(1, Duration::from_secs(2)).await.len(), 1);
    drop(socket);
    assert_eq!(
        game.events(1, Duration::from_secs(2)).await,
        [(Button::Horn, false)]
    );
}

#[tokio::test]
async fn revoking_and_switching_off_let_go_of_the_buttons() {
    let server = Harness::start(AutoApprove).await;
    let (device_id, token) = server.pair_device("Tablet").await;
    let (_, other_token) = server.pair_device("Phone").await;
    let client = server.client();
    let mut game = ButtonGame::start(&server);
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let mut other = client.websocket(Some(&other_token)).await.unwrap();
    wait_for_controls(&mut socket, ControlsState::Ready).await;
    wait_for_controls(&mut other, ControlsState::Ready).await;

    act(&mut socket, "horn", "press").await;
    assert_eq!(game.events(1, Duration::from_secs(2)).await.len(), 1);
    server.registry.revoke(&device_id).unwrap();
    assert_eq!(
        game.events(1, Duration::from_secs(2)).await,
        [(Button::Horn, false)]
    );

    act(&mut other, "beacon", "press").await;
    assert_eq!(game.events(1, Duration::from_secs(2)).await.len(), 1);
    server.controls.set_enabled(false).unwrap();
    assert_eq!(
        game.events(1, Duration::from_secs(2)).await,
        [(Button::Beacon, false)]
    );
    wait_for_controls(&mut other, ControlsState::Off).await;
    act(&mut other, "beacon", "press").await;
    assert_eq!(game.events(1, Duration::from_millis(300)).await, []);
}
