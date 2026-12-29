//! Run the LAN API for real: pinned TLS on your private network interfaces,
//! live data from the game's shared memory (or from `telemetry-replay replay`).
//!
//! ```text
//! cargo run -p companion-server --example serve -- [--data-dir DIR] [--port N]
//!                                                  [--loopback] [--auto-approve-for-testing] [--print-link]
//!                                                  [--synthetic-drive] [--synthetic-map]
//!                                                  [--real-map DIR --drive-from X,Z --drive-to X,Z
//!                                                   [--drive-kmh N] [--low-fuel] [--break-soon]
//!                                                   [--checkpoints X,Z;X,Z...]
//!                                                   [--job | --coach] [--faults] [--lights]]
//!
//! `--real-map DIR` serves the package and route graph found in `DIR` (a map
//! built by `map-build`, kept in an ignored folder such as `local/`: game data
//! is never committed) and drives the truck along CabPilot's own route between
//! two points of the map, in game meters, again and again. It needs `--loopback`.
//! `--job` gives the truck a made-up cargo job and sets its cruise control.
//! `--coach` gives it a made-up coach job of three stops instead, the last in Rotterdam.
//! `--checkpoints` are those a made-up save has of the in-game map, for the app to lead by.
//! `--faults` lights warnings, wears parts and has something happen (a fine, a
//! toll, a ferry, a train, a delivery) every few seconds. `--lights` works the blinkers, the high
//! beam, the engine brake and the retarder in turn, and gives the coolant a temperature.
//!
//! `--synthetic-map` requires `--synthetic-drive` and builds a tiny matching
//! package from the made-up drive, for testing the Android map and marker.
//! Use a separate test data directory; it is never the real game's map.
//! ```
//!
//! `--synthetic-drive` feeds a repeating made-up drive instead of the game, so
//! clients can be tested without ETS2 (the Android core tests use it).
//!
//! The made-up drives have a button box: pressing a button changes what the
//! truck shows, and prints a line. With the real game it presses the game's.
//!
//! It prints a pairing QR code. Press Enter for a fresh one. Every pairing
//! asks for approval here, in this terminal, unless `--auto-approve-for-testing`
//! is given (never use that on a network you do not control).

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use companion_server::controls::{ButtonLink, Controls};
use companion_server::devices::DeviceRegistry;
use companion_server::identity::Identity;
use companion_server::navigation::{CheckpointSource, SavedCheckpoints};
use companion_server::pairing::{
    ApprovalRequest, Approver, AutoApprove, BoxFuture, PairingManager,
};
use companion_server::telemetry::{SourceConfig, TelemetryHub, open_game_mapping, spawn_source};
use companion_server::tls::{
    self, BindPolicy, ServerOptions, Services, private_interface_addresses,
};
use qrcode::QrCode;
use qrcode::render::unicode;
use telemetry_ipc::frame::job::token;
use telemetry_ipc::input::Button;

/// Asks on the terminal. Blocking reads run on a blocking thread.
struct AskInTerminal;

impl Approver for AskInTerminal {
    fn approve(&self, request: ApprovalRequest) -> BoxFuture<bool> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                println!(
                    "\nA device named \"{}\" at {} wants to pair.",
                    request.device_name, request.peer
                );
                print!("Allow it? [y/N] ");
                let _ = std::io::stdout().flush();
                let mut answer = String::new();
                std::io::stdin().lock().read_line(&mut answer).is_ok()
                    && answer.trim().eq_ignore_ascii_case("y")
            })
            .await
            .unwrap_or(false)
        })
    }
}

/// Publishes the replay tool's synthetic drive in a loop into a private
/// in-process region that the normal source thread reads, so the whole
/// pipeline (region, normalizer, hub, stream) is the real one.
struct SyntheticDrive {
    stop: Arc<std::sync::atomic::AtomicBool>,
    _source: companion_server::telemetry::SourceHandle,
}

impl SyntheticDrive {
    fn start(hub: Arc<TelemetryHub>) -> Self {
        use std::sync::atomic::{AtomicBool, Ordering};
        use telemetry_ipc::region::{FrameReader, FrameWriter, HeapRegion};

        let backing = Arc::new(HeapRegion::new());
        let mut writer = FrameWriter::initialize(Arc::clone(&backing), 1, u64::MAX);
        let reader_backing = Arc::clone(&backing);
        let source = spawn_source(
            move || FrameReader::open(Arc::clone(&reader_backing)).ok(),
            hub,
            SourceConfig::default(),
        );
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        std::thread::spawn(move || {
            let (_, records) = telemetry_replay::synthetic_drive(10);
            while !flag.load(Ordering::Acquire) {
                let _ = telemetry_replay::replay(
                    &mut writer,
                    records.iter().copied().map(Ok),
                    1.0,
                    &flag,
                    std::thread::sleep,
                );
            }
        });
        Self {
            stop,
            _source: source,
        }
    }
}

