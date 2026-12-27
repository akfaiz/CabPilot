//! The CabPilot route end to end: a destination chosen on a device, or the
//! job's, through the real server and stream, on a graph built by hand.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use cabpilot_protocol::messages::{
    CoachJob, CoachStop, DestinationSource, GameKind, GameStatus, Guidance, JobPlaces, LaneWay,
    NavigationMode, Position, RouteProgress, RouteStatus, RouteUpdate, StopKind, StreamMessage,
    StretchKind, TelemetrySnapshot, TripWarning, TurnKind,
};
use companion_server::navigation::{
    Navigator, NoRoutes, RouteSource, SavedCheckpoints, spawn_stage,
};
use companion_server::pairing::AutoApprove;
use companion_server::telemetry::{TelemetryHub, disconnected_snapshot};
use hyper::StatusCode;
use map_route::{EdgeKind, GraphBuilder, Lane, Lanes, LineKind, RoadClass, Router, Way};
use support::{Harness, Socket, next_message};
use telemetry_ipc::frame::job::token;

const MAP: &str = "blake3:test-map";

/// A road along the x axis from 0 to 3000 m, two ways, with a depot at 2500 m.
#[derive(Debug)]
struct OneRoad(Arc<Router>);

impl OneRoad {
    fn new() -> Arc<Self> {
        let mut b = GraphBuilder::new();
        let at: Vec<u32> = [0.0, 1000.0, 2000.0, 3000.0]
            .iter()
            .map(|&x| b.add_vertex([x, 0.0]))
            .collect();
        for pair in at.windows(2) {
            let (a, c) = (b.vertex_position(pair[0]), b.vertex_position(pair[1]));
            assert!(b.add_edge(pair[0], pair[1], vec![a, c], 20.0, 1.0));
            assert!(b.add_edge(pair[1], pair[0], vec![c, a], 20.0, 1.0));
        }
        b.add_place(token("lyon"), token("tradeaux"), [2500.0, 6.0]);
        b.add_place(token("lyon"), 0, [2600.0, 0.0]);
        b.add_place(token("paris"), token("posped"), [900.0, 6.0]);
        b.add_stop(map_route::StopKind::Fuel, [900.0, 5.0]);
        b.add_stop(map_route::StopKind::Fuel, [1700.0, 5.0]);
        b.add_stop(map_route::StopKind::Garage, [2300.0, 5.0]);
        b.add_coach_stop(false, token("lyon"), [1500.0, 5.0]);
        b.add_coach_stop(true, token("viewpoint"), [2900.0, 5.0]);
        b.name_city(token("lyon"), "Lyon");
        b.name_country_of_city(token("lyon"), "France");
        b.name_company(token("tradeaux"), "Tradeaux");
        Arc::new(Self(Arc::new(Router::new(b.finish(MAP)))))
    }
}

impl RouteSource for OneRoad {
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>> {
        (source_map_id == MAP).then(|| Arc::clone(&self.0))
    }
}

/// A snapshot of the truck driving east along the road at `x`.
fn driving(x: f64, map: Option<&str>, job: Option<JobPlaces>) -> TelemetrySnapshot {
    let mut s = disconnected_snapshot(1);
    s.session_id = "session".into();
    s.game = GameKind::Ets2;
    s.game_status = GameStatus::Driving;
    s.source_map_id = map.map(str::to_owned);
    s.vehicle.speed_mps = Some(20.0);
    // 0.75 turns counterclockwise from north is east.
    s.position = Some(Position {
        x,
        y: 0.0,
        z: 1.5,
        heading_rad: 3.0 * std::f64::consts::FRAC_PI_2,
    });
    s.job = job;
    s
}

async fn route_message(
    socket: &mut Socket,
    input: &TelemetryHub,
    mut at: impl FnMut() -> TelemetrySnapshot,
) -> RouteUpdate {
    for _ in 0..60 {
        input.publish(at());
        while let Some(message) = next_message(socket, Duration::from_millis(150)).await {
            if let StreamMessage::Route(route) = message {
                return *route;
            }
        }
    }
    panic!("no route message arrived");
}

async fn started() -> (Harness, Arc<TelemetryHub>, String) {
    started_on(OneRoad::new()).await
}

async fn started_on(source: Arc<dyn RouteSource>) -> (Harness, Arc<TelemetryHub>, String) {
    let server = Harness::start_routing(
        std::env::temp_dir().join(format!("cabpilot-nav-{:016x}", support::rand_u64())),
        AutoApprove,
        |_| {},
        source,
    )
    .await;
    let input = TelemetryHub::new();
    spawn_stage(
        &tokio::runtime::Handle::current(),
        Arc::clone(&input),
        Arc::clone(&server.hub),
        Arc::clone(&server.navigator),
    );
    let (_, token) = server.pair_device("Tablet").await;
    (server, input, token)
}

/// A long road along the x axis, and 100 m beside it a yard nothing connects to.
#[derive(Debug)]
struct RoadAndYard(Arc<Router>);

impl RoadAndYard {
    fn new() -> Arc<Self> {
        let mut b = GraphBuilder::new();
        let mut road = |from: [f32; 2], to: [f32; 2], count: u16| {
            let step = |i: u16| {
                [
                    from[0] + (to[0] - from[0]) * f32::from(i) / f32::from(count),
                    from[1],
                ]
            };
            let at: Vec<u32> = (0..=count).map(|i| b.add_vertex(step(i))).collect();
            for i in 0..count {
                let (a, c) = (step(i), step(i + 1));
                let (u, v) = (at[usize::from(i)], at[usize::from(i) + 1]);
                assert!(b.add_edge(u, v, vec![a, c], 20.0, 1.0));
                assert!(b.add_edge(v, u, vec![c, a], 20.0, 1.0));
            }
        };
        road([0.0, 0.0], [11_000.0, 0.0], 1100);
        road([60.0, 100.0], [140.0, 100.0], 2);
        Arc::new(Self(Arc::new(Router::new(b.finish(MAP)))))
    }
}

impl RouteSource for RoadAndYard {
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>> {
        (source_map_id == MAP).then(|| Arc::clone(&self.0))
    }
}

#[tokio::test]
async fn a_truck_in_a_cut_off_yard_keeps_the_route_from_the_road_beside_it() {
    let (server, input, token) = started_on(RoadAndYard::new()).await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let in_yard = || {
        let mut s = driving(100.0, Some(MAP), None);
        if let Some(p) = &mut s.position {
            p.z = 100.0;
        }
        s
    };
    route_message(&mut socket, &input, in_yard).await;
    let status = client
        .put(
            "/api/v1/navigation/destination",
            Some(&token),
            r#"{"x":2400.0,"z":0.0}"#,
        )
        .await
        .status;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let ready = route_message(&mut socket, &input, in_yard).await;
    assert_eq!(ready.status, RouteStatus::Ready, "{ready:?}");
    assert!(ready.line[1].abs() < 2.0, "{:?}", &ready.line[..2]);

    // Standing off the line for longer than a truck may be lost.
    let until = std::time::Instant::now() + Duration::from_secs(4);
    while std::time::Instant::now() < until {
        input.publish(in_yard());
        if let Some(StreamMessage::Route(update)) =
            next_message(&mut socket, Duration::from_millis(150)).await
        {
            panic!("the route was looked for again: {update:?}");
        }
    }
}

/// A long road along the x axis, and a depot beside it whose gate, on the far side
/// from the road, leads there by a road of its own. With `yard` the map knows the depot's ground.
#[derive(Debug)]
struct RoadAndDepot(Arc<Router>);

const GATE: [f32; 2] = [100.0, 150.0];

impl RoadAndDepot {
    fn new(yard: bool) -> Arc<Self> {
        let mut b = GraphBuilder::new();
        let two_way = |b: &mut GraphBuilder, u: u32, v: u32| {
            let (a, c) = (b.vertex_position(u), b.vertex_position(v));
            assert!(b.add_edge(u, v, vec![a, c], 20.0, 1.0));
            assert!(b.add_edge(v, u, vec![c, a], 20.0, 1.0));
        };
        let road: Vec<u32> = (0..=1100_u16)
            .map(|i| b.add_vertex([f32::from(i) * 10.0, 0.0]))
            .collect();
        for pair in road.windows(2) {
            two_way(&mut b, pair[0], pair[1]);
        }
        let gate = b.add_vertex(GATE);
        let corner = b.add_vertex([0.0, 150.0]);
        two_way(&mut b, gate, corner);
        two_way(&mut b, corner, road[0]);
        if yard {
            let ground = vec![[100.0, 30.0], [300.0, 30.0], [300.0, 200.0], [100.0, 200.0]];
            // It is entered by the first gate; the second is on the road.
            assert!(b.add_yard(ground, vec![gate, road[45]]));
            b.add_place(token("lyon"), token("tradeaux"), GATE);
        }
        Arc::new(Self(Arc::new(Router::new(b.finish(MAP)))))
    }
}

