//! The companion service end to end, headless: a real server on loopback, a
//! real pinned-TLS client, no UI. This is the whole of what the desktop app
//! does with it, minus the drawing.

// The pinned client is shared with the server crate's own tests.
#[path = "../../companion-server/tests/support/mod.rs"]
#[allow(unreachable_pub)]
mod support;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use base64::Engine as _;
use cabpilot_protocol::pairing_uri::PairingUri;
use companion_server::tls::BindPolicy;
use companion_service::{
    AdminApi, AdminStatus, CompanionService, Game, PairingEnd, PairingState, ServerProblem,
    ServerState, ServiceConfig,
};
use hyper::StatusCode;
use support::Client;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "cabpilot-service-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn config(dir: &TempDir) -> ServiceConfig {
    ServiceConfig::new(&dir.0)
        .display_name("Test PC")
        .bind(BindPolicy::Loopback)
        .port(0)
        .game_telemetry(false)
        .announce(false)
        .unprotected_key_for_tests()
        .network_poll(Duration::from_millis(100))
}

fn wait_for<T>(
    service: &CompanionService,
    what: &str,
    mut check: impl FnMut(&AdminStatus) -> Option<T>,
) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let status = service.status();
        if let Some(found) = check(&status) {
            return found;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: {status:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn running_port(service: &CompanionService) -> u16 {
    wait_for(service, "the server to run", |status| match status.server {
        ServerState::Running { port, .. } => Some(port),
        _ => None,
    })
}

fn client_for(link: &str, port: u16) -> (Client, PairingUri) {
    let parsed = PairingUri::parse(link).unwrap();
    let pin: [u8; 32] = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&parsed.fingerprint)
        .unwrap()
        .try_into()
        .unwrap();
    (
        Client::new(SocketAddr::from((Ipv4Addr::LOCALHOST, port)), pin),
        parsed,
    )
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn showing_link(service: &CompanionService) -> String {
    match service.status().pairing {
        PairingState::Showing(code) => code.link().to_owned(),
        other => panic!("expected a code on offer, got {other:?}"),
    }
}

#[test]
fn it_starts_listening_and_reports_it() {
    let dir = TempDir::new("start");
    let service = CompanionService::start(config(&dir)).unwrap();
    let port = running_port(&service);
    let status = service.status();
    assert!(status.server_running());
    assert_ne!(port, 0);
    assert!(status.devices.is_empty());
    assert_eq!(status.connected_devices, 0);
    assert_eq!(status.pairing, PairingState::Idle);
}

#[test]
fn a_device_pairs_after_the_administrator_allows_it_and_then_shows_in_the_list() {
    let dir = TempDir::new("pair");
    let service = CompanionService::start(config(&dir)).unwrap();
    let port = running_port(&service);
    service.begin_pairing(None).unwrap();
    let (client, parsed) = client_for(&showing_link(&service), port);
    assert_eq!(parsed.server_id, service.server_id());

    // The device asks; the request waits for the administrator.
    let pairing = std::thread::spawn(move || block_on(client.pair(&parsed.secret, "Pixel Tablet")));
    let prompt = wait_for(&service, "the approval prompt", |s| s.approval.clone());
    assert_eq!(prompt.device_name, "Pixel Tablet");
    assert!(prompt.peer.is_loopback());
    // While a device waits, the code is still reported as in use rather than expired or lost.
    assert!(matches!(service.status().pairing, PairingState::Showing(_)));

    assert!(service.answer_approval(prompt.id, true));
    let reply = pairing.join().unwrap();
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);

    let status = wait_for(&service, "the device list", |s| {
        (!s.devices.is_empty()).then(|| s.clone())
    });
    assert_eq!(status.devices[0].name, "Pixel Tablet");
    assert!(status.approval.is_none());
    assert_eq!(
        status.pairing,
        PairingState::Ended(PairingEnd::Paired {
            device_name: "Pixel Tablet".to_owned()
        })
    );
    service.cancel_pairing();
    assert_eq!(service.status().pairing, PairingState::Idle);
}

#[test]
fn denying_pairs_nothing_and_says_the_code_was_not_completed() {
    let dir = TempDir::new("deny");
    let service = CompanionService::start(config(&dir)).unwrap();
    let port = running_port(&service);
    service.begin_pairing(None).unwrap();
    let (client, parsed) = client_for(&showing_link(&service), port);
    let pairing = std::thread::spawn(move || block_on(client.pair(&parsed.secret, "Stranger")));
    let prompt = wait_for(&service, "the approval prompt", |s| s.approval.clone());
    assert!(service.answer_approval(prompt.id, false));
    assert_eq!(pairing.join().unwrap().status, StatusCode::FORBIDDEN);
    let status = wait_for(&service, "the code to end", |s| {
        matches!(s.pairing, PairingState::Ended(_)).then(|| s.clone())
    });
    assert!(status.devices.is_empty());
    assert_eq!(
        status.pairing,
        PairingState::Ended(PairingEnd::NotCompleted)
    );
}

#[test]
fn a_device_that_gives_up_while_it_waits_takes_its_prompt_with_it() {
    let dir = TempDir::new("gives-up");
    let service = CompanionService::start(config(&dir)).unwrap();
    let port = running_port(&service);
    service.begin_pairing(None).unwrap();
    let (client, parsed) = client_for(&showing_link(&service), port);
    let (give_up, given_up) = tokio::sync::oneshot::channel::<()>();
    let pairing = std::thread::spawn(move || {
        block_on(async move {
            tokio::select! {
                _ = client.pair(&parsed.secret, "Impatient") => panic!("nobody answered"),
                _ = given_up => {}
            }
        })
    });
    let prompt = wait_for(&service, "the approval prompt", |s| s.approval.clone());
    give_up.send(()).unwrap();
    pairing.join().unwrap();
    let status = wait_for(&service, "the prompt to go", |s| {
        s.approval.is_none().then(|| s.clone())
    });
    assert!(status.devices.is_empty());
    assert!(
        !service.answer_approval(prompt.id, true),
        "too late to allow"
    );
}

#[test]
fn an_unused_code_expires_and_cancelling_withdraws_it() {
    let dir = TempDir::new("expire");
    let service =
        CompanionService::start(config(&dir).pairing_lifetime(Duration::from_millis(300))).unwrap();
    let port = running_port(&service);
    service.begin_pairing(None).unwrap();
    let (client, parsed) = client_for(&showing_link(&service), port);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        service.status().pairing,
        PairingState::Ended(PairingEnd::Expired)
    );
    assert_eq!(
        block_on(client.pair(&parsed.secret, "Late")).status,
        StatusCode::FORBIDDEN
    );

    // A withdrawn code stops working at once.
    service.begin_pairing(None).unwrap();
    let (client, parsed) = client_for(&showing_link(&service), port);
    service.cancel_pairing();
    assert_eq!(service.status().pairing, PairingState::Idle);
    assert_eq!(
        block_on(client.pair(&parsed.secret, "Withdrawn")).status,
        StatusCode::FORBIDDEN
    );
}

