//! The listener: TLS on every connection, private-network peers only, bounded
//! connections and handshake time.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt as _;

use crate::api::{self, AppState, Peer, router};
use crate::controls::Controls;
use crate::devices::DeviceRegistry;
use crate::identity::Identity;
use crate::limit::PeerLimit;
use crate::maps::MapCatalog;
use crate::pairing::{Approver, OFFER_LIFETIME, PairingManager};
use crate::telemetry::TelemetryHub;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);

/// Which local addresses to listen on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindPolicy {
    /// Only this machine. For development and tests.
    Loopback,
    /// Every network interface that has a private IPv4 address (10/8,
    /// 172.16/12, 192.168/16). Never a public address.
    PrivateInterfaces,
    /// Exactly these addresses, chosen by the administrator.
    Explicit(Vec<IpAddr>),
}

/// Which remote addresses may connect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PeerPolicy {
    /// Loopback, private, unique-local and link-local addresses only.
    #[default]
    PrivateNetworks,
    /// No filtering. Not for real use.
    Any,
}

impl PeerPolicy {
    pub fn allows(self, ip: IpAddr) -> bool {
        match self {
            Self::Any => true,
            Self::PrivateNetworks => is_private_network(ip),
        }
    }
}

pub fn is_private_network(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_private_network(IpAddr::V4(mapped));
            }
            let first = v6.segments()[0];
            v6.is_loopback() || (first & 0xfe00) == 0xfc00 /* unique local */ || (first & 0xffc0) == 0xfe80 /* link local */
        }
    }
}

/// Addresses the server would use for [`BindPolicy::PrivateInterfaces`].
pub fn private_interface_addresses() -> io::Result<Vec<Ipv4Addr>> {
    Ok(if_addrs::get_if_addrs()?
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(v4) if v4.is_private() => Some(v4),
            _ => None,
        })
        .collect())
}

#[derive(Clone, Debug)]
pub struct ServerOptions {
    pub display_name: String,
    pub bind: BindPolicy,
    /// 0 picks a free port per address (tests).
    pub port: u16,
    pub peer_policy: PeerPolicy,
    pub max_connections: usize,
    pub max_streams: usize,
    /// Map downloads served at the same time.
    pub max_downloads: usize,
    pub approval_timeout: Duration,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            display_name: "CabPilot".to_owned(),
            bind: BindPolicy::PrivateInterfaces,
            port: cabpilot_protocol::DEFAULT_PORT,
            peer_policy: PeerPolicy::default(),
            max_connections: 64,
            max_streams: 8,
            max_downloads: 4,
            approval_timeout: Duration::from_secs(60),
        }
    }
}

/// Everything the server needs from the application.
pub struct Services {
    pub identity: Arc<Identity>,
    pub registry: Arc<DeviceRegistry>,
    pub pairing: Arc<PairingManager>,
    pub hub: Arc<TelemetryHub>,
    pub approver: Arc<dyn Approver>,
    /// The map packages devices may download.
    pub maps: Arc<dyn MapCatalog>,
    /// The CabPilot route to the job or to a chosen point.
    pub navigator: Arc<crate::navigation::Navigator>,
    /// The checkpoints of the in-game map.
    pub checkpoints: Arc<dyn crate::navigation::CheckpointSource>,
    /// The game's buttons devices may press.
    pub controls: Arc<Controls>,
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services").finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct RunningServer {
    addrs: Vec<SocketAddr>,
    shutdown: watch::Sender<bool>,
    tasks: JoinSet<()>,
    stream_slots: Arc<Semaphore>,
    max_streams: usize,
}

impl RunningServer {
    /// The addresses actually bound (with real ports even if 0 was requested).
    pub fn local_addrs(&self) -> &[SocketAddr] {
        &self.addrs
    }

    /// How many live streams are open right now (one per connected device screen).
    pub fn active_streams(&self) -> usize {
        self.max_streams
            .saturating_sub(self.stream_slots.available_permits())
    }

    /// Stop accepting, close every connection and wait for the tasks to end.
    pub async fn shutdown(mut self) {
        let _ = self.shutdown.send(true);
        while self.tasks.join_next().await.is_some() {}
    }
}

fn addresses(policy: &BindPolicy) -> io::Result<Vec<IpAddr>> {
    let addresses: Vec<IpAddr> = match policy {
        BindPolicy::Loopback => vec![Ipv4Addr::LOCALHOST.into()],
        BindPolicy::PrivateInterfaces => private_interface_addresses()?
            .into_iter()
            .map(IpAddr::V4)
            .collect(),
        BindPolicy::Explicit(list) => list.clone(),
    };
    if addresses.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "no private network interface is available to listen on",
        ));
    }
    Ok(addresses)
}

