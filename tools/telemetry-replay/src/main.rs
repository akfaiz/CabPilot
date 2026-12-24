//! `telemetry-replay`: record a live drive, inspect it, or replay it as if the
//! game were running.
//!
//! ```text
//! telemetry-replay record <file.cabrec> [--seconds N] [--name MAPPING]
//! telemetry-replay synth  <file.cabrec> [--seconds N]
//! telemetry-replay info   <file.cabrec>
//! telemetry-replay replay <file.cabrec> [--speed X] [--loop] [--name MAPPING]
//! ```

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use telemetry_replay::{RecordingReader, RecordingWriter, record, summarize, synthetic_drive};

const USAGE: &str = "usage:
  telemetry-replay record <file.cabrec> [--seconds N] [--name MAPPING]
                                                        attach to the running game and save every frame
  telemetry-replay synth  <file.cabrec> [--seconds N]   write a deterministic synthetic drive (no game needed)
  telemetry-replay info   <file.cabrec>                  summarize a recording
  telemetry-replay replay <file.cabrec> [--speed X] [--loop] [--name MAPPING]
                                                        publish a recording as if the game were running";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("record") => cmd_record(&args[1..]),
        Some("synth") => cmd_synth(&args[1..]),
        Some("info") => cmd_info(&args[1..]),
        Some("replay") => cmd_replay(&args[1..]),
        _ => Err("missing or unknown command".into()),
    }
}

/// Value of `--name value`, if present.
fn option<'a>(args: &'a [String], name: &str) -> Result<Option<&'a str>, String> {
    match args.iter().position(|arg| arg == name) {
        None => Ok(None),
        Some(index) => args
            .get(index + 1)
            .map(|value| Some(value.as_str()))
            .ok_or_else(|| format!("{name} needs a value")),
    }
}

fn file_arg(args: &[String]) -> Result<&str, String> {
    args.first()
        .map(String::as_str)
        .filter(|arg| !arg.starts_with("--"))
        .ok_or_else(|| "missing file argument".to_owned())
}

fn open_recording(path: &str) -> Result<RecordingReader<BufReader<File>>, String> {
    let file = File::open(path).map_err(|error| format!("cannot open {path}: {error}"))?;
    RecordingReader::new(BufReader::new(file)).map_err(|error| format!("{path}: {error}"))
}

fn cmd_synth(args: &[String]) -> Result<(), String> {
    let path = file_arg(args)?;
    let seconds = option(args, "--seconds")?
        .map(|value| {
            value
                .parse::<u32>()
                .ok()
                .filter(|seconds| (10..=3_600).contains(seconds))
                .ok_or_else(|| "--seconds must be a whole number from 10 to 3600".to_owned())
        })
        .transpose()?
        .unwrap_or(60);
    let (header, records) = synthetic_drive(seconds);
    let out = File::create(path).map_err(|error| format!("cannot create {path}: {error}"))?;
    let mut writer =
        RecordingWriter::new(BufWriter::new(out), &header).map_err(|error| error.to_string())?;
    for record in &records {
        writer.append(record).map_err(|error| error.to_string())?;
    }
    writer.finish().map_err(|error| error.to_string())?;
    println!("wrote {} frames ({seconds} s) to {path}", records.len());
    Ok(())
}

fn cmd_info(args: &[String]) -> Result<(), String> {
    let path = file_arg(args)?;
    let reader = open_recording(path)?;
    let header = *reader.header();
    let summary = summarize(reader).map_err(|error| format!("{path}: {error}"))?;

    let seconds = summary.duration_us as f64 / 1_000_000.0;
    println!("file:        {path}");
    println!("ipc layout:  {}.{}", header.ipc_major, header.ipc_minor);
    println!("frames:      {}", summary.frames);
    println!("duration:    {seconds:.1} s");
    if seconds > 0.0 {
        println!(
            "rate:        {:.1} frames/s",
            summary.frames as f64 / seconds
        );
    }
    println!(
        "missed:      {} frames (gaps in the publisher's sequence)",
        summary.gaps
    );
    println!(
        "driving:     {} frames, paused: {} frames",
        summary.driving_frames, summary.paused_frames
    );
    println!("top speed:   {:.1} km/h", summary.max_speed_kmh);
    println!("channel coverage (frames with a value):");
    for (name, count) in &summary.coverage {
        println!("  {name:<24} {count}");
    }
    if summary.truncated {
        println!(
            "WARNING: the file ends in the middle of a record (the recorder was interrupted)."
        );
    }
    Ok(())
}

