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
Remaster* installed on your machine. Put Aerugo in the installation folder (the one containing `smt3hd_Data`),
or name that folder with `--game <folder>` or the `AERUGO_GAME_DIR` environment variable.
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
staff and leaving the station work too, and so does the overview of the town with its places. The event at
Yoyogi Park plays to its end, and the hospital after it can be played up to its roof, with the pre-animated scene in its basement and its lightning, and the awakening after it
leads into the changed hospital, where the place's name and the moon show on the screen. Characters cast their shadows in fields and events.

LOAD GAME lists the port's own saved games, or those of the file given with `--save` (the original's
`SMT3HDDATA.sav`, which is only read), and goes on from the terminal where one was saved, with its event flags, variables, items and names. CONTINUE goes on from
the suspended game, which is then gone from the port's own file. CONFIG has its six tabs: sound volumes, game options, graphics (render
scale, shadows, antialiasing, brightness, contrast), display, and gamepad and keyboard bindings; settings are kept in
`~/.config/aerugo-smt3/settings.txt` (`AERUGO_SETTINGS` names another file). In the field, the camp menu has items,
skills, the party, stats and the system's entries; a game suspended from it is kept in `saves.sav` beside the settings
(`AERUGO_SAVES` names another file), in the original's format. The magatama can be looked at
and ingested there too. Loading from the menu is not ported yet. Terminals work: travelling between them and saving, into the same
`saves.sav`. Healing fountains and shops are open too, and so is the
shop that trades items and demons for gems. In the cathedral demons are fused, registered and called again from the
compendium; the ritual itself is not shown yet. Walking leads into battles, and so do the scripts of events, fields and
trapped boxes; what follows such a battle goes on after it. DOWNLOADABLE CONTENTS
opens the game's page in Steam, and newly installed contents are announced once before the menu. The license
information, the localization credits and EXIT work too.

Useful while developing:

```sh
cargo run --release -- --game "/path/to/smt3hd" view-texture title t_logo   # show one texture
cargo run --release -- --game "/path/to/smt3hd" play-sound b_bgm01           # play one sound
cargo run --release -- --vsync                                              # vertical sync, whatever the settings say
cargo run --release -- --msaa 8                                             # samples per pixel while antialiasing is on (4: default)
cargo run --release -- --anisotropy 8                                       # anisotropic filtering (1: off, 16: default)
cargo run --release -- --save SMT3HDDATA.sav                                # saved games for LOAD GAME
cargo run --release -- --import-saves SMT3HDDATA.sav                        # copy them into the port's own saves
AERUGO_SLOT=3 cargo run --release -- --save SMT3HDDATA.sav                  # go on from a slot at once
AERUGO_FIELD=14,1,01pos_01 AERUGO_FLAGS=2,1056 cargo run --release          # start in a field, with event flags
AERUGO_EVENT=603,14 cargo run --release                                      # start with an event, go on in a field
AERUGO_CAPTURE=40:logo.ppm cargo run --release -- --game "/path/to/smt3hd"  # save the frame at tick 40
```

`F11` toggles fullscreen.

### Executables for Linux and Windows

`scripts/build.sh` makes a clean, optimised build for Linux (`dist/linux/smt_iii_aerugo`) and
`scripts/build-windows.sh` one for Windows (`dist/windows/smt_iii_aerugo.exe`, cross-compiled with MinGW-w64, SDL3
built in). Copy the executable into the game's folder, the one with `smt3hd_Data`, and start it there;
`--install "/path/to/smt3hd"` copies it for you. From anywhere else, start it with `--game "/path/to/smt3hd"`.
Settings and saved games are kept in `~/.config/aerugo-smt3` (Linux) or `%APPDATA%\aerugo-smt3` (Windows).

Besides the requirements above, the Windows build needs the MinGW-w64 cross compiler and CMake
(Arch: `pacman -S mingw-w64-gcc cmake`; Debian/Ubuntu: `apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 cmake`).
Without SDL3 installed, the Linux build compiles SDL3 into the executable too (CMake and the X11/Wayland/audio headers).

## Licences of dependencies

Every dependency of the runtime is under a permissive licence (MIT, Apache-2.0, BSD, Zlib); `cargo deny` checks
this. Where no such decoder exists for a format the game uses, Aerugo has its own.

## Legal

Aerugo is an independent project, not affiliated with or endorsed by ATLUS or SEGA. *Shin Megami Tensei* is a
trademark of ATLUS. The code is MIT-licensed (see [LICENSE](LICENSE)); the game's data is not part of this
repository and is not covered by that license.
