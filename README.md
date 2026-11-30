# Aerugo: Shin Megami Tensei III

An open-source, from-scratch engine reimplementation of **Shin Megami Tensei III: Nocturne HD Remaster**,
written in Rust.

Aerugo reads the game data from your own installed copy of the Steam release and runs it with a new engine:
a Vulkan renderer, SDL3 for windowing, input and audio, and a faithful reimplementation of the game logic.

> **Status: early development.** Nothing is playable yet. The current milestone builds the foundations:
> window, Vulkan renderer, fixed-tick clock, reading the game's asset bundles. See [docs/ROADMAP.md](docs/ROADMAP.md).

## Goals

- Faithful game logic, tick for tick.
- The game's art as designed, drawn by a modern renderer.
- Any resolution and aspect ratio, ultrawide up to 32:9.
- No frame-rate cap: the simulation keeps the original 30 ticks per second and every displayed frame
  interpolates between ticks, including animation.
- Linux and Windows.

## You need your own copy of the game

Aerugo contains **no game data**. It needs the Steam release of *Shin Megami Tensei III: Nocturne HD
Remaster* installed on your machine. Point Aerugo at the installation folder (the one containing
`smt3hd_Data`) with `--game <folder>` or the `AERUGO_GAME_DIR` environment variable.
Please do not open issues asking for game files.

## Building

Requirements:

- Rust 1.97 or newer (`rustup` picks the pinned toolchain automatically)
- A Vulkan 1.3 capable GPU and driver
- SDL3 3.2 or newer as a system library
- `glslc` (from shaderc) to compile the shaders

```sh
cargo run --release -- --game "/path/to/smt3hd"
cargo run --release -- --game "/path/to/smt3hd" --lang ja                    # language (default en)
```

The game currently boots into its opening: the Atlus logo, the opening movie, then the title screen over the
press-start movie (skip and confirm with the keyboard or a gamepad), then the main menu over its background movie:
the entries and their help text in the game's own fonts and distance-field shader, cursor movement, and cancel
back to "press start". NEW GAME leads to the difficulty select and its confirmation, then into the opening event:
its script runs and its dialogue appears in the message window, revealed character by character and paged with
the confirm button, with its choices and the name entry screen (western languages). It runs to its end with its
3D scene, music, effects and voices, and leads into the field: the train announcement, the arrival at the
station, and walking around it with the camera following. Talking to the
staff and leaving the station work too, and so does the overview of the town with its places. Events entered
from there run as far as they are ported.

Useful while developing:

```sh
cargo run --release -- --game "/path/to/smt3hd" view-texture title t_logo   # show one texture
cargo run --release -- --game "/path/to/smt3hd" play-sound b_bgm01           # play one sound
cargo run --release -- --vsync                                              # cap to the display rate
AERUGO_CAPTURE=40:logo.ppm cargo run --release -- --game "/path/to/smt3hd"  # save the frame at tick 40
```

`F11` toggles fullscreen.

## Licences of dependencies

Every dependency of the runtime is under a permissive licence (MIT, Apache-2.0, BSD, Zlib); `cargo deny` checks
this. Where no such decoder exists for a format the game uses, Aerugo has its own.

## Legal

Aerugo is an independent project, not affiliated with or endorsed by ATLUS or SEGA. *Shin Megami Tensei* is a
trademark of ATLUS. The code is MIT-licensed (see [LICENSE](LICENSE)); the game's data is not part of this
repository and is not covered by that license.