fn cmd_record(args: &[String]) -> Result<(), String> {
    let path = file_arg(args)?;
    let limit = option(args, "--seconds")?
        .map(|value| {
            value
                .parse::<f64>()
                .ok()
                .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
                .map(Duration::from_secs_f64)
                .ok_or_else(|| "--seconds must be a positive number".to_owned())
        })
        .transpose()?;

    #[cfg(any(windows, target_os = "linux"))]
    let reader = {
        use telemetry_ipc::mapping::NamedMapping;
        use telemetry_ipc::{DEFAULT_MAPPING_NAME, FrameReader};
        let name = option(args, "--name")?.unwrap_or(DEFAULT_MAPPING_NAME);
        let mapping = NamedMapping::open_read_only(name).map_err(|error| {
            format!("the shared memory '{name}' is not available ({error}); start the game with the CabPilot plugin first")
        })?;
        FrameReader::open(mapping)
            .map_err(|error| format!("shared memory is not ready: {error:?}"))?
    };
    #[cfg(not(any(windows, target_os = "linux")))]
    return Err("recording from the game is only supported on Windows and Linux".into());

    #[cfg(any(windows, target_os = "linux"))]
    {
        // Poll at about 1 ms instead of Windows' default 15.6 ms so a 60 fps
        // publisher is seen frame by frame.
        // SAFETY: plain system call; undone with `timeEndPeriod` below.
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::Media::timeBeginPeriod(1)
        };

        let out = File::create(path).map_err(|error| format!("cannot create {path}: {error}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        if limit.is_none() {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                stop.store(true, Ordering::Release);
            });
            println!("recording to {path}; press Enter to stop");
        } else {
            println!(
                "recording to {path} for {:.0} s",
                limit.map_or(0.0, |d| d.as_secs_f64())
            );
        }

        let result = record(&reader, BufWriter::new(out), &stop, limit, || {
            std::thread::sleep(Duration::from_millis(1));
        });
        // SAFETY: matches the `timeBeginPeriod(1)` above.
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::Media::timeEndPeriod(1)
        };

        let stats = result.map_err(|error| format!("recording failed: {error}"))?;
        println!(
            "saved {} frames over {:.1} s ({} missed, {} publisher restarts)",
            stats.frames,
            stats.duration_us as f64 / 1_000_000.0,
            stats.missed,
            stats.restarts
        );
        Ok(())
    }
}

fn cmd_replay(args: &[String]) -> Result<(), String> {
    let path = file_arg(args)?;
    let speed = option(args, "--speed")?
        .map(|value| {
            value
                .parse::<f64>()
                .ok()
                .filter(|speed| speed.is_finite() && *speed > 0.0)
                .ok_or_else(|| "--speed must be a positive number".to_owned())
        })
        .transpose()?
        .unwrap_or(1.0);
    let repeat = args.iter().any(|arg| arg == "--loop");
    let name = option(args, "--name")?;

    #[cfg(not(windows))]
    {
        let _ = (path, speed, repeat, name);
        Err(
            "replay publishes through a Windows named mapping and is only supported on Windows"
                .into(),
        )
    }

    #[cfg(windows)]
    {
        use telemetry_ipc::mapping::NamedMapping;
        use telemetry_ipc::{DEFAULT_MAPPING_NAME, FrameWriter};
        use telemetry_replay::replay;

        let name = name.unwrap_or(DEFAULT_MAPPING_NAME);
        if NamedMapping::open_read_only(name).is_ok() {
            return Err(format!(
                "a publisher already exists for '{name}' (is the game running?); use --name to replay into a separate mapping"
            ));
        }
        let header = *open_recording(path)?.header();
        let mapping = NamedMapping::create(name)
            .map_err(|error| format!("cannot create '{name}': {error}"))?;
        let generation = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |elapsed| elapsed.as_nanos() as u64);
        let mut writer = FrameWriter::initialize(mapping, generation, header.capabilities);

        let stop = AtomicBool::new(false);
        println!("replaying {path} at {speed}x into '{name}'; press Ctrl+C to stop");
        loop {
            let reader = open_recording(path)?;
            let published = replay(&mut writer, reader, speed, &stop, std::thread::sleep)
                .map_err(|error| format!("replay failed: {error}"))?;
            println!("published {published} frames");
            if !repeat {
                return Ok(());
            }
        }
    }
}