#[test]
fn revoking_removes_the_device_and_its_token_stops_working() {
    let dir = TempDir::new("revoke");
    let service = CompanionService::start(config(&dir)).unwrap();
    let port = running_port(&service);
    service.begin_pairing(None).unwrap();
    let (client, parsed) = client_for(&showing_link(&service), port);
    let pairing = std::thread::spawn(move || {
        block_on(async move {
            let reply = client.pair(&parsed.secret, "Old tablet").await;
            (client, reply)
        })
    });
    let prompt = wait_for(&service, "the approval prompt", |s| s.approval.clone());
    service.answer_approval(prompt.id, true);
    let (client, reply) = pairing.join().unwrap();
    let token = reply.json()["token"].as_str().unwrap().to_owned();
    assert_eq!(
        block_on(client.get("/api/v1/game/status", Some(&token))).status,
        StatusCode::OK
    );

    let device = wait_for(&service, "the device", |s| s.devices.first().cloned());
    service.revoke_device(&device.id).unwrap();
    assert!(service.status().devices.is_empty());
    assert_eq!(
        block_on(client.get("/api/v1/game/status", Some(&token))).status,
        StatusCode::UNAUTHORIZED
    );
    // Revoking twice says so instead of pretending.
    assert!(service.revoke_device(&device.id).is_err());
}

