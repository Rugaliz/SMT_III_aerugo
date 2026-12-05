#!/usr/bin/env bash
# Builds the executable `smt_iii_aerugo` for Linux and `smt_iii_aerugo.exe` for Windows (optimised) into ./dist.
#
#   scripts/build.sh                 both                 -> dist/linux/smt_iii_aerugo, dist/windows/smt_iii_aerugo.exe
#   scripts/build.sh --linux         Linux only
#   scripts/build.sh --windows       Windows only (cross-compiled with MinGW-w64)
#   scripts/build.sh --clean ...     remove earlier build output first
#
# The executables need only the game's data: run them with `--game <the game's folder>` (or set AERUGO_GAME_DIR).
# The Windows one has SDL3 built into it; so has the Linux one when the system has no SDL3 development files.
#
# Requirements: rustup, a shader compiler (`glslc` or `glslangValidator`), and
#   for Windows: the MinGW-w64 cross compiler (`x86_64-w64-mingw32-gcc`) and CMake (builds SDL3);
#   for Linux without SDL3 installed: CMake and the X11/Wayland/audio development headers.
#   Arch:          pacman -S rustup shaderc sdl3 mingw-w64-gcc cmake
#   Debian/Ubuntu: apt install glslang-tools spirv-tools cmake gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

name=smt_iii_aerugo
linux=1
windows=1
clean=0
while [ $# -gt 0 ]; do
    case "$1" in
        --linux) windows=0 ;;
        --windows) linux=0 ;;
        --clean) clean=1 ;;
        -h|--help) sed -n '2,16p' "${BASH_SOURCE[0]}"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
    shift
done

missing=0
need() { command -v "$1" >/dev/null 2>&1 || { echo "missing tool: $1${2:+ ($2)}" >&2; missing=1; }; }
need cargo
need rustup
command -v glslc >/dev/null 2>&1 || command -v glslangValidator >/dev/null 2>&1 \
    || { echo "missing tool: glslc or glslangValidator" >&2; missing=1; }

# Linux: the system's SDL3 when its development files are there, else SDL3 built from source into the executable.
linux_features=()
if [ "$linux" = 1 ]; then
    if pkg-config --exists sdl3 2>/dev/null || ldconfig -p 2>/dev/null | grep -q 'libSDL3\.so '; then
        echo "== Linux: using the system's SDL3"
    else
        echo "== Linux: no SDL3 development files found: SDL3 is built from source into the executable"
        need cmake "builds SDL3"
        linux_features=(--features aerugo/static-sdl)
    fi
fi
windows_target=x86_64-pc-windows-gnu
if [ "$windows" = 1 ]; then
    need x86_64-w64-mingw32-gcc "MinGW-w64 cross compiler"
    need cmake "builds SDL3"
fi
[ "$missing" = 0 ] || exit 1

# SDL3's own build reports its library folder split at spaces: build where the path has none.
tdir="$root/target"
case "$tdir" in
    *" "*) tdir="${XDG_CACHE_HOME:-$HOME/.cache}/smt_iii_aerugo/target"
           echo "== the source folder's path has spaces: building in $tdir" ;;
esac
export CARGO_TARGET_DIR="$tdir"

if [ "$clean" = 1 ]; then
    echo "== cleaning earlier build output"
    cargo clean
    rm -rf dist
fi

if [ "$linux" = 1 ]; then
    echo "== building for Linux (dist profile: optimised, no debug info)"
    cargo build --locked --profile dist -p aerugo "${linux_features[@]}"
    mkdir -p dist/linux
    cp -f "$tdir/dist/$name" "dist/linux/$name"
    echo "== built: $root/dist/linux/$name ($(du -h "dist/linux/$name" | cut -f1))"
fi

if [ "$windows" = 1 ]; then
    rustup target list --installed | grep -qx "$windows_target" || rustup target add "$windows_target"
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
    export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++
    echo "== building for Windows ($windows_target, SDL3 built in)"
    cargo build --locked --profile dist -p aerugo --features aerugo/static-sdl --target "$windows_target"
    mkdir -p dist/windows
    cp -f "$tdir/$windows_target/dist/$name.exe" "dist/windows/$name.exe"
    echo "== built: $root/dist/windows/$name.exe ($(du -h "dist/windows/$name.exe" | cut -f1))"
fi
