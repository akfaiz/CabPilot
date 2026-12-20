//! Announce a CabPilot server with mDNS for a while, so another mDNS client can
//! be pointed at it (cross-implementation checks, the Android app on a real
//! network). It announces only; nothing listens on the port.
//!
//! ```text
//! cargo run -p companion-server --example announce -- [--name NAME] [--id ID] [--port N] [--seconds N]
//! ```

use std::time::Duration;

use companion_server::discovery::Advertiser;
use companion_server::tls::private_interface_addresses;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut name = "CabPilot announce check".to_owned();
    let mut id = "0123456789abcdef0123456789abcdef".to_owned();
    let mut port = 47890_u16;
    let mut seconds = 30_u64;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--name" => name = value()?,
            "--id" => id = value()?,
            "--port" => port = value()?.parse()?,
            "--seconds" => seconds = value()?.parse()?,
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let addresses = private_interface_addresses()?;
    let advertiser = Advertiser::start(&name, &id, &addresses, port)?;
    println!(
        "announcing {} at {addresses:?} port {port} for {seconds} s",
        advertiser.fullname()
    );
    std::thread::sleep(Duration::from_secs(seconds));
    Ok(())
}