#[test]
fn paired_devices_and_the_identity_survive_a_restart() {
    let dir = TempDir::new("restart");
    let first_id;
    {
        let service = CompanionService::start(config(&dir)).unwrap();
        let port = running_port(&service);
        first_id = service.server_id();
        service.begin_pairing(None).unwrap();
        let (client, parsed) = client_for(&showing_link(&service), port);
        let pairing = std::thread::spawn(move || block_on(client.pair(&parsed.secret, "Kept")));
        let prompt = wait_for(&service, "the approval prompt", |s| s.approval.clone());
        service.answer_approval(prompt.id, true);
        assert_eq!(pairing.join().unwrap().status, StatusCode::OK);
        wait_for(&service, "the device", |s| s.devices.first().cloned());
    }
    let service = CompanionService::start(config(&dir)).unwrap();
    assert_eq!(service.server_id(), first_id);
    assert_eq!(service.status().devices[0].name, "Kept");
}

#[test]
fn the_button_box_is_on_until_it_is_switched_off_and_stays_off_after_a_restart() {
    let dir = TempDir::new("button-box");
    {
        let service = CompanionService::start(config(&dir)).unwrap();
        assert!(service.status().button_box);
        service.set_button_box(false).unwrap();
        assert!(!service.status().button_box);
    }
    let service = CompanionService::start(config(&dir)).unwrap();
    assert!(!service.status().button_box);
    service.set_button_box(true).unwrap();
    assert!(service.status().button_box);
}

#[test]
fn the_checkpoints_of_the_game_are_on_until_switched_off_and_stay_off_after_a_restart() {
    let dir = TempDir::new("checkpoints");
    {
        let service = CompanionService::start(config(&dir)).unwrap();
        assert!(service.status().game_checkpoints);
        service.set_game_checkpoints(false).unwrap();
        assert!(!service.status().game_checkpoints);
    }
    let service = CompanionService::start(config(&dir)).unwrap();
    assert!(!service.status().game_checkpoints);
    assert!(service.status().button_box, "a switch of its own");
    service.set_game_checkpoints(true).unwrap();
    assert!(service.status().game_checkpoints);
}

#[test]
fn pairing_needs_a_running_server_and_says_why_it_cannot() {
    let dir = TempDir::new("norun");
    // Explicit with no usable address: nothing to listen on.
    let service =
        CompanionService::start(config(&dir).bind(BindPolicy::Explicit(Vec::new()))).unwrap();
    let status = wait_for(&service, "the failure", |s| {
        matches!(s.server, ServerState::Failed(_)).then(|| s.clone())
    });
    let ServerState::Failed(problem) = status.server else {
        unreachable!()
    };
    assert_eq!(problem, ServerProblem::NoNetwork);
    assert!(service.begin_pairing(None).is_err());
    assert_eq!(service.status().pairing, PairingState::Idle);
}

#[test]
fn a_port_in_use_is_reported_with_what_to_do() {
    let dir = TempDir::new("port");
    let blocker = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = blocker.local_addr().unwrap().port();
    let service = CompanionService::start(config(&dir).port(port)).unwrap();
    let status = wait_for(&service, "the failure", |s| {
        matches!(s.server, ServerState::Failed(_)).then(|| s.clone())
    });
    let ServerState::Failed(problem) = status.server else {
        unreachable!()
    };
    assert_eq!(problem, ServerProblem::PortInUse { port });

    // When the other program lets go, the service recovers without a restart.
    drop(blocker);
    wait_for(&service, "recovery", |s| s.server_running().then_some(()));
}

