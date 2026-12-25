#!/bin/sh
# Drive the debug desktop app with a command file, away from the player's data.
# Usage, from the repository root: drive.sh <commands.txt> [en|id|de|pt-BR] [light|dark] [WIDTHxHEIGHT]
# "@shots" in the command file becomes the screenshot folder. Replies go to standard output, one JSON line each.
set -eu
[ -f Cargo.lock ] && [ -d apps/desktop ] || { echo "run this from the repository root" >&2; exit 2; }
[ $# -ge 1 ] && [ -f "$1" ] || { echo "usage: drive.sh <commands.txt> [en|id|de|pt-BR] [light|dark] [WIDTHxHEIGHT]" >&2; exit 2; }
commands=$1 language=${2:-en} theme=${3:-light} size=${4:-780x560}

run=target/e2e-desktop
rm -rf "$run/data"
mkdir -p "$run/data" "$run/empty" "$run/shots"
if command -v cygpath >/dev/null 2>&1; then
    root=$(cygpath -m "$PWD/$run") exe=target/debug/cabpilot.exe
else
    root=$PWD/$run exe=target/debug/cabpilot
fi

# A build without the driver (any other cargo command makes one) ignores the folders below and would open the
# player's own data on the network.
grep -q CABPILOT_DATA_DIR "$exe" 2>/dev/null || {
    echo "no driver in $exe: cargo build -p cabpilot-desktop --features driver" >&2
    exit 2
}

# Folders without a game: no plugin can be installed and no game log is read.
{
    echo "theme=$theme"
    echo "language=$language"
    for key in game_dir game_user_dir ats_dir ats_user_dir; do echo "$key=$root/empty"; done
} >"$run/data/desktop-settings.txt"
sed "s|@shots|$root/shots|g" "$commands" >"$run/commands.txt"

# Steam's cloud folder holds profiles too. The app looks for Steam in these folders (HOME on Linux).
[ "$exe" = target/debug/cabpilot ] && export HOME="$root/empty"
status=0
env "ProgramFiles=$root/empty" "ProgramFiles(x86)=$root/empty" \
    CABPILOT_DATA_DIR="$root/data" CABPILOT_LOOPBACK_ONLY=1 \
    GPUI_KIT_DRIVER=stdin GPUI_KIT_DRIVER_SIZE="$size" \
    timeout 90 "$exe" <"$run/commands.txt" >"$run/replies.jsonl" 2>"$run/stderr.log" || status=$?
cat "$run/replies.jsonl"
if [ ! -s "$run/replies.jsonl" ]; then
    echo "the app answered nothing: is another CabPilot running?" >&2
    status=1
fi
[ -s "$run/stderr.log" ] && { echo "--- stderr" >&2; cat "$run/stderr.log" >&2; }
echo "exit $status, screenshots in $run/shots" >&2
exit "$status"
