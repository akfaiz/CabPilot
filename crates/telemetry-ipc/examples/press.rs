//! Developer tool: press a button of the running game through the plugin.
//!
//! ```text
//! cargo run -p telemetry-ipc --example press                    # the buttons, and whether the game listens
//! cargo run -p telemetry-ipc --example press -- lights          # a tap as short as can be
//! cargo run -p telemetry-ipc --example press -- horn 1500       # held for 1.5 seconds
//! cargo run -p telemetry-ipc --example press -- --watch         # say when the game starts or stops listening
//! ```
//!
//! Add `--after 5` to have five seconds to go to the game. Not to be used while
//! the desktop app runs: only one program may hold the buttons.
#![cfg(any(windows, target_os = "linux"))]

use std::error::Error;
use std::thread::sleep;
use std::time::{Duration, Instant};

use telemetry_ipc::DEFAULT_INPUT_MAPPING_NAME;
use telemetry_ipc::input::{Button, InputMapping, InputSender, LEASE};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut wait = Duration::ZERO;
    if let Some(at) = args.iter().position(|arg| arg == "--after") {
        let seconds = args.get(at + 1).ok_or("--after needs seconds")?.parse()?;
        wait = Duration::from_secs(seconds);
        args.drain(at..=at + 1);
    }
    let mapping = InputMapping::open(DEFAULT_INPUT_MAPPING_NAME)
        .map_err(|error| format!("no plugin with a button box in a running game: {error}"))?;
    let sender = InputSender::open(mapping).map_err(|error| format!("{error:?}"))?;

    let Some(id) = args.first() else {
        println!("game listens: {}", sender.is_active());
        for button in Button::ALL {
            println!("{:<26} {}", button.id(), button.mix());
        }
        return Ok(());
    };
    if id == "--watch" {
        let started = Instant::now();
        let mut last = None;
        loop {
            let active = sender.is_active();
            if last.replace(active) != Some(active) {
                println!(
                    "{:>8.1} s  listens: {active}",
                    started.elapsed().as_secs_f32()
                );
            }
            sleep(Duration::from_millis(50));
        }
    }
    let button = Button::from_id(id).ok_or("no such button; run without arguments for the list")?;
    let hold = Duration::from_millis(args.get(1).map_or(Ok(0), |ms| ms.parse())?);

    sleep(wait);
    println!("game listens: {}", sender.is_active());
    sender.set(button, true);
    let pressed = Instant::now();
    while pressed.elapsed() < hold {
        sender.beat();
        sleep(LEASE / 5);
    }
    sender.set(button, false);
    // Let the game see it before this program goes.
    sleep(Duration::from_millis(100));
    println!("pressed {} for {} ms", button.id(), hold.as_millis());
    Ok(())
}
