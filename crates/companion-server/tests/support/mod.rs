//! Test harness: a real server on loopback and a client that behaves like the
//! Android app will. It trusts no certificate authority and checks no host
//! name; it accepts exactly one server public key, the pinned one.

#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cabpilot_protocol::messages::TelemetrySnapshot;
use companion_server::controls::{ButtonLink, Controls};
use companion_server::devices::DeviceRegistry;
use companion_server::identity::{Identity, crypto_provider};
use companion_server::navigation::{
    CheckpointSource, Navigator, NoRoutes, RouteSource, SavedCheckpoints,
};
use companion_server::pairing::{Approver, PairingManager};
use companion_server::protect::Unprotected;
use companion_server::telemetry::TelemetryHub;
use companion_server::tls::{self, BindPolicy, PeerPolicy, RunningServer, ServerOptions, Services};
use http_body_util::BodyExt as _;
use hyper::client::conn::http1;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest as _, Sha256};
use telemetry_ipc::input::{HeapInput, InputSender};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::http::HeaderValue;

/// Accepts a server if and only if the SHA-256 of its public key is the pinned
/// value, then checks the handshake signature with that key.
#[derive(Debug)]
pub struct PinnedKey {
    pin: [u8; 32],
}

impl ServerCertVerifier for PinnedKey {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let (_, certificate) = x509_parser::parse_x509_certificate(end_entity).map_err(|_| {
            rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
        })?;
        let actual: [u8; 32] = Sha256::digest(certificate.tbs_certificate.subject_pki.raw).into();
        if actual == self.pin {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &crypto_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &crypto_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        crypto_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: hyper::HeaderMap,
    pub body: String,
    /// The body as received, for binary content.
    pub bytes: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.body))
    }

    pub fn error_code(&self) -> String {
        self.json()["code"].as_str().unwrap_or_default().to_owned()
    }
}

#[derive(Clone)]
pub struct Client {
    addr: SocketAddr,
    connector: TlsConnector,
}

pub type Socket = WebSocketStream<TlsStream<TcpStream>>;

impl Client {
    pub fn new(addr: SocketAddr, pin: [u8; 32]) -> Self {
        let config = rustls::ClientConfig::builder_with_provider(crypto_provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedKey { pin }))
            .with_no_client_auth();
        Self {
            addr,
            connector: TlsConnector::from(Arc::new(config)),
        }
    }

    pub async fn connect(&self) -> std::io::Result<TlsStream<TcpStream>> {
        let tcp = TcpStream::connect(self.addr).await?;
        // The name is irrelevant: only the pinned key counts.
        self.connector
            .connect(ServerName::try_from("cabpilot.local").unwrap(), tcp)
            .await
    }

    pub async fn send(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<&str>,
    ) -> Result<Reply, String> {
        self.send_with(method, path, token, body, &[]).await
    }

    /// [`Client::send`] with extra request headers.
    pub async fn send_with(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<&str>,
        headers: &[(&str, &str)],
    ) -> Result<Reply, String> {
        let tls = self.connect().await.map_err(|e| format!("connect: {e}"))?;
        let (mut sender, connection) = http1::handshake(TokioIo::new(tls))
            .await
            .map_err(|e| e.to_string())?;
        tokio::spawn(connection);
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("host", "cabpilot.local");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let request = match body {
            Some(body) => request
                .header("content-type", "application/json")
                .body(body.to_owned()),
            None => request.body(String::new()),
        }
        .unwrap();
        let response = sender
            .send_request(request)
            .await
            .map_err(|e| e.to_string())?;
        let (parts, body) = response.into_parts();
        let bytes = body.collect().await.map_err(|e| e.to_string())?.to_bytes();
        Ok(Reply {
            status: parts.status,
            headers: parts.headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
            bytes: bytes.to_vec(),
        })
    }

    pub async fn get(&self, path: &str, token: Option<&str>) -> Reply {
        self.send(Method::GET, path, token, None).await.unwrap()
    }

    pub async fn get_with(&self, path: &str, token: &str, headers: &[(&str, &str)]) -> Reply {
        self.send_with(Method::GET, path, Some(token), None, headers)
            .await
            .unwrap()
    }

    pub async fn post(&self, path: &str, token: Option<&str>, body: &str) -> Reply {
        self.send(Method::POST, path, token, Some(body))
            .await
            .unwrap()
    }

    pub async fn put(&self, path: &str, token: Option<&str>, body: &str) -> Reply {
        self.send(Method::PUT, path, token, Some(body))
            .await
            .unwrap()
    }

    pub async fn delete(&self, path: &str, token: Option<&str>) -> Reply {
        self.send(Method::DELETE, path, token, None).await.unwrap()
    }

    pub async fn pair(&self, secret: &str, name: &str) -> Reply {
        self.post(
            "/api/v1/pair",
            None,
            &serde_json::json!({"secret": secret, "deviceName": name}).to_string(),
        )
        .await
    }

    pub async fn websocket(
        &self,
        token: Option<&str>,
    ) -> Result<Socket, tokio_tungstenite::tungstenite::Error> {
        let tls = self
            .connect()
            .await
            .map_err(tokio_tungstenite::tungstenite::Error::Io)?;
        let mut request = "wss://cabpilot.local/api/v1/stream".into_client_request()?;
        if let Some(token) = token {
            request.headers_mut().insert(
                "authorization",
                HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
            );
        }
        tokio_tungstenite::client_async(request, tls)
            .await
            .map(|(socket, _)| socket)
    }
}

