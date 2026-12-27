//! The HTTP routes of the LAN API v1.
//!
//! Only `GET /api/v1/server/info` and `POST /api/v1/pair` work without a
//! credential, and pairing is useless without the secret from the QR code.
//! Privileged administration (starting a pairing, approving, revoking,
//! installing the plugin) is not reachable from here at all; it stays in the
//! desktop process.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path, State};
use axum::http::header::{
    ACCEPT_RANGES, AUTHORIZATION, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG,
    IF_NONE_MATCH, IF_RANGE, RANGE, WWW_AUTHENTICATE,
};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use cabpilot_protocol::messages::{
    AddVia, ApiError, ClientMessage, Credential, GameCheckpoints, GameStatusReport, NearbyStops,
    PairRequest, PlaceList, PlaceSearch, RouteUpdate, ServerInfo, SetDestination,
    SetNavigationMode, StopList, StreamMessage, TelemetrySnapshot, Way, WhereIs, Whereabouts,
    error_code,
};
use cabpilot_protocol::{API_MAJOR, SCHEMA_VERSION};
use futures_util::StreamExt as _;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, broadcast};
use tokio::time::{Instant, MissedTickBehavior, interval, timeout};

use crate::controls::{ButtonBox, Controls};
use crate::devices::{DeviceError, DeviceRegistry};
use crate::limit::PeerLimit;
use crate::maps::{self, MapCatalog, MapEntry, MapSummary, RangeOutcome};
use crate::navigation::{CheckpointSource, Navigator, ViaOutcome};
use crate::pairing::{ApprovalRequest, Approver, MAX_WRONG_ATTEMPTS, PairingManager, RedeemError};
use crate::telemetry::{TelemetryHub, status_report};

const MAX_BODY_BYTES: usize = 4096;
const MAX_NAME_CHARS: usize = 64;
const MAX_SECRET_CHARS: usize = 128;
/// Requests without a credential one address may make in [`ANONYMOUS_WINDOW`].
/// A tablet makes two of them to pair.
pub(crate) const ANONYMOUS_REQUESTS: u32 = 30;
pub(crate) const ANONYMOUS_WINDOW: Duration = Duration::from_secs(60);
/// Wrong pairing secrets one address may send in an offer's lifetime. Fewer than
/// [`MAX_WRONG_ATTEMPTS`], so no single address can withdraw an offer.
pub(crate) const WRONG_SECRETS: u32 = 3;
const _: () = assert!(WRONG_SECRETS < MAX_WRONG_ATTEMPTS as u32);
/// The stream sends at most this often. 20 snapshots per second.
const STREAM_INTERVAL: Duration = Duration::from_millis(50);
const PING_EVERY: Duration = Duration::from_secs(10);
const IDLE_LIMIT: Duration = Duration::from_secs(30);
const SEND_TIMEOUT: Duration = Duration::from_secs(5);

/// The remote address of a connection, attached by the listener.
#[derive(Clone, Copy, Debug)]
pub struct Peer(pub SocketAddr);

#[derive(Clone)]
pub struct AppState {
    pub server_id: Arc<str>,
    pub display_name: Arc<str>,
    pub registry: Arc<DeviceRegistry>,
    pub pairing: Arc<PairingManager>,
    pub hub: Arc<TelemetryHub>,
    pub approver: Arc<dyn Approver>,
    pub approval_timeout: Duration,
    pub stream_slots: Arc<Semaphore>,
    pub maps: Arc<dyn MapCatalog>,
    pub download_slots: Arc<Semaphore>,
    pub navigator: Arc<Navigator>,
    pub checkpoints: Arc<dyn CheckpointSource>,
    /// A save is read for one device at a time.
    pub checkpoint_slot: Arc<Semaphore>,
    pub controls: Arc<Controls>,
    /// Requests without a credential, by address.
    pub anonymous: Arc<PeerLimit>,
    /// Wrong pairing secrets, by address.
    pub wrong_secrets: Arc<PeerLimit>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("server_id", &self.server_id)
            .finish_non_exhaustive()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/server/info", get(server_info))
        .route("/api/v1/pair", post(pair))
        .route("/api/v1/session/refresh", post(refresh))
        .route("/api/v1/game/status", get(game_status))
        .route("/api/v1/telemetry/snapshot", get(snapshot))
        .route("/api/v1/stream", get(stream))
        .route(
            "/api/v1/navigation/destination",
            put(set_destination).delete(clear_destination),
        )
        .route("/api/v1/navigation/mode", put(set_navigation_mode))
        .route("/api/v1/navigation/via", post(add_via))
        .route("/api/v1/navigation/via/{id}", delete(remove_via))
        .route("/api/v1/navigation/checkpoints", post(lead_by_checkpoints))
        .route("/api/v1/navigation/stops", post(nearby_stops))
        .route("/api/v1/navigation/search", post(search_places))
        .route("/api/v1/navigation/locate", post(locate_point))
        .route("/api/v1/navigation/distance", post(way_to_point))
        .route("/api/v1/navigation/route", get(current_route))
        .route("/api/v1/maps", get(list_maps))
        .route("/api/v1/maps/{map_id}/manifest", get(map_manifest))
        .route("/api/v1/maps/{map_id}/package", get(map_package))
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(middleware::map_response(no_store))
        .with_state(state)
}