impl Drop for SyntheticDrive {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// Only the example server can identify a synthetic map: its geometry is
/// generated from the very same drive that it publishes. Written as a
/// vector package (`synthetic.pmtiles`) so the Android map screen can be tried
/// end to end with a live marker.
fn synthetic_map(dir: &std::path::Path) -> Result<String, Box<dyn std::error::Error>> {
    use map_tiles::{Line, RoadClass};
    let lines: Vec<Line> = synthetic_road()
        .windows(2)
        .map(|pair| Line {
            a: pair[0],
            b: pair[1],
            class: RoadClass::Main,
            secret: false,
            level: 0,
        })
        .collect();
    let id = "synthetic-drive".to_owned();
    std::fs::create_dir_all(dir)?;
    synthetic_vector_map(dir, &lines, &id)?;
    Ok(id)
}

/// The synthetic drive's path as a road, a point about every 10 m, carried on
/// straight in both directions (not as far back as forward: the map's edge is
/// near the start) so that stops and places can lie along it. The map and the
/// route graph both use it.
fn synthetic_road() -> Vec<[f64; 2]> {
    const STEP_M: f64 = 10.0;
    const BEFORE_M: f64 = 100.0;
    const AFTER_M: f64 = 600.0;
    let (_, records) = telemetry_replay::synthetic_drive(10);
    let mut path: Vec<[f64; 2]> = Vec::new();
    for r in &records {
        let p = [r.frame.position_x, r.frame.position_z];
        if path
            .last()
            .is_none_or(|q| (p[0] - q[0]).hypot(p[1] - q[1]) >= STEP_M)
        {
            path.push(p);
        }
    }
    let unit = |from: [f64; 2], to: [f64; 2]| {
        let (dx, dz) = (to[0] - from[0], to[1] - from[1]);
        let length = dx.hypot(dz);
        [dx / length, dz / length]
    };
    let first = unit(path[1], path[0]);
    let n = path.len();
    let last = unit(path[n - 2], path[n - 1]);
    let (head, tail) = (path[0], path[n - 1]);
    let mut road: Vec<[f64; 2]> = (1..=(BEFORE_M / STEP_M) as u32)
        .rev()
        .map(|i| {
            let d = f64::from(i) * STEP_M;
            [head[0] + first[0] * d, head[1] + first[1] * d]
        })
        .collect();
    road.extend(path);
    road.extend((1..=(AFTER_M / STEP_M) as u32).map(|i| {
        let d = f64::from(i) * STEP_M;
        [tail[0] + last[0] * d, tail[1] + last[1] * d]
    }));
    road
}

/// Route data for the synthetic map, in memory: the road both ways, three gas
/// stations, a place to sleep, a repair service, a garage, a city and a company along it.
#[derive(Debug)]
struct SyntheticRoutes {
    map_id: String,
    router: Arc<map_route::Router>,
}

impl SyntheticRoutes {
    fn new(map_id: &str) -> Arc<Self> {
        use map_route::{GraphBuilder, PoiKind, StopKind};
        let road = synthetic_road();
        let point = |p: [f64; 2]| [p[0] as f32, p[1] as f32];
        let mut b = GraphBuilder::new();
        let at: Vec<u32> = road.iter().map(|&p| b.add_vertex(point(p))).collect();
        for pair in at.windows(2) {
            let (a, c) = (b.vertex_position(pair[0]), b.vertex_position(pair[1]));
            b.add_edge(pair[0], pair[1], vec![a, c], 20.0, 1.0);
            b.add_edge(pair[1], pair[0], vec![c, a], 20.0, 1.0);
        }
        // A point `index` vertices along the road, 6 m to one side.
        let beside = |index: usize| {
            let (a, c) = (road[index], road[index + 1]);
            let length = (c[0] - a[0]).hypot(c[1] - a[1]);
            point([
                a[0] - (c[1] - a[1]) / length * 6.0,
                a[1] + (c[0] - a[0]) / length * 6.0,
            ])
        };
        for index in [20, 45, 68] {
            b.add_stop(StopKind::Fuel, beside(index));
        }
        b.add_stop(StopKind::Rest, beside(35));
        b.add_stop(StopKind::Repair, beside(55));
        b.add_stop(StopKind::Garage, beside(62));
        b.add_poi(PoiKind::Dealer, beside(45), "Volvo");
        b.add_poi(PoiKind::Landmark, beside(64), "Old Lighthouse");
        b.add_place(token("lyon"), 0, beside(60));
        b.add_place(token("lyon"), token("tradeaux"), beside(66));
        b.name_city(token("lyon"), "Lyon");
        b.name_country_of_city(token("lyon"), "France");
        b.name_company(token("tradeaux"), "Tradeaux");
        Arc::new(Self {
            map_id: map_id.to_owned(),
            router: Arc::new(map_route::Router::new(b.finish(map_id))),
        })
    }
}

impl companion_server::navigation::RouteSource for SyntheticRoutes {
    fn router(&self, source_map_id: &str) -> Option<Arc<map_route::Router>> {
        (source_map_id == self.map_id).then(|| Arc::clone(&self.router))
    }
}

fn synthetic_vector_map(
    dir: &std::path::Path,
    lines: &[map_tiles::Line],
    map_id: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    use map_tiles::{
        LayerInfo, MercatorProjection, PmtilesWriter, VectorInfo, VectorSettings, build_zoom, chain,
    };
    let projection = MercatorProjection::new(-58_512.0, -105_256.0, 1024.0)?;
    let settings = VectorSettings::default();
    let polylines = chain(lines);
    let mut writer = PmtilesWriter::create(&dir.join("synthetic.pmtiles"))?;
    for zoom in 6..=14 {
        build_zoom(&projection, &polylines, zoom, &settings, |tile| {
            writer.add_tile(&tile)
        })?;
    }
    writer.finish(&VectorInfo {
        map_id: map_id.to_owned(),
        source_map_id: map_id.to_owned(),
        profile: map_tiles::ProfileInfo {
            id: "53796E746865746963".into(),
            name: "Synthetic".into(),
        },
        game: "ets2".into(),
        module: "synthetic-test-only".into(),
        build_mode: "synthetic".into(),
        game_version: None,
        parser_version: "0.1.0".into(),
        projection,
        home: None,
        extent: settings.extent,
        min_zoom: 6,
        max_zoom: 14,
        layers: vec![LayerInfo::roads()],
        capabilities: vec!["roads".into()],
        left_out: vec![],
        warnings: vec!["Synthetic test map; not game geometry".into()],
    })?;
    Ok(())
}

/// A point `x,z` of the command line, in game meters.
fn point(text: &str) -> Result<[f32; 2], Box<dyn std::error::Error>> {
    let (x, z) = text
        .split_once(',')
        .ok_or("a point is written x,z in game meters")?;
    Ok([x.trim().parse()?, z.trim().parse()?])
}

/// Checkpoints as if the game had been saved two minutes ago.
#[derive(Debug)]
struct MadeUpCheckpoints(Vec<[f64; 2]>);

impl CheckpointSource for MadeUpCheckpoints {
    fn checkpoints(
        &self,
        _now: &cabpilot_protocol::messages::TelemetrySnapshot,
    ) -> Option<SavedCheckpoints> {
        Some(SavedCheckpoints {
            saved_at: std::time::SystemTime::now() - std::time::Duration::from_secs(120),
            points: self.0.clone(),
        })
    }
}

/// What `--real-map` drives: where the truck is told it is, on which map.
struct RealDrive {
    source_map_id: String,
    /// The package is of American Truck Simulator.
    ats: bool,
    route: map_route::Route,
}

/// Reads the map in `dir` and finds the route between two points of it.
fn real_drive(
    dir: &std::path::Path,
    from: [f32; 2],
    to: [f32; 2],
) -> Result<RealDrive, Box<dyn std::error::Error>> {
    let manifest = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.to_string_lossy().ends_with(".pmtiles.manifest.json"))
        .ok_or("no package manifest in the folder")?;
    let name = manifest.to_string_lossy().into_owned();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest)?)?;
    let source_map_id = json["sourceMapId"]
        .as_str()
        .ok_or("the manifest has no sourceMapId")?
        .to_owned();
    let ats = json["game"] == "ats";
    let graph_path = name.replace(".manifest.json", ".cabroute");
    let graph = map_route::RouteGraph::from_bytes(&std::fs::read(&graph_path)?)
        .map_err(|e| format!("{graph_path}: {e}"))?;
    let router = map_route::Router::new(graph);
    // A point named by the player may be off a road, or on a piece that leads nowhere: try every road near it.
    let starts = router.snap_all(from, 1500.0, 1500.0);
    let ends = router.snap_all(to, 1500.0, 1500.0);
    if starts.is_empty() || ends.is_empty() {
        return Err("no road near --drive-from or --drive-to".into());
    }
    // The quickest of the routes from the first roads near the start (as `map-check route-cities` does).
    let route = starts
        .iter()
        .take(60)
        .filter_map(|start| router.route(*start, &ends, map_route::RouteMode::Best))
        .min_by(|a, b| a.time_s.total_cmp(&b.time_s))
        .ok_or("no route between the two points")?;
    println!(
        "real drive: {:.1} km, {} points, {:.0} min at the speed limits",
        route.length_m / 1000.0,
        route.points.len(),
        route.time_s / 60.0
    );
    Ok(RealDrive {
        source_map_id,
        ats,
        route,
    })
}

