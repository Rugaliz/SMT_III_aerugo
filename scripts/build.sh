#!/usr/bin/env bash
# Builds the Linux executable `smt_iii_aerugo` (optimised) into ./dist/linux. Every run is a clean build.
#
#   scripts/build.sh                    build only   -> dist/linux/smt_iii_aerugo
#   scripts/build.sh --install "<dir>"  build and copy it into the game's folder (the one with smt3hd_Data)
#
# Copy the executable into the game's folder and start it there, or start it from anywhere with
# `--game "<the game's folder>"`. For Windows: scripts/build-windows.sh
#
# Requirements: a Rust toolchain, a shader compiler (`glslc` or `glslangValidator`) and SDL3. Without SDL3's
# development files, SDL3 is built from source into the executable: that needs CMake and the X11/Wayland/audio headers.
#   Arch:          pacman -S rustup shaderc sdl3
#   Debian/Ubuntu: apt install glslang-tools spirv-tools cmake
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

dir=""
while [ $# -gt 0 ]; do
    case "$1" in
        --install) dir="${2:-}"; [ -n "$dir" ] || { echo "--install needs the game's folder" >&2; exit 2; }; shift 2 ;;
        -h|--help) sed -n '2,13p' "${BASH_SOURCE[0]}"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
if [ -n "$dir" ] && [ ! -d "$dir/smt3hd_Data/StreamingAssets/PC" ]; then
    echo "'$dir' does not look like the game's folder (no smt3hd_Data)" >&2
    exit 2
fi

missing=0
need() { command -v "$1" >/dev/null 2>&1 || { echo "missing tool: $1${2:+ ($2)}" >&2; missing=1; }; }
need cargo
command -v glslc >/dev/null 2>&1 || command -v glslangValidator >/dev/null 2>&1 \
    || { echo "missing tool: glslc or glslangValidator" >&2; missing=1; }

# the system's SDL3 when its development files are there, else SDL3 built from source into the executable
features=()
if pkg-config --exists sdl3 2>/dev/null || ldconfig -p 2>/dev/null | grep -q 'libSDL3\.so '; then
    echo "== using the system's SDL3"
else
    echo "== no SDL3 development files found: SDL3 is built from source into the executable"
    need cmake "builds SDL3"
    features=(--features aerugo/static-sdl)
fi
[ "$missing" = 0 ] || exit 1

# A build folder of its own, so that cleaning it touches no other build. SDL3's own build reports its library
# folder split at spaces: build where the path has none.
tdir="$root/target/player-linux"
case "$tdir" in
    *" "*) tdir="${XDG_CACHE_HOME:-$HOME/.cache}/smt_iii_aerugo/player-linux"
           echo "== the source folder's path has spaces: building in $tdir" ;;
esac
export CARGO_TARGET_DIR="$tdir"

echo "== cleaning earlier build output"
[ ! -d "$tdir" ] || cargo clean
out="$root/dist/linux/smt_iii_aerugo"
rm -f "$out"

echo "== building for Linux (dist profile: optimised, no debug info)"
cargo build --locked --profile dist -p aerugo "${features[@]}"
mkdir -p dist/linux
cp -f "$tdir/dist/smt_iii_aerugo" "$out"
echo "== built: $out ($(du -h "$out" | cut -f1))"

if [ -n "$dir" ]; then
    cp -f "$out" "$dir/smt_iii_aerugo"
    echo "== installed: $dir/smt_iii_aerugo"
fi