/// Responses carry credentials or live position; nothing may cache them.
async fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// An error that renders as the documented JSON body.
#[derive(Debug)]
pub struct Failure {
    status: StatusCode,
    code: &'static str,
    message: String,
    challenge: bool,
}

impl Failure {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            challenge: false,
        }
    }

    fn unauthorized() -> Self {
        Self {
            challenge: true,
            ..Self::new(
                StatusCode::UNAUTHORIZED,
                error_code::UNAUTHORIZED,
                "a valid device credential is required",
            )
        }
    }

    fn too_many_requests() -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            error_code::TOO_MANY_REQUESTS,
            "too many requests from this address; wait and try again",
        )
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, error_code::BAD_REQUEST, message)
    }

    fn internal() -> Self {
        // Never expose the cause; it is logged server side.
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            error_code::INTERNAL,
            "the server could not complete the request",
        )
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let body = ApiError {
            code: self.code.to_owned(),
            message: self.message,
        };
        let mut response = (self.status, Json(body)).into_response();
        if self.challenge {
            response
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

async fn not_found() -> Failure {
    Failure::new(
        StatusCode::NOT_FOUND,
        error_code::NOT_FOUND,
        "no such endpoint",
    )
}

/// A request that carries a valid device credential.
#[derive(Debug)]
pub struct Authed {
    pub device_id: String,
}

impl FromRequestParts<AppState> for Authed {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Failure> {
        let header = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(Failure::unauthorized)?;
        let (scheme, token) = header.split_once(' ').ok_or_else(Failure::unauthorized)?;
        if !scheme.eq_ignore_ascii_case("bearer") {
            return Err(Failure::unauthorized());
        }
        state
            .registry
            .authenticate(token.trim())
            .map(|device_id| Authed { device_id })
            .ok_or_else(Failure::unauthorized)
    }
}

async fn server_info(
    State(state): State<AppState>,
    axum::Extension(peer): axum::Extension<Peer>,
) -> Result<Json<ServerInfo>, Failure> {
    if !state.anonymous.admit(peer.0.ip()) {
        return Err(Failure::too_many_requests());
    }
    Ok(Json(ServerInfo {
        server_id: state.server_id.to_string(),
        api_major: API_MAJOR,
        schema_version: SCHEMA_VERSION,
        display_name: state.display_name.to_string(),
    }))
}

async fn pair(
    State(state): State<AppState>,
    axum::Extension(peer): axum::Extension<Peer>,
    body: Result<Json<PairRequest>, JsonRejection>,
) -> Result<Json<Credential>, Failure> {
    if !state.anonymous.admit(peer.0.ip()) {
        return Err(Failure::too_many_requests());
    }
    let Json(request) = body.map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Failure::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                error_code::BAD_REQUEST,
                "the request body is too large",
            )
        } else {
            Failure::bad_request("expected {\"secret\", \"deviceName\"}")
        }
    })?;
    if request.secret.is_empty() || request.secret.len() > MAX_SECRET_CHARS {
        return Err(Failure::bad_request("invalid secret"));
    }
    if request.device_name.trim().is_empty() || request.device_name.chars().count() > MAX_NAME_CHARS
    {
        return Err(Failure::bad_request("invalid device name"));
    }

    // The secret is consumed here, before the administrator is asked. A device
    // that is denied must start over with a new QR code.
    // Counted before the secret is looked at, so requests sent at once cannot
    // all get in; only a wrong secret stays counted.
    if !state.wrong_secrets.admit(peer.0.ip()) {
        return Err(Failure::too_many_requests());
    }
    let redeemed = state.pairing.redeem(&request.secret);
    if !matches!(redeemed, Err(RedeemError::Rejected)) {
        state.wrong_secrets.forgive(peer.0.ip());
    }
    redeemed.map_err(|error| match error {
        RedeemError::Unavailable => Failure::new(
            StatusCode::FORBIDDEN,
            error_code::PAIRING_UNAVAILABLE,
            "pairing is not open; start it on the PC",
        ),
        RedeemError::Rejected => Failure::new(
            StatusCode::FORBIDDEN,
            error_code::PAIRING_REJECTED,
            "the pairing code is wrong",
        ),
    })?;

    let approval = ApprovalRequest {
        device_name: request.device_name.trim().to_owned(),
        peer: peer.0.ip(),
    };
    let approved = timeout(state.approval_timeout, state.approver.approve(approval))
        .await
        .unwrap_or(false);
    if !approved {
        return Err(Failure::new(
            StatusCode::FORBIDDEN,
            error_code::PAIRING_DENIED,
            "the PC did not approve this device",
        ));
    }

    match state.registry.add(&request.device_name) {
        Ok((device_id, token)) => Ok(Json(Credential { device_id, token })),
        Err(DeviceError::TooManyDevices) => Err(Failure::new(
            StatusCode::FORBIDDEN,
            error_code::TOO_MANY_DEVICES,
            "too many paired devices; remove one on the PC",
        )),
        Err(error) => {
            tracing::error!(%error, "could not store a newly paired device");
            Err(Failure::internal())
        }
    }
}