/// A made-up cargo job, with the cruise control set and `left_m` meters of the map still to go: 19 times that by the
/// game's own count, at 70 km/h.
fn with_job(s: &mut cabpilot_protocol::messages::TelemetrySnapshot, kmh: f32, left_m: f32) {
    use cabpilot_protocol::messages::JobPlaces;
    s.vehicle.cruise_control_mps = Some(kmh / 3.6);
    s.game_time_minutes = Some(4_000);
    s.navigation.remaining_distance_m = Some(left_m * 19.0);
    s.navigation.remaining_time_s = Some(left_m * 19.0 / (70.0 / 3.6));
    s.job = Some(JobPlaces {
        destination_city: Some("rotterdam".into()),
        destination_city_name: Some("Rotterdam".into()),
        destination_company_name: Some("Tradeaux".into()),
        source_city_name: Some("Calais".into()),
        source_company_name: Some("Posped".into()),
        cargo: Some("Yoghurt".into()),
        cargo_mass_kg: Some(18_000),
        income: Some(24_500),
        planned_distance_km: Some(312),
        delivery_time_minutes: Some(4_600),
        cargo_loaded: Some(true),
        ..JobPlaces::default()
    });
}

/// A made-up coach job on its second stage, to Rotterdam.
fn with_coach_job(s: &mut cabpilot_protocol::messages::TelemetrySnapshot) {
    use cabpilot_protocol::messages::{CoachJob, CoachStop, JobPlaces};
    let stop = |id: &str, name: &str| CoachStop {
        kind: Some("city".into()),
        id: Some(id.into()),
        name: Some(name.into()),
        ..CoachStop::default()
    };
    s.game_time_minutes = Some(4_000);
    s.passenger_satisfaction = Some(0.85);
    s.job = Some(JobPlaces {
        source_city: Some("brussel".into()),
        source_city_name: Some("Brussel".into()),
        destination_city: Some("rotterdam".into()),
        destination_city_name: Some("Rotterdam".into()),
        delivery_time_minutes: Some(4_090),
        cargo_loaded: Some(true),
        income: Some(2_150),
        planned_distance_km: Some(312),
        coach: Some(CoachJob {
            next: 2,
            stops: vec![
                CoachStop {
                    departure_planned_minutes: Some(3_800),
                    boarding: Some(31),
                    ..stop("calais", "Calais")
                },
                CoachStop {
                    arrived_minutes: Some(3_925),
                    departure_planned_minutes: Some(3_940),
                    leaving: Some(9),
                    boarding: Some(14),
                    ..stop("brussel", "Brussel")
                },
                CoachStop {
                    leaving: Some(36),
                    ..stop("rotterdam", "Rotterdam")
                },
            ],
        }),
        ..JobPlaces::default()
    });
}

