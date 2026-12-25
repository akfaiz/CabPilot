//! The `map-build` command line. The tool itself is in the library of this
//! package, which the desktop app also carries.

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    map_build::main_with_args(&args)
}