async fn refresh(State(state): State<AppState>, auth: Authed) -> Result<Json<Credential>, Failure> {
    match state.registry.rotate(&auth.device_id) {
        Ok(token) => Ok(Json(Credential {
            device_id: auth.device_id,
            token,
        })),
        Err(DeviceError::UnknownDevice) => Err(Failure::unauthorized()),
        Err(error) => {
            tracing::error!(%error, "could not rotate a device credential");
            Err(Failure::internal())
        }
    }
}

async fn game_status(State(state): State<AppState>, _auth: Authed) -> Json<GameStatusReport> {
    Json(status_report(&state.hub.current()))
}

async fn snapshot(State(state): State<AppState>, _auth: Authed) -> Json<TelemetrySnapshot> {
    Json((*state.hub.current()).clone())
}

#[derive(serde::Serialize)]
struct MapList {
    maps: Vec<MapSummary>,
}

/// The catalog reads the disk; keep that off the async workers.
async fn catalog_entries(state: &AppState) -> Result<Vec<MapEntry>, Failure> {
    let catalog = Arc::clone(&state.maps);
    tokio::task::spawn_blocking(move || catalog.list())
        .await
        .map_err(|_| Failure::internal())
}

async fn find_map(state: &AppState, map_id: &str) -> Result<MapEntry, Failure> {
    // The id only picks among entries the catalog lists; it never becomes a path.
    catalog_entries(state)
        .await?
        .into_iter()
        .find(|entry| entry.summary.map_id == map_id)
        .ok_or_else(|| Failure::new(StatusCode::NOT_FOUND, error_code::NOT_FOUND, "no such map"))
}

async fn list_maps(State(state): State<AppState>, _auth: Authed) -> Result<Json<MapList>, Failure> {
    let maps = catalog_entries(&state)
        .await?
        .into_iter()
        .map(|entry| entry.summary)
        .collect();
    Ok(Json(MapList { maps }))
}

async fn map_manifest(
    State(state): State<AppState>,
    _auth: Authed,
    Path(map_id): Path<String>,
) -> Result<Response, Failure> {
    let entry = find_map(&state, &map_id).await?;
    Ok((
        [(CONTENT_TYPE, HeaderValue::from_static("application/json"))],
        entry.manifest,
    )
        .into_response())
}