/// Warnings, wear and, every few seconds, something that happened.
fn with_faults(s: &mut cabpilot_protocol::messages::TelemetrySnapshot, sequence: u64) {
    use cabpilot_protocol::messages::{Damage, GameEvent, GameEventKind};
    s.vehicle.parking_brake = Some(true);
    s.vehicle.air_pressure_warning = Some(true);
    s.vehicle.oil_pressure_warning = Some(true);
    s.vehicle.water_temperature_warning = Some(true);
    s.vehicle.battery_voltage_warning = Some(true);
    s.damage = Some(Damage {
        engine: Some(0.04),
        transmission: Some(0.02),
        cabin: Some(0.0),
        chassis: Some(0.11),
        wheels: Some(0.31),
        trailer: Some(0.07),
        cargo: Some(0.02),
    });
    // 20 snapshots a second: one event every 12 seconds, each kind in turn.
    let number = sequence / 240;
    if number > 0 {
        let (kind, amount) = match number % 5 {
            1 => (GameEventKind::Fined, 550),
            2 => (GameEventKind::TollgatePaid, 24),
            3 => (GameEventKind::Ferry, 160),
            4 => (GameEventKind::Train, 175),
            _ => (GameEventKind::JobDelivered, 24_500),
        };
        let crossing = matches!(kind, GameEventKind::Ferry | GameEventKind::Train);
        s.events = vec![GameEvent {
            sequence: number,
            kind,
            amount: Some(amount),
            offence: (kind == GameEventKind::Fined).then(|| "speeding_camera".into()),
            from: crossing.then(|| "Calais".into()),
            to: crossing.then(|| "Dover".into()),
            earned_xp: (kind == GameEventKind::JobDelivered).then_some(310),
        }];
    }
}