impl RouteSource for RoadAndDepot {
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>> {
        (source_map_id == MAP).then(|| Arc::clone(&self.0))
    }
}

/// A truck standing at `x`, `z`, facing east.
fn standing(x: f64, z: f64) -> TelemetrySnapshot {
    let mut s = driving(x, Some(MAP), None);
    s.vehicle.speed_mps = Some(0.0);
    s.position.as_mut().unwrap().z = z;
    s
}

/// The start of the route a truck at `x`, `z` gets on `source` to a point far east on the road.
async fn start_of_route(
    source: Arc<RoadAndDepot>,
    (x, z): (f64, f64),
) -> ([f64; 2], Socket, Arc<TelemetryHub>, Harness) {
    let (server, input, token) = started_on(source).await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let status = client
        .put(
            "/api/v1/navigation/destination",
            Some(&token),
            r#"{"x":2400.0,"z":0.0}"#,
        )
        .await
        .status;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let line = loop {
        let route = route_message(&mut socket, &input, || standing(x, z)).await;
        if route.status == RouteStatus::Ready {
            break route.line;
        }
    };
    let start = [f64::from(line[0]), f64::from(line[1])];
    (start, socket, input, server)
}

fn is_near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 2.0
}

#[tokio::test]
async fn a_truck_in_a_depot_is_led_out_by_the_gate_not_through_the_fence() {
    // 60 m from the road beyond the fence, 175 m from the gate.
    let (start, mut socket, input, _server) =
        start_of_route(RoadAndDepot::new(true), (250.0, 60.0)).await;
    assert!(is_near(start, GATE.map(f64::from)), "{start:?}");

    // Parked there, it keeps that route, though the road is nearer than its start.
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < until {
        input.publish(standing(250.0, 60.0));
        if let Some(StreamMessage::Route(update)) =
            next_message(&mut socket, Duration::from_millis(150)).await
        {
            panic!("the route was looked for again: {update:?}");
        }
    }
}

#[tokio::test]
async fn a_truck_in_the_yard_of_its_destination_has_arrived() {
    // 165 m from another gate, 220 m from the one the company is reached by.
    let at_the_depot = || {
        let mut s = standing(290.0, 40.0);
        s.game_status = GameStatus::Paused;
        s.job = to_tradeaux();
        s
    };
    let (server, input, token) = started_on(RoadAndDepot::new(true)).await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let ready = loop {
        let route = route_message(&mut socket, &input, at_the_depot).await;
        if route.status == RouteStatus::Ready {
            break route;
        }
    };
    assert_eq!(ready.length_m, Some(0.0), "{ready:?}");
    let until = std::time::Instant::now() + Duration::from_secs(5);
    let mut arrived = false;
    while std::time::Instant::now() < until {
        input.publish(at_the_depot());
        match next_message(&mut socket, Duration::from_millis(150)).await {
            Some(StreamMessage::Route(update)) => {
                panic!("the route was looked for again: {update:?}")
            }
            Some(StreamMessage::Snapshot(s)) => {
                arrived |= s.route.is_some_and(|route| route.arrived);
            }
            _ => {}
        }
    }
    assert!(arrived);
}

#[tokio::test]
async fn a_route_not_reached_yet_begins_again_on_a_road_the_truck_comes_nearer_to() {
    // The map does not know the depot's ground: the nearest road is taken.
    let (start, mut socket, input, _server) =
        start_of_route(RoadAndDepot::new(false), (250.0, 60.0)).await;
    assert!(is_near(start, [250.0, 0.0]), "{start:?}");
    // At 100 m from that route it is not lost yet (60 + 45 m), but the gate is 51 m away.
    let again = route_message(&mut socket, &input, || standing(110.0, 100.0)).await;
    assert_eq!(again.status, RouteStatus::Ready, "{again:?}");
    let start = [f64::from(again.line[0]), f64::from(again.line[1])];
    assert!(is_near(start, GATE.map(f64::from)), "{start:?}");
}

#[tokio::test]
async fn a_chosen_point_gets_a_route_with_progress_and_ends_when_reached() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    // Hello, status, snapshot and an idle route first.
    let opening = route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
    assert_eq!(opening.status, RouteStatus::Idle);
    assert!(opening.line.is_empty());

    // Not for strangers; not for nonsense.
    let body = r#"{"x":2400.0,"z":0.0}"#;
    let path = "/api/v1/navigation/destination";
    assert_eq!(
        client.put(path, None, body).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client.put(path, Some(&token), r#"{"x":1}"#).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        client
            .put(path, Some(&token), r#"{"x":1e400,"z":0}"#)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        client.put(path, Some(&token), body).await.status,
        StatusCode::NO_CONTENT
    );

    let ready = route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
    assert_eq!(ready.status, RouteStatus::Ready, "{ready:?}");
    assert!(ready.revision > opening.revision);
    let destination = ready.destination.as_ref().unwrap();
    assert_eq!(destination.source, DestinationSource::User);
    assert_eq!((destination.x, destination.z), (2400.0, 0.0));
    // From the truck at x = 100 to the road point nearest the destination.
    let length = ready.length_m.unwrap();
    assert!((length - 2300.0).abs() < 5.0, "{length}");
    assert_eq!(ready.stretches, [], "plain road all the way");
    assert_eq!(ready.line.len() % 2, 0);
    let (first, last) = (&ready.line[..2], &ready.line[ready.line.len() - 2..]);
    assert!((first[0] - 100.0).abs() < 2.0, "{first:?}");
    assert!((last[0] - 2400.0).abs() < 2.0, "{last:?}");
    // The same route is there for a device that connects later.
    let reply = client.get("/api/v1/navigation/route", Some(&token)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["revision"], ready.revision);

    // Progress rides in the snapshots, against the revision of the line.
    let mut remaining = None;
    for _ in 0..40 {
        input.publish(driving(1400.0, Some(MAP), None));
        if let Some(StreamMessage::Snapshot(s)) =
            next_message(&mut socket, Duration::from_millis(150)).await
            && let Some(route) = s
                .route
                .filter(|r| (r.remaining_distance_m - 1000.0).abs() < 20.0)
        {
            remaining = Some(route);
            break;
        }
    }
    let progress = remaining.expect("progress along the route");
    assert_eq!(progress.revision, ready.revision);
    assert!(
        progress.remaining_time_s > 40.0 && progress.remaining_time_s < 60.0,
        "{progress:?}"
    );
    assert!(progress.off_route_m < 3.0 && !progress.arrived);
    assert_eq!(
        (progress.crossing_distance_m, progress.crossing_time_s),
        (Some(0.0), Some(0.0)),
        "no ferry ahead is told as none, not as unknown"
    );

    // Reaching it clears a chosen point: the route goes away.
    let idle = route_message(&mut socket, &input, || driving(2399.0, Some(MAP), None)).await;
    assert_eq!(idle.status, RouteStatus::Idle, "{idle:?}");
}

#[tokio::test]
async fn the_jobs_destination_is_led_to_and_a_chosen_point_wins_over_it() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let job = || {
        Some(JobPlaces {
            destination_city: Some("lyon".into()),
            destination_company: Some("tradeaux".into()),
            source_city: Some("paris".into()),
            source_company: None,
            ..JobPlaces::default()
        })
    };
    let ready = loop {
        let route = route_message(&mut socket, &input, || driving(100.0, Some(MAP), job())).await;
        if route.status == RouteStatus::Ready {
            break route;
        }
    };
    let destination = ready.destination.as_ref().unwrap();
    assert_eq!(destination.source, DestinationSource::Job);
    assert_eq!(destination.label.as_deref(), Some("Tradeaux, Lyon"));
    assert_eq!((destination.x, destination.z), (2500.0, 6.0));
    assert!((ready.length_m.unwrap() - 2400.0).abs() < 5.0);

    // The player puts a point on the tablet: it wins.
    let path = "/api/v1/navigation/destination";
    assert_eq!(
        client
            .put(path, Some(&token), r#"{"x":500.0,"z":0.0}"#)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let chosen = loop {
        let route = route_message(&mut socket, &input, || driving(100.0, Some(MAP), job())).await;
        if route
            .destination
            .as_ref()
            .is_some_and(|d| d.source == DestinationSource::User)
        {
            break route;
        }
    };
    assert!((chosen.length_m.unwrap() - 400.0).abs() < 5.0);

    // And forgetting it goes back to the job.
    assert_eq!(
        client.delete(path, Some(&token)).await.status,
        StatusCode::NO_CONTENT
    );
    loop {
        let route = route_message(&mut socket, &input, || driving(100.0, Some(MAP), job())).await;
        if route.status == RouteStatus::Ready
            && route
                .destination
                .as_ref()
                .is_some_and(|d| d.source == DestinationSource::Job)
        {
            break;
        }
    }

    // Delivered: the game says there is no job, and the route is gone.
    let idle = loop {
        let route = route_message(&mut socket, &input, || {
            driving(100.0, Some(MAP), Some(JobPlaces::default()))
        })
        .await;
        if route.status == RouteStatus::Idle {
            break route;
        }
    };
    assert!(idle.line.is_empty() && idle.destination.is_none());
}

#[tokio::test]
async fn a_load_still_to_be_picked_up_is_led_to_first() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let job = |loaded| {
        Some(JobPlaces {
            destination_city: Some("lyon".into()),
            destination_company: Some("tradeaux".into()),
            source_city: Some("paris".into()),
            source_company: Some("posped".into()),
            cargo_loaded: Some(loaded),
            ..JobPlaces::default()
        })
    };
    let pickup = loop {
        let route = route_message(&mut socket, &input, || {
            driving(100.0, Some(MAP), job(false))
        })
        .await;
        if route.status == RouteStatus::Ready {
            break route;
        }
    };
    let destination = pickup.destination.unwrap();
    assert_eq!(destination.source, DestinationSource::Job);
    assert_eq!(destination.label.as_deref(), Some("Posped, Paris"));
    assert_eq!((destination.x, destination.z), (900.0, 6.0));

    let delivery = loop {
        let route =
            route_message(&mut socket, &input, || driving(100.0, Some(MAP), job(true))).await;
        if route.status == RouteStatus::Ready
            && route.destination.as_ref().is_some_and(|d| d.x == 2500.0)
        {
            break route;
        }
    };
    assert_eq!(
        delivery.destination.unwrap().label.as_deref(),
        Some("Tradeaux, Lyon")
    );
}