#[test]
fn the_status_follows_the_game_connection() {
    use cabpilot_protocol::messages::GameStatus;
    use companion_service::GameConnection;
    let dir = TempDir::new("game");
    let service = CompanionService::start(config(&dir)).unwrap();
    assert_eq!(service.status().game, GameConnection::Disconnected);
    assert_eq!(service.status().connected_game, None);
    assert_eq!(
        service.game_connection(),
        Some(GameConnection::Disconnected)
    );
    let mut snapshot = (*service.hub().current()).clone();
    snapshot.game_status = GameStatus::Driving;
    snapshot.game = cabpilot_protocol::messages::GameKind::Ats;
    service.hub().publish(snapshot.clone());
    assert_eq!(service.status().game, GameConnection::Connected);
    assert_eq!(service.status().connected_game, Some(Game::Ats));
    assert_eq!(service.game_connection(), Some(GameConnection::Connected));
    snapshot.game_status = GameStatus::Stale;
    service.hub().publish(snapshot);
    assert_eq!(service.status().game, GameConnection::Stale);
    assert_eq!(service.game_connection(), Some(GameConnection::Stale));
}

#[test]
fn it_follows_the_pc_between_networks_without_a_restart() {
    use std::sync::{Arc, Mutex};
    let dir = TempDir::new("roam");
    let addresses = Arc::new(Mutex::new(vec![Ipv4Addr::LOCALHOST]));
    let source = Arc::clone(&addresses);
    let service = CompanionService::start(
        config(&dir).address_source_for_tests(move || source.lock().unwrap().clone()),
    )
    .unwrap();
    running_port(&service);
    service.begin_pairing(None).unwrap();

    // Wi-Fi drops: there is nothing to listen on, and the service says so.
    addresses.lock().unwrap().clear();
    wait_for(&service, "the no-network state", |s| {
        matches!(s.server, ServerState::Failed(_)).then_some(())
    });
    assert!(service.begin_pairing(None).is_err());

    // Wi-Fi returns: the server is back by itself, and a new code works.
    addresses.lock().unwrap().push(Ipv4Addr::LOCALHOST);
    let second_port = wait_for(&service, "recovery", |s| match s.server {
        ServerState::Running { port, .. } => Some(port),
        _ => None,
    });
    assert_ne!(second_port, 0);
    service.begin_pairing(None).unwrap();
    let (client, parsed) = client_for(&showing_link(&service), second_port);
    assert_eq!(parsed.server_id, service.server_id());
    let pairing =
        std::thread::spawn(move || block_on(client.pair(&parsed.secret, "After roaming")));
    let prompt = wait_for(&service, "the approval prompt", |s| s.approval.clone());
    service.answer_approval(prompt.id, true);
    assert_eq!(pairing.join().unwrap().status, StatusCode::OK);
}

#[test]
fn shutdown_closes_the_port_and_can_be_called_twice() {
    let dir = TempDir::new("shutdown");
    let service = CompanionService::start(config(&dir)).unwrap();
    let port = running_port(&service);
    assert!(std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok());
    service.shutdown();
    service.shutdown();
    assert!(std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    assert_eq!(service.status().server, ServerState::Stopped);
}

#[test]
fn the_pending_approval_id_matches_the_prompt() {
    let dir = TempDir::new("pending");
    let service = CompanionService::start(config(&dir)).unwrap();
    let port = running_port(&service);
    assert_eq!(service.pending_approval_id(), None);
    service.begin_pairing(None).unwrap();
    let (client, parsed) = client_for(&showing_link(&service), port);
    let pairing = std::thread::spawn(move || block_on(client.pair(&parsed.secret, "Asker")));
    let prompt = wait_for(&service, "the approval prompt", |s| s.approval.clone());
    assert_eq!(service.pending_approval_id(), Some(prompt.id));
    service.answer_approval(prompt.id, false);
    pairing.join().unwrap();
    assert_eq!(service.pending_approval_id(), None);
}
