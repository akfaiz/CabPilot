//! Keeps the server matching the PC's private network addresses.

use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use companion_server::discovery::Advertiser;
use companion_server::tls::{
    self, BindPolicy, RunningServer, ServerOptions, Services, private_interface_addresses,
};
use tokio::sync::watch;

use super::Shared;
use crate::approval::ServiceApprover;
use crate::problem::ServerProblem;
use crate::status::{DiscoveryState, ServerState};

/// How often the supervisor refreshes the live stream count.
const TICK: Duration = Duration::from_millis(250);

struct Running {
    server: RunningServer,
    advertiser: Option<Advertiser>,
    addresses: Vec<Ipv4Addr>,
}

pub(super) async fn supervise(shared: Arc<Shared>, mut stopped: watch::Receiver<bool>) {
    let mut running: Option<Running> = None;
    let mut last_check: Option<Instant> = None;
    loop {
        if last_check.is_none_or(|at| at.elapsed() >= shared.config.network_poll) {
            last_check = Some(Instant::now());
            reconcile(&shared, &mut running).await;
        }
        if let Some(running) = &running {
            shared
                .streams
                .store(running.server.active_streams(), Ordering::Relaxed);
        } else {
            shared.streams.store(0, Ordering::Relaxed);
        }
        tokio::select! {
            () = tokio::time::sleep(TICK) => {}
            _ = stopped.changed() => break,
        }
    }
    shared.streams.store(0, Ordering::Relaxed);
    stop_running(running.take()).await;
}

/// Make the server match the PC's addresses right now.
async fn reconcile(shared: &Arc<Shared>, running: &mut Option<Running>) {
    let wanted = match &shared.config.address_source {
        Some(source) => normalized((source.0)()),
        None => wanted_addresses(&shared.config.bind),
    };
    if let Some(current) = running.as_ref()
        && current.addresses == wanted
    {
        return;
    }
    stop_running(running.take()).await;
    if wanted.is_empty() {
        shared.set_server(
            ServerState::Failed(ServerProblem::NoNetwork),
            DiscoveryState::Off,
        );
        return;
    }
    shared.set_server(ServerState::Starting, DiscoveryState::Off);
    match start_on(shared, &wanted).await {
        Ok(started) => {
            let port = started.server.local_addrs().first().map_or(0, |a| a.port());
            let discovery = if started.advertiser.is_some() {
                DiscoveryState::Announcing
            } else {
                started.discovery_note.clone()
            };
            shared.set_server(
                ServerState::Running {
                    addresses: wanted.clone(),
                    port,
                },
                discovery,
            );
            *running = Some(Running {
                server: started.server,
                advertiser: started.advertiser,
                addresses: wanted,
            });
        }
        Err(problem) => shared.set_server(ServerState::Failed(problem), DiscoveryState::Off),
    }
}

struct Started {
    server: RunningServer,
    advertiser: Option<Advertiser>,
    discovery_note: DiscoveryState,
}

async fn start_on(shared: &Arc<Shared>, addresses: &[Ipv4Addr]) -> Result<Started, ServerProblem> {
    let config = &shared.config;
    let options = ServerOptions {
        display_name: config.display_name.clone(),
        bind: BindPolicy::Explicit(addresses.iter().copied().map(IpAddr::V4).collect()),
        port: config.port,
        approval_timeout: config.approval_timeout,
        ..ServerOptions::default()
    };
    let services = Services {
        identity: Arc::clone(&shared.identity),
        registry: Arc::clone(&shared.registry),
        pairing: Arc::clone(&shared.pairing),
        hub: Arc::clone(&shared.hub),
        approver: Arc::new(ServiceApprover::new(Arc::clone(&shared.approvals))),
        maps: Arc::new(
            companion_server::maps::FolderMaps::new(config.data_dir.join("maps"))
                .with_layer_revision(map_tiles::LAYER_SCHEMA_REVISION),
        ),
        navigator: Arc::clone(&shared.navigator),
        controls: Arc::clone(&shared.controls),
    };
    let server = tls::start(options, services)
        .await
        .map_err(|error| problem_from_io(&error, config.port))?;

    let port = server
        .local_addrs()
        .first()
        .map_or(config.port, |a| a.port());
    let all_loopback = addresses.iter().all(Ipv4Addr::is_loopback);
    let (advertiser, discovery_note) = if !config.announce || all_loopback {
        (None, DiscoveryState::Off)
    } else {
        let name = config.display_name.clone();
        let id = shared.identity.server_id().to_owned();
        let addresses = addresses.to_vec();
        // Starting the responder opens sockets; keep that off the async workers.
        let started =
            tokio::task::spawn_blocking(move || Advertiser::start(&name, &id, &addresses, port))
                .await;
        match started {
            Ok(Ok(advertiser)) => (Some(advertiser), DiscoveryState::Announcing),
            Ok(Err(error)) => (None, DiscoveryState::Failed(error.to_string())),
            Err(_) => (
                None,
                DiscoveryState::Failed("the announcement task stopped".to_owned()),
            ),
        }
    };
    Ok(Started {
        server,
        advertiser,
        discovery_note,
    })
}

async fn stop_running(running: Option<Running>) {
    let Some(running) = running else { return };
    running.server.shutdown().await;
    if let Some(advertiser) = running.advertiser {
        // Withdrawing the announcement waits for the responder; do it off the workers.
        let _ = tokio::task::spawn_blocking(move || drop(advertiser)).await;
    }
}

fn wanted_addresses(bind: &BindPolicy) -> Vec<Ipv4Addr> {
    let addresses: Vec<Ipv4Addr> = match bind {
        BindPolicy::Loopback => vec![Ipv4Addr::LOCALHOST],
        BindPolicy::PrivateInterfaces => private_interface_addresses().unwrap_or_default(),
        BindPolicy::Explicit(list) => list
            .iter()
            .filter_map(|ip| match ip {
                IpAddr::V4(v4) => Some(*v4),
                IpAddr::V6(_) => None,
            })
            .collect(),
    };
    normalized(addresses)
}

fn normalized(mut addresses: Vec<Ipv4Addr>) -> Vec<Ipv4Addr> {
    addresses.sort_unstable();
    addresses.dedup();
    addresses
}

fn problem_from_io(error: &io::Error, port: u16) -> ServerProblem {
    match error.kind() {
        io::ErrorKind::AddrInUse => ServerProblem::PortInUse { port },
        io::ErrorKind::PermissionDenied => ServerProblem::PortDenied { port },
        _ => ServerProblem::NetworkStartFailed {
            detail: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_addresses_are_sorted_ipv4_only() {
        let wanted = wanted_addresses(&BindPolicy::Explicit(vec![
            "192.168.1.9".parse().unwrap(),
            "::1".parse().unwrap(),
            "10.0.0.5".parse().unwrap(),
            "10.0.0.5".parse().unwrap(),
        ]));
        assert_eq!(
            wanted,
            vec![Ipv4Addr::new(10, 0, 0, 5), Ipv4Addr::new(192, 168, 1, 9)]
        );
    }

    #[test]
    fn a_port_problem_names_the_port() {
        for (kind, expected) in [
            (
                io::ErrorKind::AddrInUse,
                ServerProblem::PortInUse { port: 47890 },
            ),
            (
                io::ErrorKind::PermissionDenied,
                ServerProblem::PortDenied { port: 47890 },
            ),
        ] {
            assert_eq!(problem_from_io(&io::Error::from(kind), 47890), expected);
        }
    }
}