fn to_tradeaux() -> Option<JobPlaces> {
    Some(JobPlaces {
        destination_city: Some("lyon".into()),
        destination_company: Some("tradeaux".into()),
        ..JobPlaces::default()
    })
}

/// A coach job by way of the city's station to a viewpoint, driving to stop `next`.
fn by_coach(next: u32) -> Option<JobPlaces> {
    let stop = |kind: &str, id: &str, name: Option<&str>| CoachStop {
        kind: Some(kind.into()),
        id: Some(id.into()),
        name: name.map(str::to_owned),
        ..CoachStop::default()
    };
    Some(JobPlaces {
        // The stage's city is no place to lead to: its coach station is.
        destination_city: Some("lyon".into()),
        coach: Some(CoachJob {
            stops: vec![
                stop("city", "nowhere", None),
                stop("city", "lyon", Some("Lyon")),
                stop("tourist", "viewpoints.viewpoint", None),
            ],
            next,
        }),
        ..JobPlaces::default()
    })
}

#[tokio::test]
async fn a_coach_is_led_to_the_next_stop_of_its_job() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    for (next, x, label) in [(1, 1500.0, "Lyon"), (2, 2900.0, "Viewpoint")] {
        let job = by_coach(next);
        let mut route = None;
        for _ in 0..20 {
            let got = route_message(&mut socket, &input, || {
                driving(100.0, Some(MAP), job.clone())
            })
            .await;
            let to_stop = got.destination.as_ref().is_some_and(|d| d.x == x);
            if got.status == RouteStatus::Ready && to_stop {
                route = Some(got);
                break;
            }
        }
        let route = route.expect("a route to the stop");
        let destination = route.destination.unwrap();
        assert_eq!(destination.source, DestinationSource::Job);
        assert_eq!(destination.label.as_deref(), Some(label));
        assert!((route.length_m.unwrap() - (x as f32 - 100.0)).abs() < 20.0);
    }
    // A stop the map does not have is led to by nothing.
    let gone = route_message(&mut socket, &input, || {
        driving(100.0, Some(MAP), by_coach(0))
    })
    .await;
    assert_eq!(gone.status, RouteStatus::Idle);
}

/// The next route that is ready and has these stops, by their x.
async fn route_by_way_of(
    socket: &mut Socket,
    input: &TelemetryHub,
    x: f64,
    job: Option<JobPlaces>,
    stops: &[f64],
) -> RouteUpdate {
    for _ in 0..20 {
        let route = route_message(socket, input, || driving(x, Some(MAP), job.clone())).await;
        let vias = route.vias.iter().map(|via| via.x);
        if route.status == RouteStatus::Ready && vias.eq(stops.iter().copied()) {
            return route;
        }
    }
    panic!("no route by way of {stops:?}");
}

/// The first progress on `revision` with the truck at `x`.
async fn progress_at(
    socket: &mut Socket,
    input: &TelemetryHub,
    x: f64,
    job: Option<JobPlaces>,
    revision: u64,
) -> RouteProgress {
    for _ in 0..40 {
        input.publish(driving(x, Some(MAP), job.clone()));
        while let Some(message) = next_message(socket, Duration::from_millis(100)).await {
            if let StreamMessage::Snapshot(s) = message
                && s.position.is_some_and(|p| (p.x - x).abs() < 0.1)
                && let Some(progress) = s.route.filter(|r| r.revision == revision)
            {
                return progress;
            }
        }
    }
    panic!("no progress at {x}");
}

const VIA: &str = "/api/v1/navigation/via";

#[tokio::test]
async fn every_device_is_warned_of_what_does_not_last_to_the_job() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    // 100 km and 2 h by the game's count, and too little of everything.
    let short = || {
        let mut s = driving(100.0, Some(MAP), to_tradeaux());
        s.navigation.remaining_distance_m = Some(100_000.0);
        s.navigation.remaining_time_s = Some(7_200.0);
        s.game_time_minutes = Some(1_000);
        s.job.as_mut().unwrap().delivery_time_minutes = Some(1_100);
        s.vehicle.rest_stop_minutes = Some(100);
        s.vehicle.fuel_range_km = Some(90.0);
        s
    };
    let mut warned = async |all: &[TripWarning]| {
        let mut last = Vec::new();
        for _ in 0..40 {
            input.publish(short());
            while let Some(message) = next_message(&mut socket, Duration::from_millis(100)).await {
                if let StreamMessage::Snapshot(s) = message {
                    last = s.trip_warnings;
                    if last == all {
                        return;
                    }
                }
            }
        }
        panic!("warned of {last:?}, not of {all:?}");
    };
    warned(&[TripWarning::Deadline, TripWarning::Sleep, TripWarning::Fuel]).await;
    // A gas station on the way sees to the fuel.
    let stop = r#"{"x":900.0,"z":5.0,"kind":"fuel"}"#;
    let reply = client.post(VIA, Some(&token), stop).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    warned(&[TripWarning::Deadline, TripWarning::Sleep]).await;
    // The game does not lead to a point chosen on a device.
    let path = "/api/v1/navigation/destination";
    let reply = client
        .put(path, Some(&token), r#"{"x":2400.0,"z":0.0}"#)
        .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    warned(&[]).await;
}

#[tokio::test]
async fn stops_are_made_in_order_on_the_way_to_the_job() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let plain = route_by_way_of(&mut socket, &input, 100.0, to_tradeaux(), &[]).await;
    assert_eq!(plain.vias, []);
    for stop in [
        r#"{"x":900.0,"z":5.0,"label":"Gas station","kind":"fuel"}"#,
        r#"{"x":1700.0,"z":0.0}"#,
    ] {
        let reply = client.post(VIA, Some(&token), stop).await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT);
    }
    let route = route_by_way_of(&mut socket, &input, 100.0, to_tradeaux(), &[900.0, 1700.0]).await;
    // The job is still where it leads, over one line that reaches each stop.
    assert_eq!(
        route.destination.as_ref().unwrap().source,
        DestinationSource::Job
    );
    assert!((route.length_m.unwrap() - 2400.0).abs() < 10.0);
    let vias = &route.vias;
    assert_eq!(vias[0].label.as_deref(), Some("Gas station"));
    assert_eq!(vias[0].kind, Some(StopKind::Fuel));
    assert_eq!((&vias[1].label, vias[1].kind), (&None, None));
    for via in vias {
        let point = via.point.unwrap() as usize;
        assert!((f64::from(route.line[2 * point]) - via.x).abs() < 2.0);
    }
    assert!((route.line[route.line.len() - 2] - 2500.0).abs() < 2.0);

    let on_the_way = progress_at(&mut socket, &input, 400.0, to_tradeaux(), route.revision).await;
    assert!((on_the_way.via_distance_m.unwrap() - 500.0).abs() < 10.0);
    assert!((on_the_way.remaining_distance_m - 2100.0).abs() < 10.0);
    assert!(on_the_way.via_time_s.unwrap() < on_the_way.remaining_time_s);
    assert_eq!(on_the_way.crossing_distance_m, Some(0.0));

    // Reached, it is done, and the way to the next one goes on from there at once.
    let next = route_by_way_of(&mut socket, &input, 890.0, to_tradeaux(), &[1700.0]).await;
    let after = progress_at(&mut socket, &input, 890.0, to_tradeaux(), next.revision).await;
    assert!(!after.arrived);
    assert!(
        (after.via_distance_m.unwrap() - 800.0).abs() < 15.0,
        "{after:?}"
    );
    let last = route_by_way_of(&mut socket, &input, 1690.0, to_tradeaux(), &[]).await;
    let end = progress_at(&mut socket, &input, 2000.0, to_tradeaux(), last.revision).await;
    assert_eq!((end.via_distance_m, end.via_time_s), (None, None));
    assert!((end.remaining_distance_m - 500.0).abs() < 15.0);
}

