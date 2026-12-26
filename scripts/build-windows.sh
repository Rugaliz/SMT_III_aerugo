#!/usr/bin/env bash
# Builds the Windows executable `smt_iii_aerugo.exe` on Linux (cross-compiled with MinGW-w64) into ./dist/windows.
# SDL3 is built into it, so it needs nothing but the game's data. Every run is a clean build.
#
#   scripts/build-windows.sh                    build only   -> dist/windows/smt_iii_aerugo.exe
#   scripts/build-windows.sh --install "<dir>"  build and copy it into the game's folder (the one with smt3hd_Data)
#
# Requirements: rustup (the script adds the x86_64-pc-windows-gnu target), the MinGW-w64 cross compiler
# (`x86_64-w64-mingw32-gcc`), CMake (builds SDL3) and a shader compiler (`glslc` or `glslangValidator`).
#   Arch:          pacman -S rustup mingw-w64-gcc cmake shaderc
#   Debian/Ubuntu: apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 cmake glslang-tools spirv-tools
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

dir=""
while [ $# -gt 0 ]; do
    case "$1" in
        --install) dir="${2:-}"; [ -n "$dir" ] || { echo "--install needs the game's folder" >&2; exit 2; }; shift 2 ;;
        -h|--help) sed -n '2,11p' "${BASH_SOURCE[0]}"; exit 0 ;;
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
need rustup
need x86_64-w64-mingw32-gcc "MinGW-w64 cross compiler"
need cmake "builds SDL3"
[ "$missing" = 0 ] || exit 1

# A build folder of its own, so that cleaning it touches no other build. SDL3's own build reports its library
# folder split at spaces: build where the path has none.
tdir="$root/target/player-windows"
case "$tdir" in
    *" "*) tdir="${XDG_CACHE_HOME:-$HOME/.cache}/smt_iii_aerugo/player-windows"
           echo "== the source folder's path has spaces: building in $tdir" ;;
esac
export CARGO_TARGET_DIR="$tdir"

echo "== cleaning earlier build output"
[ ! -d "$tdir" ] || cargo clean
out="$root/dist/windows/smt_iii_aerugo.exe"
rm -f "$out"

target=x86_64-pc-windows-gnu
rustup target list --installed | grep -qx "$target" || rustup target add "$target"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++
echo "== building for Windows ($target, SDL3 built in)"
cargo build --locked --profile dist -p aerugo --features aerugo/static-sdl --target "$target"
mkdir -p dist/windows
cp -f "$tdir/$target/dist/smt_iii_aerugo.exe" "$out"
echo "== built: $out ($(du -h "$out" | cut -f1))"

if [ -n "$dir" ]; then
    cp -f "$out" "$dir/smt_iii_aerugo.exe"
    echo "== installed: $dir/smt_iii_aerugo.exe"
fi
