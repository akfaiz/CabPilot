//! Looks inside an SCS archive. Read-only: it never writes a file, so it can
//! be pointed at the game folder safely.
//!
//! ```text
//! scs-inspect info   <archive>
//! scs-inspect ls     <archive> [path]
//! scs-inspect cat    <archive> <path>          raw bytes to stdout
//! scs-inspect texture <archive> <path>         a HashFS 2 texture: "<w> <h>" on stderr,
//!                                              RGBA bytes on stdout
//! scs-inspect hash   <archive> <path>          the path's hash, and whether
//!                                              the archive has that entry
//! scs-inspect verify <archive> [--no-read]     every listed file is found and
//!                                              (unless --no-read) inflates
//! ```

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use scs_archive::{Archive, Format, Limits};

const USAGE: &str = "usage:
  scs-inspect info   <archive>
  scs-inspect ls     <archive> [path]
  scs-inspect cat    <archive> <path>
  scs-inspect texture <archive> <path>
  scs-inspect hash   <archive> <path>
  scs-inspect verify <archive> [--no-read]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("scs-inspect: {message}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let [command, archive, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let mut fs = scs_archive::open(Path::new(archive), Limits::default())
        .map_err(|e| format!("{archive}: {e}"))?;
    match (command.as_str(), rest) {
        ("info", []) => {
            info(fs.as_ref());
            Ok(ExitCode::SUCCESS)
        }
        ("ls", rest) if rest.len() <= 1 => {
            let path = rest.first().map_or("", String::as_str);
            let listing = fs.list(path).map_err(|e| e.to_string())?;
            for dir in &listing.dirs {
                println!("{dir}/");
            }
            for file in &listing.files {
                println!("{file}");
            }
            Ok(ExitCode::SUCCESS)
        }
        ("cat", [path]) => {
            let bytes = fs.read(path).map_err(|e| e.to_string())?;
            std::io::stdout()
                .lock()
                .write_all(&bytes)
                .map_err(|e| e.to_string())?;
            Ok(ExitCode::SUCCESS)
        }
        ("texture", [path]) => {
            // The size goes to stderr, the RGBA pixels to stdout.
            let texture = fs.read_texture(path).map_err(|e| e.to_string())?;
            eprintln!("{} {}", texture.width, texture.height);
            std::io::stdout()
                .lock()
                .write_all(&texture.rgba)
                .map_err(|e| e.to_string())?;
            Ok(ExitCode::SUCCESS)
        }
        ("texture-large", [path]) => {
            let texture = fs
                .read_large_texture(path, 64 << 20)
                .map_err(|e| e.to_string())?;
            eprintln!("{} {}", texture.width, texture.height);
            std::io::stdout()
                .lock()
                .write_all(&texture.rgba)
                .map_err(|e| e.to_string())?;
            Ok(ExitCode::SUCCESS)
        }
        ("texinfo", [path]) => {
            println!("{:?}", fs.texture_header(path).map_err(|e| e.to_string())?);
            Ok(ExitCode::SUCCESS)
        }
        ("hash", [path]) => {
            println!(
                "{:016x} {} {path}",
                scs_archive::city_hash64(path.trim_matches('/').as_bytes()),
                if fs.exists(path) { "found" } else { "absent" }
            );
            Ok(ExitCode::SUCCESS)
        }
        ("verify", flags) if flags.iter().all(|f| f == "--no-read") => {
            Ok(verify(fs.as_mut(), flags.is_empty()))
        }
        _ => Err(USAGE.into()),
    }
}

fn info(fs: &dyn Archive) {
    match fs.format() {
        Format::HashFs(version) => println!("format: HashFS {version:?}"),
        Format::Zip => println!("format: ZIP"),
        Format::Folder => println!("format: folder"),
    }
    println!(
        "root listing: {}",
        if fs.is_directory("") {
            "present"
        } else {
            "missing"
        }
    );
}

/// Walks every directory listing and checks that each listed file's hash is
/// an entry. That is the check that the path hash is right: a wrong hash
/// finds nothing. With `read`, each file is also inflated.
fn verify(fs: &mut dyn Archive, read: bool) -> ExitCode {
    let started = Instant::now();
    let (files, hidden) = match scs_archive::walk_all(fs) {
        Ok(walk) => {
            if !walk.root_listed {
                println!("no root listing: walked the usual top-level folders only");
            }
            (walk.files, walk.hidden_names)
        }
        Err(e) => {
            eprintln!("scs-inspect: cannot walk the archive: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut missing = Vec::new();
    let mut unreadable = Vec::new();
    let mut unsupported = 0_usize;
    let mut textures = 0_usize;
    let mut bytes = 0_u64;
    for path in &files {
        if !fs.exists(path) {
            missing.push(path.clone());
            continue;
        }
        if read {
            match fs.read(path) {
                Ok(data) => bytes += data.len() as u64,
                Err(scs_archive::ArchiveError::UnsupportedCompression(_)) => unsupported += 1,
                Err(scs_archive::ArchiveError::NoPlainData(_)) => textures += 1,
                Err(e) => unreadable.push(format!("{path}: {e}")),
            }
        }
    }
    println!("listed files: {}", files.len());
    println!("not found by hash: {}", missing.len());
    if read {
        println!("read ok: {} bytes", bytes);
        println!("unreadable: {}", unreadable.len());
    }
    println!("textures without plain data: {textures}");
    println!("unsupported compression: {unsupported}");
    println!("names left out (not UTF-8 or unsafe): {hidden}");
    println!("took {:.1} s", started.elapsed().as_secs_f64());
    for path in missing.iter().take(10) {
        println!("  missing: {path}");
    }
    for line in unreadable.iter().take(10) {
        println!("  unreadable: {line}");
    }
    if missing.is_empty() && unreadable.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