/// Next JSON message from the stream, skipping pings. `None` on close or timeout.
pub async fn next_message(
    socket: &mut Socket,
    wait: Duration,
) -> Option<cabpilot_protocol::messages::StreamMessage> {
    use futures_util::StreamExt as _;
    use tokio_tungstenite::tungstenite::Message;
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        match tokio::time::timeout_at(deadline, socket.next()).await {
            Ok(Some(Ok(Message::Text(text)))) => {
                return Some(serde_json::from_str(&text).expect("a valid stream message"));
            }
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
            _ => return None,
        }
    }
}

/// Stands in for the saves of the game: a test says what is in the newest.
#[derive(Debug, Default)]
pub struct MadeUpCheckpoints {
    pub saved: std::sync::Mutex<Option<SavedCheckpoints>>,
    pub off: std::sync::atomic::AtomicBool,
}

impl CheckpointSource for MadeUpCheckpoints {
    fn is_on(&self) -> bool {
        !self.off.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn checkpoints(&self, _now: &TelemetrySnapshot) -> Option<SavedCheckpoints> {
        self.saved.lock().unwrap().clone()
    }
}

pub struct Harness {
    pub dir: PathBuf,
    pub server: Option<RunningServer>,
    pub addr: SocketAddr,
    pub identity: Arc<Identity>,
    pub registry: Arc<DeviceRegistry>,
    pub pairing: Arc<PairingManager>,
    pub hub: Arc<TelemetryHub>,
    pub checkpoints: Arc<MadeUpCheckpoints>,
    pub navigator: Arc<Navigator>,
    pub controls: Arc<Controls>,
    /// Where the plugin of a test's game takes presses from.
    pub buttons: Arc<HeapInput>,
}

impl Harness {
    pub async fn start(approver: impl Approver) -> Self {
        Self::start_with(approver, |_| {}).await
    }

    pub async fn start_with(
        approver: impl Approver,
        tweak: impl FnOnce(&mut ServerOptions),
    ) -> Self {
        let dir = std::env::temp_dir().join(format!("cabpilot-e2e-{:016x}", rand_u64()));
        Self::start_in(dir, approver, tweak).await
    }

    /// Start on `dir`, reusing whatever identity and device registry it holds.
    pub async fn start_in(
        dir: PathBuf,
        approver: impl Approver,
        tweak: impl FnOnce(&mut ServerOptions),
    ) -> Self {
        Self::start_routing(dir, approver, tweak, Arc::new(NoRoutes)).await
    }

    /// Start with route data from `routes`.
    pub async fn start_routing(
        dir: PathBuf,
        approver: impl Approver,
        tweak: impl FnOnce(&mut ServerOptions),
        routes: Arc<dyn RouteSource>,
    ) -> Self {
        let navigator = Navigator::new(routes);
        let buttons = Arc::new(HeapInput::default());
        let region = Arc::clone(&buttons);
        let controls = Controls::new(move || {
            let sender = InputSender::open(Arc::clone(&region)).ok()?;
            Some(Box::new(sender) as Box<dyn ButtonLink>)
        });
        let checkpoints = Arc::new(MadeUpCheckpoints::default());
        let identity =
            Arc::new(Identity::load_or_create(&dir.join("identity"), &Unprotected).unwrap());
        let registry = Arc::new(DeviceRegistry::open(dir.join("devices.json")).unwrap());
        let pairing = Arc::new(PairingManager::default());
        let hub = TelemetryHub::new();
        let mut options = ServerOptions {
            display_name: "Test PC".into(),
            bind: BindPolicy::Loopback,
            port: 0,
            peer_policy: PeerPolicy::PrivateNetworks,
            approval_timeout: Duration::from_secs(5),
            ..ServerOptions::default()
        };
        tweak(&mut options);
        let server = tls::start(
            options,
            Services {
                identity: Arc::clone(&identity),
                registry: Arc::clone(&registry),
                pairing: Arc::clone(&pairing),
                hub: Arc::clone(&hub),
                approver: Arc::new(approver),
                maps: Arc::new(companion_server::maps::FolderMaps::new(dir.join("maps"))),
                navigator: Arc::clone(&navigator),
                checkpoints: Arc::clone(&checkpoints) as _,
                controls: Arc::clone(&controls),
            },
        )
        .await
        .unwrap();
        let addr = server.local_addrs()[0];
        Self {
            dir,
            server: Some(server),
            addr,
            identity,
            registry,
            pairing,
            hub,
            navigator,
            checkpoints,
            controls,
            buttons,
        }
    }

    pub fn client(&self) -> Client {
        Client::new(self.addr, self.identity.fingerprint())
    }

    pub async fn stop(&mut self) {
        if let Some(server) = self.server.take() {
            server.shutdown().await;
        }
    }

    /// Pair a fresh device through the real flow and return `(deviceId, token)`.
    pub async fn pair_device(&self, name: &str) -> (String, String) {
        let offer = self.pairing.create_offer();
        let reply = self.client().pair(&offer.secret, name).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        let json = reply.json();
        (
            json["deviceId"].as_str().unwrap().to_owned(),
            json["token"].as_str().unwrap().to_owned(),
        )
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn rand_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}
