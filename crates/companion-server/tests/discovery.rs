//! The mDNS announcement, seen by our own browser on a real network interface.
//! These tests need a private IPv4 interface; without one they report that and
//! pass, because there is nothing to announce on.

use std::collections::HashSet;
use std::time::Duration;

use companion_server::discovery::{Advertiser, browse};
use companion_server::tls::private_interface_addresses;

const ID: &str = "0123456789abcdef0123456789abcdef";

fn some_private_address() -> Option<std::net::Ipv4Addr> {
    private_interface_addresses().ok()?.into_iter().next()
}

#[test]
fn an_announced_server_is_found_with_its_id_port_and_address() {
    let Some(address) = some_private_address() else {
        eprintln!("SKIPPED: no private IPv4 interface on this machine");
        return;
    };
    let advertiser = Advertiser::start("Test PC", ID, &[address], 47890).unwrap();
    assert!(advertiser.fullname().starts_with("Test PC._cabpilot._tcp"));

    let found = browse(Duration::from_secs(6)).unwrap();
    let ours = found
        .iter()
        .find(|server| server.server_id == ID)
        .unwrap_or_else(|| panic!("announcement not seen; saw {found:?}"));
    assert_eq!(ours.name, "Test PC");
    assert_eq!(ours.port, 47890);
    assert!(ours.addresses.contains(&address), "{:?}", ours.addresses);
    drop(advertiser);
}

#[test]
fn a_withdrawn_announcement_goes_away() {
    let Some(address) = some_private_address() else {
        eprintln!("SKIPPED: no private IPv4 interface on this machine");
        return;
    };
    let other_id = "fedcba9876543210fedcba9876543210";
    let advertiser = Advertiser::start("Short lived", other_id, &[address], 47891).unwrap();
    assert!(
        browse(Duration::from_secs(6))
            .unwrap()
            .iter()
            .any(|s| s.server_id == other_id)
    );
    drop(advertiser);
    // A fresh browser may still hear a cached copy for a moment; after the
    // goodbye packet and a short wait it must be gone.
    std::thread::sleep(Duration::from_secs(1));
    let after: HashSet<String> = browse(Duration::from_secs(3))
        .unwrap()
        .into_iter()
        .map(|s| s.server_id)
        .collect();
    assert!(
        !after.contains(other_id),
        "still announced after drop: {after:?}"
    );
}

#[test]
fn there_is_nothing_to_announce_without_addresses() {
    assert!(Advertiser::start("x", ID, &[], 1).is_err());
}