/// The lights and brakes the driver works, each on for some seconds in turn, and what the small gauges show.
fn with_lights(s: &mut cabpilot_protocol::messages::TelemetrySnapshot, sequence: u64) {
    // 20 snapshots a second: a step every 4 seconds, a flash every 0.8.
    let step = (sequence / 80) % 5;
    let flash = sequence % 16 < 8;
    let (left, right, hazard) = (step == 0, step == 1, step == 2);
    let v = &mut s.vehicle;
    v.left_blinker = Some(left);
    v.right_blinker = Some(right);
    v.hazard_lights = Some(hazard);
    v.left_blinker_lit = Some(flash && (left || hazard));
    v.right_blinker_lit = Some(flash && (right || hazard));
    v.high_beam = Some(step < 3);
    v.parking_lights = Some(true);
    v.low_beam = Some(true);
    v.beacon = Some(step == 3);
    v.differential_lock = Some(step == 4);
    v.lift_axle_indicator = Some(step == 4);
    v.engine_brake = Some(step == 1);
    v.retarder_level = Some(if step == 1 { 0 } else { step as u32 });
    // Too hot where its warning is lit.
    let hot = v.water_temperature_warning == Some(true);
    v.water_temperature_c = Some(if hot { 112.0 } else { 87.0 });
    v.water_temperature_warning_c = Some(105.0);
    // As low as their warnings say, where those are lit.
    let low = |warning: Option<bool>, under: f32, usual: f32| {
        Some(if warning == Some(true) { under } else { usual })
    };
    v.air_pressure_kpa = low(v.air_pressure_warning, 400.0, 830.0);
    v.air_pressure_warning_kpa = Some(448.0);
    v.oil_pressure_kpa = low(v.oil_pressure_warning, 50.0, 410.0);
    v.oil_pressure_warning_kpa = Some(69.0);
    v.battery_volts = low(v.battery_voltage_warning, 21.4, 27.6);
    v.battery_warning_volts = Some(22.0);
    v.odometer_km = Some(123_456.0);
}