/// Bind and start serving. Returns once every listener is bound.
pub async fn start(options: ServerOptions, services: Services) -> io::Result<RunningServer> {
    let tls = services
        .identity
        .tls_config()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
    let acceptor = TlsAcceptor::from(tls);

    let stream_slots = Arc::new(Semaphore::new(options.max_streams));
    let app = router(AppState {
        server_id: Arc::from(services.identity.server_id()),
        display_name: Arc::from(options.display_name.as_str()),
        registry: services.registry,
        pairing: services.pairing,
        hub: services.hub,
        approver: services.approver,
        maps: services.maps,
        navigator: services.navigator,
        checkpoints: services.checkpoints,
        checkpoint_slot: Arc::new(Semaphore::new(1)),
        controls: services.controls,
        download_slots: Arc::new(Semaphore::new(options.max_downloads)),
        anonymous: Arc::new(PeerLimit::new(
            api::ANONYMOUS_REQUESTS,
            api::ANONYMOUS_WINDOW,
        )),
        wrong_secrets: Arc::new(PeerLimit::new(api::WRONG_SECRETS, OFFER_LIFETIME)),
        approval_timeout: options.approval_timeout,
        stream_slots: Arc::clone(&stream_slots),
    });

    let mut listeners = Vec::new();
    for ip in addresses(&options.bind)? {
        listeners.push(TcpListener::bind(SocketAddr::new(ip, options.port)).await?);
    }
    let addrs = listeners
        .iter()
        .map(TcpListener::local_addr)
        .collect::<io::Result<Vec<_>>>()?;

    let (shutdown, shutdown_rx) = watch::channel(false);
    let connections = Arc::new(Semaphore::new(options.max_connections));
    let mut tasks = JoinSet::new();
    for listener in listeners {
        tasks.spawn(accept_loop(
            listener,
            acceptor.clone(),
            app.clone(),
            shutdown_rx.clone(),
            Arc::clone(&connections),
            options.peer_policy,
        ));
    }
    Ok(RunningServer {
        addrs,
        shutdown,
        tasks,
        stream_slots,
        max_streams: options.max_streams,
    })
}

async fn accept_loop(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    app: Router,
    mut shutdown: watch::Receiver<bool>,
    connections: Arc<Semaphore>,
    peer_policy: PeerPolicy,
) {
    let mut open = JoinSet::new();
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            // Reap finished connection tasks so the set does not grow.
            Some(_) = open.join_next(), if !open.is_empty() => {}
            accepted = listener.accept() => {
                let Ok((stream, peer)) = accepted else {
                    // Out of descriptors or a transient error: back off instead of spinning.
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                if !peer_policy.allows(peer.ip()) {
                    tracing::warn!(%peer, "refused a connection from outside the private networks");
                    continue;
                }
                let Ok(permit) = Arc::clone(&connections).try_acquire_owned() else { continue };
                let (acceptor, app, mut stop) = (acceptor.clone(), app.clone(), shutdown.clone());
                open.spawn(async move {
                    tokio::select! {
                        _ = stop.changed() => {}
                        _ = serve(stream, peer, acceptor, app) => {}
                    }
                    drop(permit);
                });
            }
        }
    }
    open.shutdown().await;
}

async fn serve(stream: TcpStream, peer: SocketAddr, acceptor: TlsAcceptor, app: Router) {
    let _ = stream.set_nodelay(true);
    let Ok(Ok(tls)) = timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await else {
        return;
    };

    let service = service_fn(move |mut request: hyper::Request<Incoming>| {
        request.extensions_mut().insert(Peer(peer));
        app.clone().oneshot(request)
    });
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_TIMEOUT)
        .serve_connection(TokioIo::new(tls), service)
        .with_upgrades();
    // Connection errors are the client's business (resets, bad requests).
    let _ = connection.await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_and_local_peers_are_allowed() {
        let allowed = [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.0.5",
            "169.254.10.10",
            "::1",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:192.168.1.2",
        ];
        let refused = [
            "8.8.8.8",
            "172.32.0.1",
            "172.15.0.1",
            "100.64.0.1",
            "203.0.113.9",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
            "0.0.0.0",
        ];
        for text in allowed {
            assert!(
                is_private_network(text.parse().unwrap()),
                "{text} should be allowed"
            );
        }
        for text in refused {
            assert!(
                !is_private_network(text.parse().unwrap()),
                "{text} should be refused"
            );
        }
    }

    #[test]
    fn bind_policy_never_returns_public_addresses() {
        for ip in addresses(&BindPolicy::PrivateInterfaces).unwrap_or_default() {
            assert!(is_private_network(ip), "{ip}");
        }
        assert_eq!(
            addresses(&BindPolicy::Loopback).unwrap(),
            vec![IpAddr::from(Ipv4Addr::LOCALHOST)]
        );
        assert!(addresses(&BindPolicy::Explicit(vec![])).is_err());
    }
}