#[tokio::test]
async fn a_stop_beyond_the_destination_is_not_passed_on_the_way_out() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    // Out to 1700 and back over the same road to 500.
    let destination = "/api/v1/navigation/destination";
    client
        .put(destination, Some(&token), r#"{"x":500.0,"z":0.0}"#)
        .await;
    client
        .post(VIA, Some(&token), r#"{"x":1700.0,"z":0.0}"#)
        .await;
    let route = route_by_way_of(&mut socket, &input, 1000.0, None, &[1700.0]).await;
    let far = f64::from(route.length_m.unwrap());
    let out = progress_at(&mut socket, &input, 1400.0, None, route.revision).await;
    assert!(
        (out.via_distance_m.unwrap() - 300.0).abs() < 10.0,
        "{out:?}"
    );
    assert!((f64::from(out.remaining_distance_m) - (far - 400.0)).abs() < 10.0);
    assert!(!out.arrived);
}

#[tokio::test]
async fn stops_can_be_removed_and_are_limited_and_go_with_a_new_destination() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let stop = |x: f64| format!(r#"{{"x":{x:.1},"z":0.0}}"#);
    assert_eq!(
        client.post(VIA, None, &stop(500.0)).await.status,
        StatusCode::UNAUTHORIZED
    );
    for bad in [
        r#"{"x":1}"#,
        r#"{"x":1e9,"z":0}"#,
        r#"{"x":1,"z":2,"kind":"food"}"#,
    ] {
        assert_eq!(
            client.post(VIA, Some(&token), bad).await.status,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    // Sent twice it is one stop, and no more than three are kept.
    for x in [500.0, 500.0, 900.0, 1300.0] {
        assert_eq!(
            client.post(VIA, Some(&token), &stop(x)).await.status,
            StatusCode::NO_CONTENT
        );
    }
    let full = client.post(VIA, Some(&token), &stop(1700.0)).await;
    assert_eq!(full.status, StatusCode::CONFLICT);
    assert_eq!(full.json()["code"], "too_many_vias");
    let route = route_by_way_of(
        &mut socket,
        &input,
        100.0,
        to_tradeaux(),
        &[500.0, 900.0, 1300.0],
    )
    .await;

    // One is left out; leaving it out again changes nothing.
    let middle = format!("{VIA}/{}", route.vias[1].id);
    for _ in 0..2 {
        assert_eq!(
            client.delete(&middle, Some(&token)).await.status,
            StatusCode::NO_CONTENT
        );
    }
    assert_eq!(
        client
            .delete(&format!("{VIA}/x"), Some(&token))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    route_by_way_of(&mut socket, &input, 100.0, to_tradeaux(), &[500.0, 1300.0]).await;

    // Without a destination the last stop is it.
    let alone = route_by_way_of(&mut socket, &input, 100.0, None, &[500.0]).await;
    let destination = alone.destination.unwrap();
    assert_eq!(destination.source, DestinationSource::User);
    assert_eq!(destination.x, 1300.0);

    // A new destination is led to at once, and forgetting it brings none of them back.
    let path = "/api/v1/navigation/destination";
    client.put(path, Some(&token), &stop(2000.0)).await;
    let direct = route_by_way_of(&mut socket, &input, 100.0, None, &[]).await;
    assert_eq!(direct.destination.unwrap().x, 2000.0);
    client.post(VIA, Some(&token), &stop(700.0)).await;
    route_by_way_of(&mut socket, &input, 100.0, None, &[700.0]).await;
    client.delete(path, Some(&token)).await;
    let idle = route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
    assert_eq!((idle.status, idle.vias), (RouteStatus::Idle, Vec::new()));
}

#[tokio::test]
async fn a_stop_no_road_leads_to_can_still_be_seen_and_removed() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    route_by_way_of(&mut socket, &input, 100.0, to_tradeaux(), &[]).await;
    client
        .post(VIA, Some(&token), r#"{"x":1000.0,"z":90000.0}"#)
        .await;
    let none = loop {
        let here = || driving(100.0, Some(MAP), to_tradeaux());
        let route = route_message(&mut socket, &input, here).await;
        if route.status == RouteStatus::NoRoute {
            break route;
        }
    };
    let via = &none.vias[0];
    assert_eq!(via.point, None);
    let path = format!("{VIA}/{}", via.id);
    client.delete(&path, Some(&token)).await;
    route_by_way_of(&mut socket, &input, 100.0, to_tradeaux(), &[]).await;
}

#[tokio::test]
async fn the_jobs_destination_is_labelled_with_the_games_own_names() {
    use companion_server::telemetry::JobNames;
    use telemetry_ipc::TelemetryDetails;
    use telemetry_ipc::details::{JobKind, JobText};

    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let mut details = TelemetryDetails::default();
    let cargo = &mut details.jobs[JobKind::Cargo as usize];
    cargo.set_text(JobText::DestinationCompanyId as usize, "tradeaux");
    cargo.set_text(JobText::DestinationCompany as usize, "TradeAux S.A.");
    server
        .navigator
        .set_job_names(JobNames::from_details(&details));
    let job = || {
        Some(JobPlaces {
            destination_city: Some("lyon".into()),
            destination_company: Some("tradeaux".into()),
            ..JobPlaces::default()
        })
    };
    let ready = loop {
        let route = route_message(&mut socket, &input, || driving(100.0, Some(MAP), job())).await;
        if route.status == RouteStatus::Ready {
            break route;
        }
    };
    // The company has a name from the game; the city only its id.
    assert_eq!(
        ready.destination.unwrap().label.as_deref(),
        Some("TradeAux S.A., Lyon")
    );
}

#[tokio::test]
async fn a_truck_standing_still_is_led_the_way_it_faces() {
    let quarter = std::f64::consts::FRAC_PI_2;
    // Mid-road: facing west towards a point west of it, and east towards one east.
    for (heading, x, meters) in [(quarter, 900.0, 600.0), (3.0 * quarter, 2100.0, 600.0)] {
        let (server, input, token) = started().await;
        let client = server.client();
        let mut socket = client.websocket(Some(&token)).await.unwrap();
        let body = format!(r#"{{"x":{x},"z":0.0}}"#);
        assert_eq!(
            client
                .put("/api/v1/navigation/destination", Some(&token), &body)
                .await
                .status,
            StatusCode::NO_CONTENT
        );
        let ready = loop {
            let route = route_message(&mut socket, &input, || {
                let mut standing = driving(1500.0, Some(MAP), None);
                standing.vehicle.speed_mps = Some(0.0);
                standing.position.as_mut().unwrap().heading_rad = heading;
                standing
            })
            .await;
            if route.status == RouteStatus::Ready {
                break route;
            }
        };
        let length = ready.length_m.unwrap();
        assert!((length - meters).abs() < 5.0, "{heading}: {length}");
    }
}

#[tokio::test]
async fn driving_the_wrong_way_gets_a_new_route_and_reversing_does_not() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    assert_eq!(
        client
            .put(
                "/api/v1/navigation/destination",
                Some(&token),
                r#"{"x":2400.0,"z":0.0}"#
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let first = loop {
        let route = route_message(&mut socket, &input, || driving(1000.0, Some(MAP), None)).await;
        if route.status == RouteStatus::Ready {
            break route;
        }
    };

    // Backing up along the route, for longer than the wrong way is put up with.
    for _ in 0..40 {
        let mut reversing = driving(1000.0, Some(MAP), None);
        reversing.vehicle.speed_mps = Some(-5.0);
        input.publish(reversing);
        while let Some(message) = next_message(&mut socket, Duration::from_millis(100)).await {
            assert!(!matches!(message, StreamMessage::Route(_)), "{message:?}");
        }
    }

    // Driving west, on the line, away from where it leads.
    let again = route_message(&mut socket, &input, || {
        let mut west = driving(1000.0, Some(MAP), None);
        west.position.as_mut().unwrap().heading_rad = std::f64::consts::FRAC_PI_2;
        west
    })
    .await;
    assert_eq!(again.status, RouteStatus::Ready, "{again:?}");
    assert!(again.revision > first.revision);
    // West to the end of the road and back past the start of the first route.
    assert!(again.length_m.unwrap() > first.length_m.unwrap() + 1500.0);
}

#[tokio::test]
async fn nearby_stops_are_offered_quickest_first_without_leading_to_any() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let path = "/api/v1/navigation/stops";
    let fuel = r#"{"kind":"fuel"}"#;
    assert_eq!(
        client.post(path, None, fuel).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .post(path, Some(&token), r#"{"kind":"food"}"#)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        client.post(path, Some(&token), fuel).await.status,
        StatusCode::NOT_FOUND,
        "nobody knows where the truck is yet"
    );
    // Heading east at x = 1100: one station is 200 m behind, one 600 m ahead.
    route_message(&mut socket, &input, || driving(1100.0, Some(MAP), None)).await;
    let found = loop {
        input.publish(driving(1100.0, Some(MAP), None));
        let reply = client.post(path, Some(&token), fuel).await;
        if reply.status == StatusCode::OK {
            break reply.json();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let stops = found["stops"].as_array().unwrap();
    assert_eq!(stops.len(), 2);
    // The one ahead is quicker than the one behind, though farther in a straight line.
    assert_eq!(
        (stops[0]["x"].as_f64(), stops[0]["z"].as_f64()),
        (Some(1700.0), Some(5.0))
    );
    assert_eq!(stops[1]["x"].as_f64(), Some(900.0));
    // The one behind is 200 m off, but the truck can only turn round at 2000 m.
    let road = |i: usize| stops[i]["way"]["roadM"].as_f64().unwrap();
    assert!((road(0) - 600.0).abs() < 5.0);
    assert!((road(1) - 2000.0).abs() < 5.0, "{}", road(1));
    assert_eq!(stops[1]["way"]["timeS"], stops[1]["timeS"]);
    assert!(stops[0]["timeS"].as_f64().unwrap() < stops[1]["timeS"].as_f64().unwrap());
    // Asking leads nowhere.
    input.publish(driving(1100.0, Some(MAP), None));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let after = client
        .get("/api/v1/navigation/route", Some(&token))
        .await
        .json();
    assert_eq!(after["status"], "idle", "{after:?}");
    let garages = client
        .post(path, Some(&token), r#"{"kind":"garage"}"#)
        .await
        .json();
    let garages = garages["stops"].as_array().unwrap();
    assert_eq!(garages.len(), 1, "a garage is a kind of its own");
    assert_eq!(garages[0]["x"].as_f64(), Some(2300.0));
    // There is no place to sleep on this road.
    assert_eq!(
        client
            .post(path, Some(&token), r#"{"kind":"rest"}"#)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_point_is_placed_at_its_city_and_country_without_leading_anywhere() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let path = "/api/v1/navigation/locate";
    let at = r#"{"x":2000.0,"z":0.0}"#;
    assert_eq!(
        client.post(path, None, at).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client.post(path, Some(&token), r#"{"x":1.0}"#).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        client.post(path, Some(&token), at).await.status,
        StatusCode::NOT_FOUND,
        "no map yet"
    );
    route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
    let found = loop {
        input.publish(driving(100.0, Some(MAP), None));
        let reply = client.post(path, Some(&token), at).await;
        if reply.status == StatusCode::OK {
            break reply.json();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(found["city"], "Lyon");
    assert_eq!(found["country"], "France");
    assert!((found["distanceM"].as_f64().unwrap() - 600.0).abs() < 1.0);
    let after = client
        .get("/api/v1/navigation/route", Some(&token))
        .await
        .json();
    assert_eq!(after["status"], "idle", "{after:?}");
}

/// Two shores with a road of 1000 m each, and a line of 2000 m between them that
/// bends round a cape. On the near shore a depot, and on the far one another of the
/// same name that is nearer to the truck in a straight line.
#[derive(Debug)]
struct TwoShores(Arc<Router>);

impl TwoShores {
    fn new() -> Arc<Self> {
        let mut b = GraphBuilder::new();
        let shores = [[0.0, 0.0], [1000.0, 0.0], [1000.0, 800.0], [0.0, 800.0]];
        let v = shores.map(|p| b.add_vertex(p));
        for (from, to) in [(0, 1), (2, 3)] {
            let (a, c) = (shores[from], shores[to]);
            assert!(b.add_edge(v[from], v[to], vec![a, c], 20.0, 1.0));
            assert!(b.add_edge(v[to], v[from], vec![c, a], 20.0, 1.0));
        }
        let mut line = vec![shores[1], [1600.0, 0.0], [1600.0, 800.0], shores[2]];
        assert!(b.add_edge_of(EdgeKind::Line, 0, v[1], v[2], line.clone(), 20.0, 1.0));
        line.reverse();
        assert!(b.add_edge_of(EdgeKind::Line, 0, v[2], v[1], line, 20.0, 1.0));
        b.set_line_kind(v[1], v[2], LineKind::Train);
        b.set_line_kind(v[2], v[1], LineKind::Train);
        b.add_place(token("far"), token("depot"), [100.0, 800.0]);
        b.add_place(token("near"), token("depot"), [950.0, 0.0]);
        b.name_city(token("far"), "Far");
        b.name_city(token("near"), "Near");
        b.name_company(token("depot"), "Depot");
        Arc::new(Self(Arc::new(Router::new(b.finish(MAP)))))
    }
}

impl RouteSource for TwoShores {
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>> {
        (source_map_id == MAP).then(|| Arc::clone(&self.0))
    }
}

#[tokio::test]
async fn the_ferry_is_told_apart_from_the_road() {
    let (server, input, token) = started_on(TwoShores::new()).await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let path = "/api/v1/navigation/distance";
    let across = r#"{"x":100.0,"z":800.0}"#;
    assert_eq!(
        client.post(path, None, across).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client.post(path, Some(&token), r#"{"x":1.0}"#).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        client.post(path, Some(&token), across).await.status,
        StatusCode::NOT_FOUND,
        "nobody knows where the truck is yet"
    );
    let here = || driving(100.0, Some(MAP), None);
    route_message(&mut socket, &input, here).await;
    let way = loop {
        input.publish(here());
        let reply = client.post(path, Some(&token), across).await;
        if reply.status == StatusCode::OK {
            break reply.json();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let meters = |way: &serde_json::Value| {
        let part = |name: &str| way[name].as_f64().unwrap().round();
        (part("roadM"), part("ferryM"))
    };
    assert_eq!(meters(&way), (1800.0, 2000.0));
    assert_eq!(way["trainM"], way["ferryM"], "by train all of it");
    let nowhere = client
        .post(path, Some(&token), r#"{"x":0.0,"z":90000.0}"#)
        .await;
    assert_eq!(nowhere.status, StatusCode::NOT_FOUND);

    // Of two depots the one over the water is nearer in a straight line, not by the way there.
    let search = r#"{"query":"depot"}"#;
    let found = client
        .post("/api/v1/navigation/search", Some(&token), search)
        .await
        .json();
    let place = |i: usize| (found["places"][i]["city"].clone(), &found["places"][i]);
    assert_eq!(place(0).0, "Near");
    assert_eq!(meters(&place(0).1["way"]), (850.0, 0.0));
    assert_eq!(place(1).0, "Far");
    assert_eq!(meters(&place(1).1["way"]), (1800.0, 2000.0));

    // The route says the same, and so does the progress along it, to a stop too.
    client
        .put("/api/v1/navigation/destination", Some(&token), across)
        .await;
    client
        .post(VIA, Some(&token), r#"{"x":900.0,"z":800.0}"#)
        .await;
    let route = route_by_way_of(&mut socket, &input, 100.0, None, &[900.0]).await;
    assert_eq!(route.length_m.map(f32::round), Some(3800.0));
    assert_eq!(route.ferry_length_m.map(f32::round), Some(2000.0));
    assert_eq!(route.train_length_m, route.ferry_length_m);
    let trains: Vec<_> = (route.stretches.iter())
        .filter(|s| s.kind == StretchKind::Line)
        .map(|s| s.train)
        .collect();
    assert_eq!(trains, [Some(true)]);
    let progress = progress_at(&mut socket, &input, 600.0, None, route.revision).await;
    assert_eq!(progress.remaining_distance_m.round(), 3300.0);
    assert_eq!(progress.ferry_distance_m.round(), 2000.0);
    assert_eq!(progress.via_distance_m.map(f32::round), Some(2500.0));
    assert_eq!(progress.via_ferry_distance_m.map(f32::round), Some(2000.0));
    assert_eq!(progress.train_distance_m, Some(progress.ferry_distance_m));
    assert_eq!(progress.via_train_distance_m, progress.via_ferry_distance_m);
}

#[tokio::test]
async fn a_map_without_route_data_says_so() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    assert_eq!(
        client
            .put(
                "/api/v1/navigation/destination",
                Some(&token),
                r#"{"x":500.0,"z":0.0}"#
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let route = loop {
        let route = route_message(&mut socket, &input, || {
            driving(100.0, Some("blake3:other"), None)
        })
        .await;
        if route.status != RouteStatus::Idle {
            break route;
        }
    };
    assert_eq!(route.status, RouteStatus::NoRouteData);
    assert!(route.line.is_empty());
    assert_eq!(route.destination.unwrap().source, DestinationSource::User);
}

#[tokio::test]
async fn a_point_far_from_any_road_is_no_route() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    assert_eq!(
        client
            .put(
                "/api/v1/navigation/destination",
                Some(&token),
                r#"{"x":500.0,"z":9000.0}"#
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let route = loop {
        let route = route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
        if route.status != RouteStatus::Idle {
            break route;
        }
    };
    assert_eq!(route.status, RouteStatus::NoRoute);
}

#[test]
fn route_data_is_found_by_the_map_it_was_built_for_and_loaded_in_the_background() {
    use companion_server::navigation::FolderRoutes;
    let dir = std::env::temp_dir().join(format!("cabpilot-routes-{:016x}", support::rand_u64()));
    std::fs::create_dir_all(&dir).unwrap();
    let graph = |id: &str| {
        let mut b = GraphBuilder::new();
        let (a, c) = (b.add_vertex([0.0, 0.0]), b.add_vertex([100.0, 0.0]));
        b.add_edge(a, c, vec![[0.0, 0.0], [100.0, 0.0]], 10.0, 1.0);
        b.finish(id).to_bytes()
    };
    std::fs::write(dir.join("a.pmtiles.cabroute"), graph("blake3:aaa")).unwrap();
    std::fs::write(dir.join("b.pmtiles.cabroute"), graph("blake3:bbb")).unwrap();
    std::fs::write(dir.join("broken.pmtiles.cabroute"), b"CABROUTE junk").unwrap();
    std::fs::write(dir.join("notes.txt"), b"not a graph").unwrap();

    let routes = FolderRoutes::new(&dir);
    // The first ask starts the load; the answer comes when it is done.
    let wait_for = |id: &str| {
        for _ in 0..200 {
            if let Some(router) = routes.router(id) {
                return Some(router);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    };
    let router = wait_for("blake3:bbb").expect("the graph for map b");
    assert_eq!(router.graph().source_map_id, "blake3:bbb");
    // A map with no graph here gets none (and the folder is not searched again at once).
    assert!(routes.router("blake3:zzz").is_none());
    std::thread::sleep(Duration::from_millis(100));
    assert!(routes.router("blake3:zzz").is_none());
    // Back to the first: it is loaded again.
    assert_eq!(
        wait_for("blake3:aaa")
            .expect("the graph for map a")
            .graph()
            .source_map_id,
        "blake3:aaa"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_graph_built_again_replaces_the_one_in_use() {
    use companion_server::navigation::FolderRoutes;
    let dir = std::env::temp_dir().join(format!("cabpilot-routes-{:016x}", support::rand_u64()));
    std::fs::create_dir_all(&dir).unwrap();
    let graph = |end: f32| {
        let mut b = GraphBuilder::new();
        let (a, c) = (b.add_vertex([0.0, 0.0]), b.add_vertex([end, 0.0]));
        b.add_edge(a, c, vec![[0.0, 0.0], [end, 0.0]], 10.0, 1.0);
        b.finish("blake3:same").to_bytes()
    };
    let file = dir.join("a.pmtiles.cabroute");
    std::fs::write(&file, graph(100.0)).unwrap();

    let routes = FolderRoutes::with_recheck(&dir, Duration::from_millis(20));
    let wait_for = |length: usize| {
        for _ in 0..300 {
            if let Some(router) = routes.router("blake3:same")
                && router.graph().edge_count() > 0
                && router.graph().shape(0).last().map(|p| p[0] as usize) == Some(length)
            {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    };
    assert!(wait_for(100), "the first graph is loaded");
    // The map is built again: the same name, other contents.
    std::fs::write(dir.join("new"), graph(250.0)).unwrap();
    std::fs::rename(dir.join("new"), &file).unwrap();
    assert!(
        wait_for(250),
        "the new graph replaces the old without a restart"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_newest_graph_of_a_map_is_used_whatever_the_order_of_the_folder() {
    use companion_server::navigation::FolderRoutes;
    use std::time::SystemTime;
    let dir = std::env::temp_dir().join(format!("cabpilot-routes-{:016x}", support::rand_u64()));
    std::fs::create_dir_all(&dir).unwrap();
    let graph = |end: f32| {
        let mut b = GraphBuilder::new();
        let (a, c) = (b.add_vertex([0.0, 0.0]), b.add_vertex([end, 0.0]));
        b.add_edge(a, c, vec![[0.0, 0.0], [end, 0.0]], 10.0, 1.0);
        b.finish("blake3:same").to_bytes()
    };
    let write = |name: &str, end: f32, age: u64| {
        let file = dir.join(name);
        std::fs::write(&file, graph(end)).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(age))
            .unwrap();
    };
    // The old one is listed first by name, and is the one a map built before
    // names were kept leaves behind.
    write("a-old.mbtiles.cabroute", 100.0, 3600);
    write("b-new.pmtiles.cabroute", 250.0, 60);
    // A newer file that cannot be read does not hide the one before it.
    std::fs::write(dir.join("c-broken.pmtiles.cabroute"), b"CABROUTE junk").unwrap();

    let routes = FolderRoutes::with_recheck(&dir, Duration::from_millis(20));
    let length = || {
        routes
            .router("blake3:same")
            .map(|r| r.graph().shape(0).last().map(|p| p[0] as usize))
    };
    let wait_for = |want: usize| {
        for _ in 0..300 {
            if length() == Some(Some(want)) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    };
    assert!(wait_for(250), "the newest readable graph is loaded");
    // A map built again leaves a newer file beside the one in use.
    write("a-newer.pmtiles.cabroute", 400.0, 0);
    assert!(wait_for(400), "a newer file replaces the one in use");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The source of a map whose graph can be swapped for another while it runs.
#[derive(Debug)]
struct Swappable(std::sync::Mutex<Arc<Router>>);

impl RouteSource for Swappable {
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>> {
        (source_map_id == MAP).then(|| Arc::clone(&self.0.lock().unwrap()))
    }
}

#[tokio::test]
async fn a_route_is_worked_out_again_when_the_graph_is_replaced() {
    let straight = OneRoad::new();
    let source = Arc::new(Swappable(std::sync::Mutex::new(Arc::clone(&straight.0))));
    let server = Harness::start_routing(
        std::env::temp_dir().join(format!("cabpilot-nav-{:016x}", support::rand_u64())),
        AutoApprove,
        |_| {},
        source.clone(),
    )
    .await;
    let input = TelemetryHub::new();
    spawn_stage(
        &tokio::runtime::Handle::current(),
        Arc::clone(&input),
        Arc::clone(&server.hub),
        Arc::clone(&server.navigator),
    );
    let (_, token) = server.pair_device("Tablet").await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    assert_eq!(
        client
            .put(
                "/api/v1/navigation/destination",
                Some(&token),
                r#"{"x":2400.0,"z":0.0}"#
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let first = loop {
        let route = route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
        if route.status == RouteStatus::Ready {
            break route;
        }
    };
    assert!((first.length_m.unwrap() - 2300.0).abs() < 5.0);

    // The same map, built again with a winding road: longer between the same places.
    let mut b = GraphBuilder::new();
    let winding: Vec<[f32; 2]> = (0..=15)
        .map(|i| [i as f32 * 200.0, if i % 2 == 0 { 0.0 } else { 140.0 }])
        .collect();
    let (start, end) = (b.add_vertex(winding[0]), b.add_vertex(winding[15]));
    let mut back = winding.clone();
    back.reverse();
    b.add_edge(start, end, winding, 20.0, 1.0);
    b.add_edge(end, start, back, 20.0, 1.0);
    *source.0.lock().unwrap() = Arc::new(Router::new(b.finish(MAP)));

    // Within a few seconds the route is the longer one, with no restart.
    let started = std::time::Instant::now();
    loop {
        let route = route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
        if route.status == RouteStatus::Ready && route.length_m.unwrap() > 2500.0 {
            assert!(route.revision > first.revision);
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{route:?}");
    }
}

/// The same road, but eastbound from 1000 m to 1100 m it runs through a
/// junction and from 1100 m to 1150 m through a roundabout that takes the
/// second exit.
#[derive(Debug)]
struct RoadWithJunctions(Arc<Router>);

impl RoadWithJunctions {
    fn new() -> Arc<Self> {
        let mut b = GraphBuilder::new();
        let xs = [0.0, 1000.0, 1100.0, 1150.0, 3000.0];
        let at: Vec<u32> = xs.iter().map(|&x| b.add_vertex([x, 0.0])).collect();
        for (i, pair) in at.windows(2).enumerate() {
            let (a, c) = (b.vertex_position(pair[0]), b.vertex_position(pair[1]));
            let (kind, exit) = match i {
                1 => (EdgeKind::Junction, 0),
                2 => (EdgeKind::Roundabout, 2),
                _ => (EdgeKind::Road, 0),
            };
            assert!(b.add_edge_of(kind, exit, pair[0], pair[1], vec![a, c], 20.0, 1.0));
            assert!(b.add_edge(pair[1], pair[0], vec![c, a], 20.0, 1.0));
        }
        // Traffic waits at a light before the junction.
        b.set_lights(at[1], at[2], vec![0]);
        // Its left lane turns off, the right one leads on.
        let lane = |way: Way, leads_to| Lane {
            ways: way.bit(),
            leads_to,
        };
        b.set_lanes(
            at[1],
            at[2],
            Lanes {
                lanes: vec![lane(Way::Left, 0), lane(Way::Through, 1)],
                leaving: 1,
            },
        );
        Arc::new(Self(Arc::new(Router::new(b.finish(MAP)))))
    }
}

impl RouteSource for RoadWithJunctions {
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>> {
        (source_map_id == MAP).then(|| Arc::clone(&self.0))
    }
}

#[tokio::test]
async fn a_route_names_its_junctions_by_the_points_of_the_line_it_sends() {
    let (server, input, token) = started_on(RoadWithJunctions::new()).await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
    assert_eq!(
        client
            .put(
                "/api/v1/navigation/destination",
                Some(&token),
                r#"{"x":2400.0,"z":0.0}"#
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let ready = route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
    assert_eq!(ready.status, RouteStatus::Ready, "{ready:?}");
    let stretches = ready.stretches;
    let kinds: Vec<_> = stretches.iter().map(|s| (s.kind, s.exit)).collect();
    assert_eq!(
        kinds,
        [(StretchKind::Junction, 0), (StretchKind::Roundabout, 2)]
    );
    // The indices point at the right places of the line that was sent: the
    // ends of the junction are at x 1000 and 1100, those of the roundabout at 1100 and 1150.
    let x = |i: u32| ready.line[2 * i as usize];
    assert_eq!(
        (x(stretches[0].first_point), x(stretches[0].last_point)),
        (1000.0, 1100.0)
    );
    assert_eq!(
        (x(stretches[1].first_point), x(stretches[1].last_point)),
        (1100.0, 1150.0)
    );
    let lights: Vec<f32> = ready.lights.iter().map(|&i| x(i)).collect();
    assert_eq!(lights, [1000.0]);
    let [lanes] = &ready.lanes[..] else {
        panic!("{:?}", ready.lanes);
    };
    assert_eq!(x(lanes.point), 1000.0);
    let told: Vec<_> = (lanes.lanes.iter())
        .map(|lane| (&lane.ways[..], lane.used))
        .collect();
    assert_eq!(
        told,
        [(&[LaneWay::Left][..], false), (&[LaneWay::Through], true)]
    );

    // By way of a stop the line is made of two, and the place still counts from the start of all of it.
    let reply = client
        .post(VIA, Some(&token), r#"{"x":500.0,"z":0.0}"#)
        .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    let by_way = route_by_way_of(&mut socket, &input, 100.0, None, &[500.0]).await;
    let [lanes] = &by_way.lanes[..] else {
        panic!("{:?}", by_way.lanes);
    };
    assert_eq!(by_way.line[2 * lanes.point as usize], 1000.0);
}

/// The first snapshot a truck at `x` gets with guidance as `wanted`.
async fn guidance_at(
    socket: &mut Socket,
    input: &TelemetryHub,
    x: f64,
    wanted: impl Fn(&Guidance) -> bool,
) -> Guidance {
    let mut last = None;
    for _ in 0..40 {
        input.publish(driving(x, Some(MAP), None));
        if let Some(StreamMessage::Snapshot(s)) =
            next_message(socket, Duration::from_millis(150)).await
            && let Some(guidance) = s.guidance
        {
            if wanted(&guidance) {
                return guidance;
            }
            last = Some(guidance);
        }
    }
    panic!("no such guidance at {x}, the last was {last:?}");
}

#[tokio::test]
async fn every_device_is_guided_turn_by_turn_in_the_snapshots() {
    let (server, input, token) = started_on(RoadWithJunctions::new()).await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
    let path = "/api/v1/navigation/destination";
    let body = r#"{"x":2400.0,"z":0.0}"#;
    let reply = client.put(path, Some(&token), body).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    let ready = route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
    assert_eq!(ready.status, RouteStatus::Ready, "{ready:?}");

    // The roundabout is next, long before it is time to say anything.
    let far = guidance_at(&mut socket, &input, 300.0, |g| g.distance_m < 900.0).await;
    assert_eq!(far.revision, ready.revision);
    assert_eq!((far.turn, far.exit), (TurnKind::Roundabout, 2));
    assert!((far.distance_m - 800.0).abs() < 5.0, "{far:?}");
    assert_eq!((far.light_distance_m, &far.cues[..]), (None, &[][..]));

    // 300 m before it, it is announced, and the announcement stays while it holds.
    let near = guidance_at(&mut socket, &input, 805.0, |g| !g.cues.is_empty()).await;
    let light_m = near.light_distance_m.expect("the light at 1000 m");
    assert!((light_m - 195.0).abs() < 5.0, "{near:?}");
    let [cue] = near.cues[..] else {
        panic!("{near:?}");
    };
    assert_eq!((cue.turn, cue.exit), (TurnKind::Roundabout, 2));
    assert_eq!(cue.in_meters, Some(300));
    let later = guidance_at(&mut socket, &input, 830.0, |g| g.distance_m < 280.0).await;
    assert_eq!(later.cues, near.cues);

    // A device that asks later is shown the same, by the number of the announcement no newer one.
    let reply = client.get("/api/v1/telemetry/snapshot", Some(&token)).await;
    let cues = &reply.json()["guidance"]["cues"];
    assert_eq!(cues[0]["sequence"], cue.sequence, "{cues}");

    // Without a destination there is nothing to guide along.
    let reply = client.delete(path, Some(&token)).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    let idle = route_message(&mut socket, &input, || driving(840.0, Some(MAP), None)).await;
    assert_eq!(idle.status, RouteStatus::Idle);
    input.publish(driving(850.0, Some(MAP), None));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let reply = client.get("/api/v1/telemetry/snapshot", Some(&token)).await;
    let snapshot = reply.json();
    assert_eq!(snapshot["position"]["x"], 850.0);
    assert!(snapshot.get("guidance").is_none(), "{snapshot}");
}

#[tokio::test]
async fn a_place_is_searched_by_name_and_led_to_under_that_name() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let path = "/api/v1/navigation/search";
    let body = r#"{"query":"lyon"}"#;
    assert_eq!(
        client.post(path, None, body).await.status,
        StatusCode::UNAUTHORIZED
    );
    // Before the truck is on a map there is nothing to search.
    assert_eq!(
        client.post(path, Some(&token), body).await.status,
        StatusCode::NOT_FOUND
    );
    route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
    let long = format!(r#"{{"query":"{}"}}"#, "a".repeat(65));
    assert_eq!(
        client.post(path, Some(&token), &long).await.status,
        StatusCode::BAD_REQUEST
    );
    let found = loop {
        input.publish(driving(100.0, Some(MAP), None));
        let reply = client.post(path, Some(&token), body).await;
        if reply.status == StatusCode::OK {
            break reply.json();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let city = &found["places"][0];
    assert_eq!(city["name"], "Lyon");
    assert!(city.get("city").is_none());
    // The city leads to its depot.
    assert_eq!(
        (city["x"].as_f64(), city["z"].as_f64()),
        (Some(2500.0), Some(6.0))
    );
    assert!((city["way"]["roadM"].as_f64().unwrap() - 2400.0).abs() < 5.0);
    assert_eq!(city["way"]["ferryM"], 0.0);
    assert_eq!(found["places"][1]["name"], "Tradeaux");
    assert_eq!(found["places"][1]["city"], "Lyon");

    assert_eq!(
        client
            .put(
                "/api/v1/navigation/destination",
                Some(&token),
                r#"{"x":2500.0,"z":6.0,"label":"Tradeaux, Lyon"}"#,
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let ready = loop {
        let route = route_message(&mut socket, &input, || driving(100.0, Some(MAP), None)).await;
        if route.status == RouteStatus::Ready {
            break route;
        }
    };
    assert_eq!(
        ready.destination.unwrap().label.as_deref(),
        Some("Tradeaux, Lyon")
    );
}

/// From x = 1000 to x = 2000 a highway, or a country road round the south that takes twice as long.
#[derive(Debug)]
struct HighwayAndCountryRoad(Arc<Router>);

impl HighwayAndCountryRoad {
    fn new() -> Arc<Self> {
        let mut b = GraphBuilder::new();
        let at = [
            [0.0, 0.0],
            [1000.0, 0.0],
            [2000.0, 0.0],
            [3000.0, 0.0],
            [1500.0, 400.0],
        ];
        let v = at.map(|p| b.add_vertex(p));
        for (i, j, class) in [
            (0, 1, RoadClass::Local),
            (1, 2, RoadClass::Highway),
            (2, 3, RoadClass::Local),
            (1, 4, RoadClass::Local),
            (4, 2, RoadClass::Local),
        ] {
            assert!(b.add_road(v[i], v[j], vec![at[i], at[j]], 20.0, 1.0, class));
        }
        Arc::new(Self(Arc::new(Router::new(b.finish(MAP)))))
    }
}

impl RouteSource for HighwayAndCountryRoad {
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>> {
        (source_map_id == MAP).then(|| Arc::clone(&self.0))
    }
}

#[tokio::test]
async fn a_navigation_mode_is_told_to_every_device_and_leads_another_way() {
    let (server, input, token) = started_on(HighwayAndCountryRoad::new()).await;
    let client = server.client();
    let (_, other) = server.pair_device("Phone").await;
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let at = || driving(100.0, Some(MAP), None);
    let opening = route_message(&mut socket, &input, at).await;
    assert_eq!(opening.mode, NavigationMode::Best);

    let path = "/api/v1/navigation/mode";
    let small = r#"{"mode":"small_roads"}"#;
    assert_eq!(
        client.put(path, None, small).await.status,
        StatusCode::UNAUTHORIZED
    );
    for wrong in [r#"{"mode":"scenic"}"#, "{}", r#"{"mode":"best","x":1}"#] {
        assert_eq!(
            client.put(path, Some(&token), wrong).await.status,
            StatusCode::BAD_REQUEST,
            "{wrong}"
        );
    }

    let to = r#"{"x":2900.0,"z":0.0}"#;
    let destination = "/api/v1/navigation/destination";
    assert_eq!(
        client.put(destination, Some(&token), to).await.status,
        StatusCode::NO_CONTENT
    );
    let quick = route_message(&mut socket, &input, at).await;
    assert_eq!(quick.status, RouteStatus::Ready);
    assert!((quick.length_m.unwrap() - 2800.0).abs() < 5.0);

    // Chosen on the other device: the first hears of it, then of the way that fits it.
    assert_eq!(
        client.put(path, Some(&other), small).await.status,
        StatusCode::NO_CONTENT
    );
    let told = route_message(&mut socket, &input, at).await;
    assert_eq!(told.mode, NavigationMode::SmallRoads);
    let mut slow = told;
    while (slow.length_m.unwrap() - 2800.0).abs() < 5.0 {
        slow = route_message(&mut socket, &input, at).await;
    }
    let country = 1800.0 + 2.0 * 500.0_f32.hypot(400.0);
    assert!((slow.length_m.unwrap() - country).abs() < 5.0, "{slow:?}");
    assert_eq!(slow.mode, NavigationMode::SmallRoads);
    // How far a place is goes by the same way.
    let way = client
        .post("/api/v1/navigation/distance", Some(&token), to)
        .await
        .json();
    assert!((way["roadM"].as_f64().unwrap() - f64::from(country)).abs() < 5.0);

    // The same mode again changes nothing.
    let before = server.navigator.current().revision;
    assert_eq!(
        client.put(path, Some(&token), small).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(server.navigator.current().revision, before);
}

#[test]
fn the_navigation_mode_is_kept_and_a_damaged_file_means_the_default() {
    let dir = std::env::temp_dir().join(format!("cabpilot-mode-{:016x}", support::rand_u64()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("navigation.json");
    let start = || Navigator::keeping_mode(Arc::new(NoRoutes), &file);
    let mode = |navigator: &Navigator| navigator.current().mode;

    let first = start();
    assert_eq!(mode(&first), NavigationMode::Best, "nothing kept yet");
    first.set_mode(NavigationMode::Shortest);
    assert_eq!(mode(&first), NavigationMode::Shortest);
    assert_eq!(mode(&start()), NavigationMode::Shortest);
    // What is told of later keeps it.
    first.set_mode(NavigationMode::SmallRoads);
    assert_eq!(mode(&start()), NavigationMode::SmallRoads);

    let long = format!("{}{{\"mode\":\"shortest\"}}", " ".repeat(4096));
    for damaged in ["", "{", r#"{"mode":"scenic"}"#, &long] {
        std::fs::write(&file, damaged).unwrap();
        assert_eq!(mode(&start()), NavigationMode::Best, "{damaged:.20}");
    }
    // One that cannot be written still counts until the app ends.
    let nowhere = Navigator::keeping_mode(Arc::new(NoRoutes), dir.join("none/navigation.json"));
    nowhere.set_mode(NavigationMode::Shortest);
    assert_eq!(mode(&nowhere), NavigationMode::Shortest);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Drives to `x` on the way to the job at Tradeaux due at `due`, with `left_km` of its 100 km left, until its route is
/// there, and gives what had been driven when that began.
fn trip_done(navigator: &Navigator, x: f64, due: u32, left_km: f32) -> f32 {
    let mut now = Instant::now();
    for _ in 0..200 {
        let job = to_tradeaux().map(|job| JobPlaces {
            delivery_time_minutes: Some(due),
            planned_distance_km: Some(100),
            ..job
        });
        let mut snapshot = driving(x, Some(MAP), job);
        snapshot.navigation.remaining_distance_m = Some(left_km * 1000.0);
        navigator.observe(&mut snapshot, now);
        if let Some(progress) = snapshot.route {
            let route = navigator.current();
            assert_eq!(
                route.revision, progress.revision,
                "the progress of the route told last"
            );
            return route.trip.expect("a trip").done_m;
        }
        std::thread::sleep(Duration::from_millis(10));
        now += Duration::from_secs(1);
    }
    panic!("no route from {x}");
}

#[test]
fn a_job_under_way_when_first_seen_is_not_at_its_start() {
    let navigator = Navigator::new(OneRoad::new());
    // 1,400 m of the map are the 25 km left, so the 75 behind are three times that.
    let done = trip_done(&navigator, 1100.0, 900, 25.0);
    assert!((done - 4200.0).abs() < 15.0, "{done}");
    // The next job leads to the same place, and is told of too.
    assert_eq!(trip_done(&navigator, 1100.0, 2000, 100.0), 0.0);
}

const CHECKPOINTS: &str = "/api/v1/navigation/checkpoints";

#[tokio::test]
async fn the_checkpoints_of_the_game_are_led_to_in_their_order() {
    let (server, input, token) = started().await;
    let client = server.client();
    let mut socket = client.websocket(Some(&token)).await.unwrap();
    let saved = |points: &[[f64; 2]]| {
        *server.checkpoints.saved.lock().unwrap() = Some(SavedCheckpoints {
            saved_at: SystemTime::now() - Duration::from_secs(90),
            points: points.to_vec(),
        });
    };
    let ask = async || client.post(CHECKPOINTS, Some(&token), "").await;
    assert_eq!(
        client.post(CHECKPOINTS, None, "").await.status,
        StatusCode::UNAUTHORIZED
    );
    let job = to_tradeaux;
    route_by_way_of(&mut socket, &input, 100.0, job(), &[]).await;
    assert_eq!(ask().await.status, StatusCode::NOT_FOUND, "no save");

    // One far from every road is left out, and the last there is on the map leads.
    saved(&[[900.0, 5.0], [1700.0, 0.0], [90_000.0, 90_000.0]]);
    let answer = ask().await.json();
    assert_eq!(
        (&answer["taken"], &answer["offMap"], &answer["leftOut"]),
        (&2.into(), &1.into(), &0.into())
    );
    assert!((90..100).contains(&answer["savedAgoS"].as_u64().unwrap()));
    let route = route_by_way_of(&mut socket, &input, 100.0, job(), &[900.0]).await;
    let to = route.destination.unwrap();
    assert_eq!((to.source, to.x), (DestinationSource::User, 1700.0));

    // Switched off on the PC, the save is not read and the route stays.
    let off = |off| (server.checkpoints.off).store(off, std::sync::atomic::Ordering::Relaxed);
    off(true);
    let refused = ask().await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.json()["code"], "checkpoints_off");
    assert_eq!(server.navigator.current().vias.len(), 1);
    off(false);

    // A save without any changes nothing.
    saved(&[]);
    assert_eq!(ask().await.json()["taken"], 0);
    assert_eq!(server.navigator.current().vias.len(), 1);

    // The job's own destination stays the job's. Of too many, the first and the last are taken.
    let many = [900.0, 1100.0, 1300.0, 1500.0, 1700.0].map(|x| [x, 0.0]);
    saved(&[&many[..], &[[2500.0, 6.0]]].concat());
    let answer = ask().await.json();
    assert_eq!(
        (&answer["taken"], &answer["leftOut"]),
        (&4.into(), &2.into())
    );
    let stops = [900.0, 1100.0, 1300.0];
    let route = route_by_way_of(&mut socket, &input, 100.0, job(), &stops).await;
    assert_eq!(route.destination.unwrap().source, DestinationSource::Job);
}