/// The buttons of a made-up truck: how often each was pressed, and which are down.
#[derive(Clone, Default)]
struct FakeTruck(Arc<Mutex<HashMap<&'static str, (u32, bool)>>>);

impl FakeTruck {
    fn pressed(&self, button: Button) -> (u32, bool) {
        let buttons = self.0.lock().unwrap();
        buttons.get(button.id()).copied().unwrap_or_default()
    }

    /// Show in `s` what the pressed buttons switched.
    fn show(&self, s: &mut cabpilot_protocol::messages::TelemetrySnapshot) {
        use Button as B;
        let v = &mut s.vehicle;
        for (button, lamp, usual) in [
            (B::Engine, &mut v.engine_on, true),
            (B::ParkingBrake, &mut v.parking_brake, false),
            (B::Lights, &mut v.low_beam, false),
            (B::HighBeam, &mut v.high_beam, false),
            (B::LeftBlinker, &mut v.left_blinker, false),
            (B::RightBlinker, &mut v.right_blinker, false),
            (B::HazardLights, &mut v.hazard_lights, false),
            (B::Beacon, &mut v.beacon, false),
            (B::Wipers, &mut v.wipers, false),
            (B::EngineBrakeToggle, &mut v.engine_brake, false),
            (B::DifferentialLock, &mut v.differential_lock, false),
            (B::LiftAxle, &mut v.lift_axle, false),
            (B::TrailerLiftAxle, &mut v.trailer_lift_axle, false),
            (B::Trailer, &mut v.trailer_connected, true),
        ] {
            *lamp = Some(lamp.unwrap_or(usual) ^ (self.pressed(button).0 % 2 == 1));
        }
        if self.pressed(B::EngineBrake).1 {
            v.engine_brake = Some(true);
        }
        let (up, down) = (
            self.pressed(B::RetarderUp).0,
            self.pressed(B::RetarderDown).0,
        );
        v.retarder_level = Some(
            (v.retarder_level.unwrap_or(0) + up)
                .saturating_sub(down)
                .min(5),
        );
        let flash = s.sequence % 16 < 8;
        let hazard = v.hazard_lights == Some(true);
        v.left_blinker_lit = Some(flash && (hazard || v.left_blinker == Some(true)));
        v.right_blinker_lit = Some(flash && (hazard || v.right_blinker == Some(true)));
    }
}

impl ButtonLink for FakeTruck {
    fn listening(&self) -> Option<bool> {
        Some(true)
    }

    fn knows(&self, _: Button) -> bool {
        true
    }

    fn set(&self, button: Button, down: bool) {
        println!(
            "button {} {}",
            button.id(),
            if down { "down" } else { "up" }
        );
        let mut buttons = self.0.lock().unwrap();
        let (times, held) = buttons.entry(button.id()).or_default();
        *times += u32::from(down);
        *held = down;
    }

    fn beat(&self) {}
}

/// What the real drive shows beside the driving itself.
#[derive(Clone, Copy)]
struct Shown {
    low_fuel: bool,
    break_soon: bool,
    job: bool,
    coach: bool,
    faults: bool,
    lights: bool,
}

/// Publishes the truck going along `route` at `kmh`, 20 times a second, and again from the start at its end.
fn start_real_drive(
    drive: RealDrive,
    kmh: f32,
    shown: Shown,
    truck: FakeTruck,
    output: Arc<TelemetryHub>,
) {
    use cabpilot_protocol::messages::{GameKind, GameStatus, Position};
    use companion_server::telemetry::disconnected_snapshot;
    std::thread::spawn(move || {
        let points = &drive.route.points;
        let step = kmh / 3.6 * 0.05;
        let mut sequence = 0_u64;
        loop {
            // Walks the polyline, carrying the rest of a step over each corner.
            let mut carry = 0.0_f32;
            let mut left = drive.route.length_m;
            for pair in points.windows(2) {
                let [a, b] = [pair[0], pair[1]];
                let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                let length = dx.hypot(dz);
                if length < 0.01 {
                    continue;
                }
                let heading = f64::from((-dx).atan2(-dz)).rem_euclid(std::f64::consts::TAU);
                let mut at = carry;
                while at < length {
                    let t = at / length;
                    sequence += 1;
                    let mut s = disconnected_snapshot(sequence * 50);
                    s.session_id = "real-drive".into();
                    s.sequence = sequence;
                    s.game = if drive.ats {
                        GameKind::Ats
                    } else {
                        GameKind::Ets2
                    };
                    s.game_status = GameStatus::Driving;
                    s.source_map_id = Some(drive.source_map_id.clone());
                    s.vehicle.speed_mps = Some(kmh / 3.6);
                    s.vehicle.gear = Some(10);
                    s.vehicle.engine_rpm = Some(1_500.0);
                    // 55 mph in ATS, as its signs say; 80 km/h in ETS2.
                    s.navigation.speed_limit_mps =
                        Some(if drive.ats { 24.5872 } else { 80.0 / 3.6 });
                    s.vehicle.fuel_capacity_liters = Some(700.0);
                    s.vehicle.fuel_liters = Some(if shown.low_fuel { 40.0 } else { 450.0 });
                    s.vehicle.fuel_range_km = Some(if shown.low_fuel { 90.0 } else { 1200.0 });
                    s.vehicle.fuel_warning = Some(shown.low_fuel);
                    s.vehicle.fuel_consumption_liters_per_km = Some(0.375);
                    s.vehicle.fuel_warning_factor = Some(0.15);
                    // American trucks have no AdBlue tank.
                    s.vehicle.adblue_liters =
                        (!drive.ats).then_some(if shown.low_fuel { 6.0 } else { 45.0 });
                    s.vehicle.adblue_capacity_liters = Some(80.0);
                    s.vehicle.adblue_warning = Some(shown.low_fuel);
                    s.vehicle.adblue_consumption_liters_per_km = Some(0.02);
                    s.vehicle.rest_stop_minutes = Some(600);
                    s.vehicle.mandatory_break_minutes =
                        Some(if shown.break_soon { 25 } else { 200 });
                    s.position = Some(Position {
                        x: f64::from(a[0] + dx * t),
                        y: 0.0,
                        z: f64::from(a[1] + dz * t),
                        heading_rad: heading,
                    });
                    if shown.job {
                        with_job(&mut s, kmh, (left - at).max(0.0));
                    }
                    if shown.coach {
                        with_coach_job(&mut s);
                    }
                    if shown.faults {
                        with_faults(&mut s, sequence);
                    }
                    if shown.lights {
                        with_lights(&mut s, sequence);
                    }
                    truck.show(&mut s);
                    output.publish(s);
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    at += step;
                }
                carry = at - length;
                left -= length;
            }
        }
    });
}

fn option(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data_dir =
        PathBuf::from(option(&args, "--data-dir").unwrap_or_else(|| "target/serve-data".into()));
    let port =
        option(&args, "--port").map_or(Ok(cabpilot_protocol::DEFAULT_PORT), |p| p.parse())?;
    let loopback = args.iter().any(|a| a == "--loopback");
    let auto = args.iter().any(|a| a == "--auto-approve-for-testing");
    let print_link = args.iter().any(|a| a == "--print-link");
    let synthetic_route = args.iter().any(|a| a == "--synthetic-route");
    let synthetic = args.iter().any(|a| a == "--synthetic-drive");
    let synthetic_id = if args.iter().any(|a| a == "--synthetic-map") {
        if !synthetic || !loopback {
            return Err("--synthetic-map requires --synthetic-drive and --loopback".into());
        }
        Some(synthetic_map(&data_dir.join("maps"))?)
    } else {
        None
    };
    if synthetic_route && synthetic_id.is_none() {
        return Err("--synthetic-route requires --synthetic-map".into());
    }
    let real_map = option(&args, "--real-map").map(PathBuf::from);
    let real = match &real_map {
        Some(dir) => {
            if synthetic || synthetic_route || !loopback {
                return Err("--real-map needs --loopback and none of the synthetic options".into());
            }
            let from =
                point(&option(&args, "--drive-from").ok_or("--real-map needs --drive-from")?)?;
            let to = point(&option(&args, "--drive-to").ok_or("--real-map needs --drive-to")?)?;
            Some(real_drive(dir, from, to)?)
        }
        None => None,
    };
    let navigator = companion_server::navigation::Navigator::keeping_mode(
        match (&synthetic_id, &real_map) {
            (_, Some(dir)) => Arc::new(companion_server::navigation::FolderRoutes::new(dir)),
            (Some(id), None) if synthetic_route => SyntheticRoutes::new(id),
            _ => Arc::new(companion_server::navigation::NoRoutes),
        },
        data_dir.join("navigation.json"),
    );

    #[cfg(windows)]
    let identity = Identity::load_or_create(
        &data_dir.join("identity"),
        &companion_server::protect::Dpapi,
    )?;
    #[cfg(not(windows))]
    let identity = Identity::load_or_create(
        &data_dir.join("identity"),
        &companion_server::protect::Unprotected,
    )?;
    let identity = Arc::new(identity);
    let registry = Arc::new(DeviceRegistry::open(data_dir.join("devices.json"))?);
    let pairing = Arc::new(PairingManager::default());
    let hub = TelemetryHub::new();

    let approver: Arc<dyn Approver> = if auto {
        Arc::new(AutoApprove)
    } else {
        Arc::new(AskInTerminal)
    };
    let truck = FakeTruck::default();
    let made_up = synthetic || real_map.is_some();
    let buttons = truck.clone();
    let controls = Controls::new(move || {
        if made_up {
            return Some(Box::new(buttons.clone()) as Box<dyn ButtonLink>);
        }
        #[cfg(any(windows, target_os = "linux"))]
        return companion_server::controls::open_game_buttons();
        #[cfg(not(any(windows, target_os = "linux")))]
        None
    });
    let checkpoints: Arc<dyn CheckpointSource> = match option(&args, "--checkpoints") {
        Some(points) => {
            let points: Result<Vec<_>, _> = points.split(';').map(point).collect();
            Arc::new(MadeUpCheckpoints(
                points?.into_iter().map(|p| p.map(f64::from)).collect(),
            ))
        }
        None => Arc::new(companion_server::navigation::NoCheckpoints),
    };
    let server = tls::start(
        ServerOptions {
            display_name: "CabPilot example".into(),
            bind: if loopback {
                BindPolicy::Loopback
            } else {
                BindPolicy::PrivateInterfaces
            },
            port,
            ..ServerOptions::default()
        },
        Services {
            identity: Arc::clone(&identity),
            registry: Arc::clone(&registry),
            pairing: Arc::clone(&pairing),
            hub: Arc::clone(&hub),
            approver,
            maps: Arc::new(companion_server::maps::FolderMaps::new(
                real_map.clone().unwrap_or_else(|| data_dir.join("maps")),
            )),
            navigator: Arc::clone(&navigator),
            checkpoints,
            controls,
        },
    )
    .await?;

    if let Some(drive) = real {
        // The drive goes through the navigator, as the game's telemetry does.
        let staged = TelemetryHub::new();
        companion_server::navigation::spawn_stage(
            &tokio::runtime::Handle::current(),
            Arc::clone(&staged),
            Arc::clone(&hub),
            Arc::clone(&navigator),
        );
        let kmh = option(&args, "--drive-kmh").map_or(Ok(80.0), |v| v.parse())?;
        let given = |name: &str| args.iter().any(|a| a == name);
        let shown = Shown {
            low_fuel: given("--low-fuel"),
            break_soon: given("--break-soon"),
            job: given("--job"),
            coach: given("--coach"),
            faults: given("--faults"),
            lights: given("--lights"),
        };
        start_real_drive(drive, kmh, shown, truck.clone(), staged);
    }
    let source_hub = if made_up {
        TelemetryHub::new()
    } else {
        Arc::clone(&hub)
    };
    // With route data the snapshots go through the navigator on their way to the clients.
    let tagged_output = if synthetic_route {
        let staged = TelemetryHub::new();
        companion_server::navigation::spawn_stage(
            &tokio::runtime::Handle::current(),
            Arc::clone(&staged),
            Arc::clone(&hub),
            Arc::clone(&navigator),
        );
        staged
    } else {
        Arc::clone(&hub)
    };
    let _tagged = synthetic.then(|| {
        let mut source = source_hub.subscribe();
        let output = tagged_output;
        tokio::spawn(async move {
            while source.changed().await.is_ok() {
                let mut snapshot = (**source.borrow_and_update()).clone();
                if snapshot.position.is_some() {
                    snapshot.source_map_id.clone_from(&synthetic_id);
                    truck.show(&mut snapshot);
                }
                output.publish(snapshot);
            }
        })
    });
    let _feeder = synthetic.then(|| SyntheticDrive::start(source_hub));
    #[cfg(any(windows, target_os = "linux"))]
    let _source = (!synthetic && real_map.is_none())
        .then(|| spawn_source(open_game_mapping, Arc::clone(&hub), SourceConfig::default()));

    println!("server id   : {}", identity.server_id());
    println!("fingerprint : {}", identity.fingerprint_text());
    println!("listening on: {:?}", server.local_addrs());
    println!("paired devices: {}", registry.list().len());
    let host = if loopback {
        "127.0.0.1".to_owned()
    } else {
        private_interface_addresses()?
            .first()
            .map(ToString::to_string)
            .unwrap_or_default()
    };
    let port = server.local_addrs()[0].port();

    let show = move |pairing: &PairingManager| -> Result<(), Box<dyn std::error::Error>> {
        let offer = pairing.create_offer();
        let link = companion_server::pairing_uri(&identity, &host, port, &offer)?;
        let code = QrCode::new(link.as_bytes())
            .map_err(|error| format!("cannot build the QR code: {error}"))?;
        println!(
            "\nScan with the CabPilot app (valid for {} s):\n",
            offer.expires_in.as_secs()
        );
        println!(
            "{}",
            code.render::<unicode::Dense1x2>().quiet_zone(true).build()
        );
        if print_link {
            // The link contains the one-use secret: only for scripted tests.
            println!("pairing link: {link}");
        }
        Ok(())
    };
    show(&pairing)?;
    println!("Press Enter for a new code, Ctrl+C to stop.");

    // Enter in the terminal asks for a new code. Without a terminal this thread ends and the server keeps running.
    let (enter, mut presses) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        while std::io::stdin()
            .lock()
            .read_line(&mut line)
            .is_ok_and(|read| read > 0)
        {
            line.clear();
            let _ = enter.send(());
        }
    });
    loop {
        match presses.recv().await {
            Some(()) => show(&pairing)?,
            None => std::future::pending::<()>().await,
        }
    }
}
