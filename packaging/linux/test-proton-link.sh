#!/bin/sh
# The telemetry link as it is on a Steam Deck: the plugin's side under Wine, the reader a Linux
# program. Runs in the "check" stage of the Dockerfile beside it.
set -eu
shared=/dev/shm/CabPilot.Telemetry.v1
log=$(mktemp)
cargo build --locked -p telemetry-ipc --example watch
cargo build --locked --target x86_64-pc-windows-gnu -p telemetry-ipc --example publish
publisher=target/x86_64-pc-windows-gnu/debug/examples/publish.exe

fail() { echo "FAILED: $1" >&2; cat "$log" >&2; exit 1; }
# until <seconds> <what> <command...>
until_ok() {
    tries=$(($1 * 10)); what=$2; shift 2
    while ! "$@"; do
        tries=$((tries - 1))
        [ "$tries" -gt 0 ] || fail "$what"
        sleep 0.1
    done
}
gone() { [ ! -e "$shared" ]; }
seen() { [ "$(grep -c "$1" "$log")" -ge "$2" ]; }

stdbuf -oL target/debug/examples/watch > "$log" 2>&1 &
watch=$!
trap 'kill $watch 2>/dev/null || true' EXIT

wine "$publisher" 5 &
until_ok 60 "the reader sees no frames" seen 'speed 90.0 km/h' 1
wait $!
until_ok 10 "the file is left after a normal exit" gone

kill $watch
stdbuf -oL target/debug/examples/watch > "$log" 2>&1 &
watch=$!
wine "$publisher" 60 &
until_ok 60 "a second publisher is not seen" seen 'speed 90.0 km/h' 1
# As when the game crashes: nothing in the process gets to clean up.
pkill -9 -f 'examples.publish' || fail "no publisher to kill"
until_ok 10 "the file is left after a crash" gone
echo "the telemetry link between Wine and Linux works"
