//! The one place where the PC goes to the Internet: HTTPS to GitHub, with the certificates the system trusts.

use std::fmt::Display;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use companion_server::identity::crypto_provider;
use http_body_util::{BodyExt as _, Empty};
use hyper::body::{Bytes, Incoming};
use hyper::header::{HOST, LOCATION, USER_AGENT};
use hyper::{Request, Response, Uri};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use rustls_platform_verifier::BuilderVerifierExt as _;
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;

use super::{Receive, UpdateSource};
use crate::problem::UpdateProblem;

/// To connect, and to get the head of an answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(20);
/// The longest a download may stand still.
const SILENCE_TIMEOUT: Duration = Duration::from_secs(30);
/// A file is on another host than its address, one step away.
const MAX_REDIRECTS: usize = 5;

/// GitHub's releases. Blocks, so it is for a blocking thread of the runtime.
#[derive(Debug)]
pub(crate) struct GitHub {
    runtime: Handle,
}

impl GitHub {
    pub(crate) fn new(runtime: Handle) -> Self {
        Self { runtime }
    }
}

impl UpdateSource for GitHub {
    fn get(&self, url: &str, limit: u64, receive: &mut Receive<'_>) -> Result<(), UpdateProblem> {
        self.runtime.block_on(get(url, limit, receive))
    }
}

async fn get(url: &str, limit: u64, receive: &mut Receive<'_>) -> Result<(), UpdateProblem> {
    let tls = connector()?;
    let mut uri: Uri = url.parse().map_err(unreachable)?;
    for _ in 0..=MAX_REDIRECTS {
        let response = ask(&tls, &uri).await?;
        let status = response.status();
        if status.is_redirection() {
            uri = response
                .headers()
                .get(LOCATION)
                .and_then(|location| location.to_str().ok()?.parse().ok())
                .ok_or(UpdateProblem::Unreadable)?;
            continue;
        }
        if !status.is_success() {
            return Err(unreachable(status));
        }
        return read(response, limit, receive).await;
    }
    Err(UpdateProblem::Unreadable)
}

async fn read(
    response: Response<Incoming>,
    limit: u64,
    receive: &mut Receive<'_>,
) -> Result<(), UpdateProblem> {
    let mut body = response.into_body();
    let mut left = limit;
    while let Some(frame) = within(SILENCE_TIMEOUT, body.frame()).await? {
        let Ok(data) = frame.map_err(unreachable)?.into_data() else {
            continue;
        };
        left = left
            .checked_sub(data.len() as u64)
            .ok_or(UpdateProblem::Unreadable)?;
        receive(&data)?;
    }
    Ok(())
}

async fn ask(tls: &TlsConnector, uri: &Uri) -> Result<Response<Incoming>, UpdateProblem> {
    let host = allowed_host(uri)
        .ok_or(UpdateProblem::Unreadable)?
        .to_owned();
    let path = uri.path_and_query().map_or("/", |path| path.as_str());
    let request = Request::get(path)
        .header(HOST, &host)
        // GitHub refuses a request without one. It says no more than which app asks.
        .header(USER_AGENT, "CabPilot")
        .body(Empty::<Bytes>::new())
        .map_err(unreachable)?;
    let name = ServerName::try_from(host.clone()).map_err(unreachable)?;
    within(ANSWER_TIMEOUT, async {
        let socket = TcpStream::connect((host.as_str(), 443))
            .await
            .map_err(unreachable)?;
        let stream = tls.connect(name, socket).await.map_err(unreachable)?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(unreachable)?;
        // Ends when the answer has been read or dropped.
        tokio::spawn(connection);
        sender.send_request(request).await.map_err(unreachable)
    })
    .await?
}

/// The host of `uri` if it is one of GitHub's, over HTTPS on the usual port.
fn allowed_host(uri: &Uri) -> Option<&str> {
    let host = uri.host()?;
    let github =
        matches!(host, "github.com" | "api.github.com") || host.ends_with(".githubusercontent.com");
    (uri.scheme_str() == Some("https") && uri.port().is_none() && github).then_some(host)
}

fn connector() -> Result<TlsConnector, UpdateProblem> {
    let config = rustls::ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_platform_verifier())
        .map_err(unreachable)?
        .with_no_client_auth();
    Ok(TlsConnector::from(Arc::new(config)))
}

async fn within<T>(limit: Duration, work: impl Future<Output = T>) -> Result<T, UpdateProblem> {
    timeout(limit, work)
        .await
        .map_err(|_| unreachable(io::Error::from(io::ErrorKind::TimedOut)))
}

fn unreachable(error: impl Display) -> UpdateProblem {
    UpdateProblem::Unreachable {
        detail: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_github_over_https_is_asked() {
        let allowed = |uri: &str| allowed_host(&uri.parse().unwrap()).is_some();
        assert!(allowed("https://api.github.com/repos/a/b/releases/latest"));
        assert!(allowed("https://github.com/a/b/releases/download/v1/x.exe"));
        assert!(allowed(
            "https://release-assets.githubusercontent.com/x?sig=1"
        ));
        for refused in [
            "http://github.com/a",
            "https://github.com:444/a",
            "https://github.com.example.org/a",
            "https://evilgithubusercontent.com/a",
            "https://127.0.0.1/a",
            "/relative",
        ] {
            assert!(!allowed(refused), "{refused}");
        }
    }

    /// Reads the real releases. Run with `--ignored`; it needs the Internet.
    #[test]
    #[ignore = "needs the Internet"]
    fn the_latest_release_can_be_read() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let source = GitHub::new(runtime.handle().clone());
        let old = super::super::release::Version::parse("0.0.1").unwrap();
        let mut answer = Vec::new();
        source
            .get(&old.feed(), 1024 * 1024, &mut |bytes| {
                answer.extend_from_slice(bytes);
                Ok(())
            })
            .unwrap();
        let offer = super::super::release::newest(&answer, old, |version| {
            format!("cabpilot-{version}-linux-x86_64.AppImage.zsync")
        })
        .unwrap()
        .expect("a release newer than 0.0.1");
        // The file itself is on another host, so this follows a redirect.
        let mut size = 0;
        source
            .get(&offer.url(), offer.size, &mut |bytes| {
                size += bytes.len() as u64;
                Ok(())
            })
            .unwrap();
        assert_eq!(size, offer.size);
    }
}
