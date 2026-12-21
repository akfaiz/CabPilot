//! Run the LAN API for real: pinned TLS on your private network interfaces,
//! live data from the game's shared memory (or from `telemetry-replay replay`).
//!
//! ```text
//! cargo run -p companion-server --example serve -- [--data-dir DIR] [--port N]
//!                                                  [--loopback] [--auto-approve-for-testing] [--print-link]
//!                                                  [--synthetic-drive] [--synthetic-map]
//!
//! `--synthetic-map` requires `--synthetic-drive` and builds a tiny matching
//! package from the made-up drive, for testing the Android map and marker.
//! Use a separate test data directory; it is never the real game's map.
//! ```
//!
//! `--synthetic-drive` feeds a repeating made-up drive instead of the game, so
//! clients can be tested without ETS2 (the Android core tests use it).
//!
//! It prints a pairing QR code. Press Enter for a fresh one. Every pairing
//! asks for approval here, in this terminal, unless `--auto-approve-for-testing`
//! is given (never use that on a network you do not control).

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use companion_server::devices::DeviceRegistry;
use companion_server::identity::Identity;
use companion_server::pairing::{
    ApprovalRequest, Approver, AutoApprove, BoxFuture, PairingManager,
};
use companion_server::telemetry::{SourceConfig, TelemetryHub, open_game_mapping, spawn_source};
use companion_server::tls::{
    self, BindPolicy, ServerOptions, Services, private_interface_addresses,
};
use qrcode::QrCode;
use qrcode::render::unicode;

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
/// generated from the very same drive that it publishes. Written as a v2
/// vector package (`synthetic.pmtiles`) so the Android map screen can be tried
/// end to end with a live marker.
fn synthetic_map(dir: &std::path::Path) -> Result<String, Box<dyn std::error::Error>> {
    use map_tiles::{Line, RoadClass};
    let (_, records) = telemetry_replay::synthetic_drive(10);
    let lines: Vec<Line> = records
        .windows(2)
        .map(|pair| {
            let point = |r: &telemetry_replay::Record| [r.frame.position_x, r.frame.position_z];
            Line {
                a: point(&pair[0]),
                b: point(&pair[1]),
                class: RoadClass::Main,
                secret: false,
                level: 0,
            }
        })
        .collect();
    let id = "synthetic-drive-v2".to_owned();
    std::fs::create_dir_all(dir)?;
    synthetic_vector_map(dir, &lines, &id)?;
    Ok(id)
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
        extent: settings.extent,
        min_zoom: 6,
        max_zoom: 14,
        layers: vec![LayerInfo::roads()],
        capabilities: vec!["roads".into()],
        warnings: vec!["Synthetic test map; not game geometry".into()],
    })?;
    Ok(())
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
    let synthetic = args.iter().any(|a| a == "--synthetic-drive");
    let synthetic_id = if args.iter().any(|a| a == "--synthetic-map") {
        if !synthetic || !loopback {
            return Err("--synthetic-map requires --synthetic-drive and --loopback".into());
        }
        Some(synthetic_map(&data_dir.join("maps"))?)
    } else {
        None
    };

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
                data_dir.join("maps"),
            )),
            navigator: companion_server::navigation::Navigator::new(Arc::new(
                companion_server::navigation::NoRoutes,
            )),
        },
    )
    .await?;

    let source_hub = if synthetic_id.is_some() {
        TelemetryHub::new()
    } else {
        Arc::clone(&hub)
    };
    let _tagged = synthetic_id.map(|id| {
        let mut source = source_hub.subscribe();
        let output = Arc::clone(&hub);
        tokio::spawn(async move {
            while source.changed().await.is_ok() {
                let mut snapshot = (**source.borrow_and_update()).clone();
                if snapshot.position.is_some() {
                    snapshot.source_map_id = Some(id.clone());
                }
                output.publish(snapshot);
            }
        })
    });
    let _feeder = synthetic.then(|| SyntheticDrive::start(source_hub));
    #[cfg(windows)]
    let _source = (!synthetic)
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