fn header_text<'a>(headers: &'a HeaderMap, name: &axum::http::HeaderName) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// Serves a package, whole or one range of it, with its SHA-256 as the ETag so
/// that an interrupted download resumes against the same bytes (`If-Range`).
async fn map_package(
    State(state): State<AppState>,
    _auth: Authed,
    Path(map_id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};

    let entry = find_map(&state, &map_id).await?;
    let size = entry.summary.package_size;
    let tag = maps::etag(&entry.summary.sha256);
    let tag_value = HeaderValue::from_str(&tag).map_err(|_| Failure::internal())?;

    if header_text(&headers, &IF_NONE_MATCH).is_some_and(|v| maps::etag_listed(v, &tag)) {
        let mut response = StatusCode::NOT_MODIFIED.into_response();
        response.headers_mut().insert(ETAG, tag_value);
        return Ok(response);
    }

    // A range applies only if the client's copy is of this very package.
    let range = match header_text(&headers, &RANGE) {
        Some(value) if header_text(&headers, &IF_RANGE).is_none_or(|v| v.trim() == tag) => {
            maps::parse_range(value, size)
        }
        _ => RangeOutcome::Whole,
    };
    let (status, start, length) = match range {
        RangeOutcome::Whole => (StatusCode::OK, 0, size),
        RangeOutcome::Partial { start, end } => {
            (StatusCode::PARTIAL_CONTENT, start, end - start + 1)
        }
        RangeOutcome::Unsatisfiable => {
            let body = ApiError {
                code: error_code::RANGE_NOT_SATISFIABLE.to_owned(),
                message: "the range is outside the package".to_owned(),
            };
            let mut response = (StatusCode::RANGE_NOT_SATISFIABLE, Json(body)).into_response();
            if let Ok(value) = HeaderValue::from_str(&format!("bytes */{size}")) {
                response.headers_mut().insert(CONTENT_RANGE, value);
            }
            response.headers_mut().insert(ETAG, tag_value);
            return Ok(response);
        }
    };

    let permit = Arc::clone(&state.download_slots)
        .try_acquire_owned()
        .map_err(|_| {
            Failure::new(
                StatusCode::SERVICE_UNAVAILABLE,
                error_code::TOO_MANY_DOWNLOADS,
                "too many downloads in progress; try again shortly",
            )
        })?;

    let mut file = tokio::fs::File::open(&entry.package)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "a listed map package could not be opened");
            Failure::new(
                StatusCode::NOT_FOUND,
                error_code::NOT_FOUND,
                "the map is not available",
            )
        })?;
    // The file may have been replaced after it was listed.
    match file.metadata().await {
        Ok(meta) if meta.len() == size => {}
        _ => {
            return Err(Failure::new(
                StatusCode::CONFLICT,
                error_code::MAP_CHANGED,
                "the map changed while it was being served; fetch the list again",
            ));
        }
    }
    if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return Err(Failure::internal());
    }

    // The permit lives as long as the body does, so a slot frees when the
    // transfer ends or the client goes away.
    let stream = tokio_util::io::ReaderStream::with_capacity(file.take(length), 64 * 1024).map(
        move |chunk| {
            let _held = &permit;
            chunk
        },
    );
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = status;
    let out = response.headers_mut();
    out.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    out.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    out.insert(ETAG, tag_value);
    out.insert(CONTENT_LENGTH, HeaderValue::from(length));
    if status == StatusCode::PARTIAL_CONTENT {
        let value = format!("bytes {start}-{}/{size}", start + length - 1);
        out.insert(
            CONTENT_RANGE,
            HeaderValue::from_str(&value).map_err(|_| Failure::internal())?,
        );
    }
    Ok(response)
}

/// `PUT /api/v1/navigation/destination`: lead to this point instead of the job.
async fn set_destination(
    State(state): State<AppState>,
    _auth: Authed,
    body: Result<Json<SetDestination>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    let Json(point) =
        body.map_err(|_| Failure::bad_request("expected {\"x\", \"z\"} in world meters"))?;
    if state
        .navigator
        .set_destination(point.x, point.z, point.label.as_deref())
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure::bad_request("the point is not a position"))
    }
}

/// `PUT /api/v1/navigation/mode`: what routes should be, for every device.
async fn set_navigation_mode(
    State(state): State<AppState>,
    _auth: Authed,
    body: Result<Json<SetNavigationMode>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    let Json(ask) = body.map_err(|_| {
        Failure::bad_request("expected {\"mode\": \"best\", \"shortest\" or \"small_roads\"}")
    })?;
    // It is written to disk.
    let navigator = Arc::clone(&state.navigator);
    tokio::task::spawn_blocking(move || navigator.set_mode(ask.mode))
        .await
        .map_err(|_| Failure::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/v1/navigation/stops`: the gas stations, rest places, repair
/// services or garages quickest to reach, to choose among. Leads nowhere by itself.
async fn nearby_stops(
    State(state): State<AppState>,
    _auth: Authed,
    body: Result<Json<NearbyStops>, JsonRejection>,
) -> Result<Json<StopList>, Failure> {
    let Json(ask) = body.map_err(|_| {
        Failure::bad_request("expected {\"kind\": \"fuel\", \"rest\", \"repair\" or \"garage\"}")
    })?;
    let navigator = Arc::clone(&state.navigator);
    let found = tokio::task::spawn_blocking(move || navigator.nearby_stops(ask.kind))
        .await
        .map_err(|_| Failure::internal())?;
    match found {
        Some(stops) if !stops.is_empty() => Ok(Json(StopList { stops })),
        _ => Err(Failure::new(
            StatusCode::NOT_FOUND,
            error_code::NOT_FOUND,
            "no stop of this kind can be reached",
        )),
    }
}

/// `POST /api/v1/navigation/checkpoints`: lead by the checkpoints of the in-game
/// map, as the newest save of the running profile has them.
async fn lead_by_checkpoints(
    State(state): State<AppState>,
    _auth: Authed,
) -> Result<Json<GameCheckpoints>, Failure> {
    let slot = Arc::clone(&state.checkpoint_slot)
        .acquire_owned()
        .await
        .map_err(|_| Failure::internal())?;
    if !state.checkpoints.is_on() {
        return Err(Failure::new(
            StatusCode::FORBIDDEN,
            error_code::CHECKPOINTS_OFF,
            "switched off on the PC",
        ));
    }
    let now = state.hub.current();
    let source = Arc::clone(&state.checkpoints);
    let navigator = Arc::clone(&state.navigator);
    let answer = tokio::task::spawn_blocking(move || {
        // Held until the save is read, also when the device has gone.
        let _slot = slot;
        navigator.lead_by(&source.checkpoints(&now)?)
    })
    .await
    .map_err(|_| Failure::internal())?;
    answer.map(Json).ok_or_else(|| {
        Failure::new(
            StatusCode::NOT_FOUND,
            error_code::NOT_FOUND,
            "no save of the running profile can be read, or the map has no route data",
        )
    })
}

/// The longest search, in characters.
const MAX_QUERY_CHARS: usize = 64;

/// `POST /api/v1/navigation/search`: the cities and companies of the running
/// map that are called so.
async fn search_places(
    State(state): State<AppState>,
    _auth: Authed,
    body: Result<Json<PlaceSearch>, JsonRejection>,
) -> Result<Json<PlaceList>, Failure> {
    let Json(search) = body.map_err(|_| Failure::bad_request("expected {\"query\"}"))?;
    if search.query.chars().count() > MAX_QUERY_CHARS {
        return Err(Failure::bad_request("the query is too long"));
    }
    let navigator = Arc::clone(&state.navigator);
    let found = tokio::task::spawn_blocking(move || navigator.search_places(&search.query))
        .await
        .map_err(|_| Failure::internal())?;
    match found {
        Some(places) => Ok(Json(PlaceList { places })),
        None => Err(Failure::new(
            StatusCode::NOT_FOUND,
            error_code::NOT_FOUND,
            "no place names for this map",
        )),
    }
}

/// `POST /api/v1/navigation/locate`: the city nearest to a point and the
/// country it is in. Leads nowhere.
async fn locate_point(
    State(state): State<AppState>,
    _auth: Authed,
    body: Result<Json<WhereIs>, JsonRejection>,
) -> Result<Json<Whereabouts>, Failure> {
    let Json(ask) = body.map_err(|_| Failure::bad_request("expected {\"x\", \"z\"}"))?;
    if !ask.x.is_finite() || !ask.z.is_finite() {
        return Err(Failure::bad_request("x and z must be numbers"));
    }
    match state.navigator.locate(ask.x, ask.z) {
        Some(found) => Ok(Json(found)),
        None => Err(Failure::new(
            StatusCode::NOT_FOUND,
            error_code::NOT_FOUND,
            "no place names for this map",
        )),
    }
}

/// `POST /api/v1/navigation/distance`: how far a point is from the truck by road
/// and by ferry or train. Leads nowhere.
async fn way_to_point(
    State(state): State<AppState>,
    _auth: Authed,
    body: Result<Json<WhereIs>, JsonRejection>,
) -> Result<Json<Way>, Failure> {
    let Json(ask) = body.map_err(|_| Failure::bad_request("expected {\"x\", \"z\"}"))?;
    let navigator = Arc::clone(&state.navigator);
    let way = tokio::task::spawn_blocking(move || navigator.way_to(ask.x, ask.z))
        .await
        .map_err(|_| Failure::internal())?;
    way.map(Json).ok_or_else(|| {
        Failure::new(
            StatusCode::NOT_FOUND,
            error_code::NOT_FOUND,
            "no way there is known",
        )
    })
}

/// `POST /api/v1/navigation/via`: stop here before the destination.
async fn add_via(
    State(state): State<AppState>,
    _auth: Authed,
    body: Result<Json<AddVia>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    let Json(via) =
        body.map_err(|_| Failure::bad_request("expected {\"x\", \"z\"} in world meters"))?;
    match state
        .navigator
        .add_via(via.x, via.z, via.label.as_deref(), via.kind)
    {
        ViaOutcome::Added => Ok(StatusCode::NO_CONTENT),
        ViaOutcome::NotAPosition => Err(Failure::bad_request("the point is not a position")),
        ViaOutcome::Full => Err(Failure::new(
            StatusCode::CONFLICT,
            error_code::TOO_MANY_VIAS,
            "the route has as many stops as it can",
        )),
    }
}

/// `DELETE /api/v1/navigation/via/{id}`: leave out a stop. One that is gone,
/// as after it was reached, is no error.
async fn remove_via(
    State(state): State<AppState>,
    _auth: Authed,
    id: Result<Path<u32>, PathRejection>,
) -> Result<StatusCode, Failure> {
    let Path(id) = id.map_err(|_| Failure::bad_request("the id is not a number"))?;
    state.navigator.remove_via(id);
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/v1/navigation/destination`: forget the chosen point and the
/// stops on the way.
async fn clear_destination(State(state): State<AppState>, _auth: Authed) -> StatusCode {
    state.navigator.clear_destination();
    StatusCode::NO_CONTENT
}

/// `GET /api/v1/navigation/route`: the route as it stands.
async fn current_route(State(state): State<AppState>, _auth: Authed) -> Json<RouteUpdate> {
    Json((*state.navigator.current()).clone())
}

async fn stream(
    State(state): State<AppState>,
    auth: Authed,
    upgrade: WebSocketUpgrade,
) -> Result<Response, Failure> {
    let permit = Arc::clone(&state.stream_slots)
        .try_acquire_owned()
        .map_err(|_| {
            Failure::new(
                StatusCode::SERVICE_UNAVAILABLE,
                error_code::TOO_MANY_CONNECTIONS,
                "too many open streams",
            )
        })?;
    Ok(upgrade
        // Clients only ever send presses of buttons, pings and closes.
        .max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |socket| run_stream(socket, state, auth.device_id, permit)))
}

async fn send(socket: &mut WebSocket, message: &StreamMessage) -> bool {
    let Ok(text) = serde_json::to_string(message) else {
        return false;
    };
    matches!(
        timeout(SEND_TIMEOUT, socket.send(Message::Text(text.into()))).await,
        Ok(Ok(()))
    )
}

/// Tell the client why, then close properly. Dropping the connection right
/// after the last message can reset it before the client has read that message.
async fn goodbye(mut socket: WebSocket, reason: &str) {
    let _ = send(
        &mut socket,
        &StreamMessage::Bye {
            reason: reason.to_owned(),
        },
    )
    .await;
    let close = Message::Close(Some(CloseFrame {
        code: close_code::NORMAL,
        reason: reason.to_owned().into(),
    }));
    if timeout(SEND_TIMEOUT, socket.send(close)).await.is_ok() {
        // Wait briefly for the client's own close, so both sides finish cleanly.
        let _ = timeout(Duration::from_secs(1), async {
            while let Some(Ok(message)) = socket.recv().await {
                if matches!(message, Message::Close(_)) {
                    break;
                }
            }
        })
        .await;
    }
}

/// Take a message of a device. One of a newer app, or that says nothing this
/// server knows, is skipped.
fn press(buttons: &mut ButtonBox, text: &str) {
    let now = std::time::Instant::now();
    if buttons.admits(now)
        && let Ok(ClientMessage::Input { button, action }) = serde_json::from_str(text)
    {
        buttons.act(&button, action, now);
    }
}

async fn run_stream(
    mut socket: WebSocket,
    state: AppState,
    device_id: String,
    _permit: OwnedSemaphorePermit,
) {
    let _present = state.registry.streaming(&device_id);
    let mut snapshots = state.hub.subscribe();
    let mut routes = state.navigator.subscribe();
    let mut revocations = state.registry.subscribe_revocations();
    // Revoked between authenticating and subscribing: the broadcast was missed.
    if !state.registry.contains(&device_id) {
        return goodbye(socket, "revoked").await;
    }

    let current = snapshots.borrow_and_update().clone();
    let mut last_report = status_report(&current);
    let mut buttons = state.controls.button_box();
    let mut controls = state.controls.tick(&current, std::time::Instant::now());
    let opening = [
        StreamMessage::Hello {
            schema_version: SCHEMA_VERSION,
            server_id: state.server_id.to_string(),
            device_id: device_id.clone(),
            guidance: true,
        },
        StreamMessage::GameStatus(last_report.clone()),
        StreamMessage::Snapshot(Box::new((*current).clone())),
        StreamMessage::Route(Box::new((*routes.borrow_and_update().clone()).clone())),
        StreamMessage::Controls { state: controls },
    ];
    for message in &opening {
        if !send(&mut socket, message).await {
            return;
        }
    }

    // A slow client skips states instead of queueing them: the watch channel
    // keeps only the newest.
    let mut tick = interval(STREAM_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut ping = interval(PING_EVERY);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_heard = Instant::now();

    loop {
        tokio::select! {
            _ = tick.tick() => {
                let game = Arc::clone(&snapshots.borrow());
                let now = state.controls.tick(&game, std::time::Instant::now());
                if now != controls {
                    if !send(&mut socket, &StreamMessage::Controls { state: now }).await { return; }
                    controls = now;
                }
                if snapshots.has_changed().unwrap_or(false) {
                    let current = snapshots.borrow_and_update().clone();
                    let report = status_report(&current);
                    if report != last_report {
                        if !send(&mut socket, &StreamMessage::GameStatus(report.clone())).await { return; }
                        last_report = report;
                    }
                    if !send(&mut socket, &StreamMessage::Snapshot(Box::new((*current).clone()))).await { return; }
                }
            }
            changed = routes.changed() => {
                if changed.is_err() { return; }
                let route = (**routes.borrow_and_update()).clone();
                if !send(&mut socket, &StreamMessage::Route(Box::new(route))).await { return; }
            }
            _ = ping.tick() => {
                if last_heard.elapsed() > IDLE_LIMIT { return; }
                if !matches!(timeout(SEND_TIMEOUT, socket.send(Message::Ping(Vec::new().into()))).await, Ok(Ok(()))) { return; }
            }
            revoked = revocations.recv() => {
                let gone = match revoked {
                    Ok(id) => id == device_id,
                    Err(broadcast::error::RecvError::Lagged(_)) => !state.registry.contains(&device_id),
                    Err(broadcast::error::RecvError::Closed) => true,
                };
                if gone {
                    // Before the goodbye, which waits for the device.
                    drop(buttons);
                    return goodbye(socket, "revoked").await;
                }
            }
            incoming = socket.recv() => match incoming {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(message)) => {
                    last_heard = Instant::now();
                    if let Message::Text(text) = message {
                        press(&mut buttons, &text);
                    }
                }
            },
        }
    }
}
