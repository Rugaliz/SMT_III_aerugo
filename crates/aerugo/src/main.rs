//! Aerugo: an engine reimplementation of Shin Megami Tensei III: Nocturne HD Remaster.
//!
//! Usage:
//!   aerugo [--game <install dir>] [--vsync] [--msaa 1|2|4|8] [--anisotropy 1..16]
//!          [--lang ja|en|fr|it|de|es|zh|ko]
//!          [view-texture <bundle> <asset path substring>] [play-sound <bundle>]
//!
//! Without `--game` (or `AERUGO_GAME_DIR`) the game is looked for in the current folder, then in the program's. `AERUGO_CAPTURE=<tick>:<file.ppm>[,...]` saves
//! the frame shown at each listed game tick as a PPM image. `AERUGO_KEYS=<tick>:<key>[,...]` presses a key (SDL
//! scancode name, e.g. `Space`) for that one tick. `AERUGO_EXIT=<tick>` quits once that game tick is reached. `AERUGO_SPEED=<n>` runs the game `n` times as fast.
//! `AERUGO_DRIVE=1`: another program plays (see `drive`).

mod assets;
mod battle_view;
mod camp_view;
mod cathedral_view;
mod config_view;
mod credits_view;
mod drive;
mod field_view;
mod fixed_texts;
mod game;
mod game_sound;
mod guide_view;
mod input;
mod level_view;
mod load_view;
mod magatama_view;
mod map_view;
mod messages;
mod movie;
mod name_view;
mod place_view;
mod player_files;
mod puzzle_view;
mod saves_file;
mod scene_view;
mod settings_file;
mod sound;
mod sums_view;
mod talk_view;
mod terminal_view;
mod text_render;
mod title_view;
mod ui_render;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use aerugo_audio::Group;
use aerugo_gfx::{DrawItem, Gfx, Quality, Sprite, TextureId};
use aerugo_platform::{Platform, PlatformEvent, ScreenMode};
use aerugo_sim::input::CONFIG_LEN;
use aerugo_sim::save::SaveFile;
use aerugo_sim::settings::{ANTIALIASING, BRIGHTNESS, CONTRAST, RENDER_SIZE, SHADOWS};
use aerugo_sim::{FixedTimestep, GAME_TICK_HZ, Kernel, config, settings};
use aerugo_ui::material::{BRIGHTNESS_LEVELS, CONTRAST_LEVELS};
use anyhow::{Context, Result, bail};
use sdl3::keyboard::Scancode;

use crate::assets::Assets;
use crate::game::{Game, Language};
use crate::movie::MoviePlayer;
use crate::scene_view::Look;
use crate::text_render::TextRenderer;
use crate::title_view::TitleScreens;
use crate::ui_render::{UiRenderer, canvas_area};

/// The quality of the 3D scene, unless other numbers are given.
const DEFAULT_QUALITY: Quality = Quality { msaa: 4, anisotropy: 16 };

#[derive(Debug)]
struct Args {
    game: Option<PathBuf>,
    vsync: bool,
    quality: Quality,
    language: Language,
    /// The file of saved games.
    save: Option<PathBuf>,
    /// A file of saved games to take into the port's own.
    import: Option<PathBuf>,
    view_texture: Option<(String, String)>,
    play_sound: Option<String>,
}

fn parse_args() -> Result<Args> {
    let mut a = Args {
        game: std::env::var_os("AERUGO_GAME_DIR").map(PathBuf::from),
        vsync: false,
        quality: DEFAULT_QUALITY,
        language: Language::English,
        save: std::env::var_os("AERUGO_SAVE").map(PathBuf::from),
        import: None,
        view_texture: None,
        play_sound: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--game" => a.game = Some(it.next().context("--game needs a path")?.into()),
            "--vsync" => a.vsync = true,
            "--msaa" => {
                let n = it.next().context("--msaa needs a number of samples")?;
                a.quality.msaa = n.parse().with_context(|| format!("--msaa {n:?} is not a number"))?;
            }
            "--anisotropy" => {
                let n = it.next().context("--anisotropy needs a number")?;
                a.quality.anisotropy =
                    n.parse().with_context(|| format!("--anisotropy {n:?} is not a number"))?;
            }
            "--save" => a.save = Some(it.next().context("--save needs a file")?.into()),
            "--import-saves" => a.import = Some(it.next().context("--import-saves needs a file")?.into()),
            "--lang" => {
                let l = it.next().context("--lang needs a language code")?;
                a.language = Language::parse(&l).with_context(|| format!("unknown language {l:?}"))?;
            }
            "play-sound" => a.play_sound = Some(it.next().context("play-sound <bundle>")?),
            "view-texture" => {
                let b = it.next().context("view-texture <bundle> <name>")?;
                let n = it.next().context("view-texture <bundle> <name>")?;
                a.view_texture = Some((b, n));
            }
            _ => bail!("unknown argument {arg}"),
        }
    }
    Ok(a)
}

/// Where the game's data is in its folder.
const GAME_DATA: &str = "smt3hd_Data/StreamingAssets/PC";

/// The folder this program is in.
fn program_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// Port design: without `--game`, the game is looked for in the folder the program is started from, then in
/// the one it is in. The first that holds the game's data.
fn find_game(places: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    places.into_iter().find(|dir| dir.join(GAME_DATA).is_dir())
}

/// Developer viewer: one texture, centered with its aspect ratio kept.
#[derive(Debug)]
struct TextureView {
    tex: TextureId,
}

impl TextureView {
    fn sprites(&self, gfx: &Gfx) -> Vec<Sprite> {
        let (tw, th) = gfx.texture_size(self.tex);
        let (sw, sh) = gfx.extent();
        let scale = (sw as f32 / tw as f32).min(sh as f32 / th as f32);
        let (w, h) = (tw as f32 * scale / sw as f32, th as f32 * scale / sh as f32);
        // Unity stores texture rows bottom-up.
        vec![Sprite::rect(self.tex, [-w, -h, w, h], [0.0, 1.0, 1.0, 0.0], [1.0; 4])]
    }
}

/// Frames to save: (game tick, output path), in tick order.
fn capture_requests() -> Result<Vec<(u32, PathBuf)>> {
    let Ok(spec) = std::env::var("AERUGO_CAPTURE") else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for item in spec.split(',').filter(|s| !s.is_empty()) {
        let (tick, path) = item.split_once(':').with_context(|| format!("AERUGO_CAPTURE item {item:?}"))?;
        out.push((tick.parse().with_context(|| format!("tick in {item:?}"))?, PathBuf::from(path)));
    }
    out.sort_by_key(|(t, _)| *t);
    Ok(out)
}

/// Scripted key presses: (game tick, key), in tick order.
fn key_script() -> Result<Vec<(u32, Scancode)>> {
    let Ok(spec) = std::env::var("AERUGO_KEYS") else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for item in spec.split(',').filter(|s| !s.is_empty()) {
        let (tick, key) = item.split_once(':').with_context(|| format!("AERUGO_KEYS item {item:?}"))?;
        let sc = Scancode::from_name(key).with_context(|| format!("unknown key {key:?}"))?;
        out.push((tick.parse().with_context(|| format!("tick in {item:?}"))?, sc));
    }
    out.sort_by_key(|(t, _)| *t);
    Ok(out)
}

fn write_ppm(path: &std::path::Path, c: &aerugo_gfx::Capture) -> Result<()> {
    let mut data = format!("P6\n{} {}\n255\n", c.width, c.height).into_bytes();
    for px in c.rgba.chunks_exact(4) {
        data.extend_from_slice(&px[..3]);
    }
    std::fs::write(path, data).with_context(|| format!("write {}", path.display()))
}

/// Ticks a procedure started by itself is given to begin.
const LONE_SCRIPT: u32 = 240;

/// Port design: the game's page in the store's own program. (The original shows it over the game.)
const STORE: &str = "steam://store/1413480";
/// Port design: how large the scene is drawn for the window, by its setting. (The original draws it 640x360,
/// 1280x720 or 1920x1080 large whatever the window's size.)
const RENDER_SCALES: [f32; 3] = [1.0 / 3.0, 2.0 / 3.0, 1.0];
/// Settings that are on or off are on at this value.
const SETTING_ON: i32 = 0;

/// The settings that have taken effect.
#[derive(Debug, Default)]
struct Applied {
    volumes: Option<[f32; 4]>,
    graphics: Option<(u32, f32)>,
    display_changes: u32,
}

impl Applied {
    fn update(
        &mut self,
        game: &mut Game,
        platform: &mut Platform,
        gfx: &mut Gfx,
        sound: &sound::Sound,
        args: &Args,
    ) -> Result<()> {
        game.sounds.set_english(game.settings.get(settings::AUDIO, settings::VOICE_LANGUAGE) != 0);
        let set = &game.settings;
        let volumes = VOLUMES.map(|(at, _)| set.volume(at));
        if self.volumes != Some(volumes) {
            self.volumes = Some(volumes);
            let mut mixer = sound.mixer.lock();
            for ((_, group), v) in VOLUMES.into_iter().zip(volumes) {
                mixer.set_group_gain(group, v);
            }
        }
        let msaa = if set.graphics[ANTIALIASING] == SETTING_ON { args.quality.msaa } else { 1 };
        let scale = usize::try_from(set.graphics[RENDER_SIZE]).ok().and_then(|i| RENDER_SCALES.get(i));
        let graphics = (msaa, scale.copied().unwrap_or(1.0));
        if self.graphics != Some(graphics) {
            self.graphics = Some(graphics);
            gfx.set_scene(graphics.0, graphics.1)?;
        }
        if self.display_changes != set.display_changes {
            self.display_changes = set.display_changes;
            let d = set.display;
            let at = |v: i32| usize::try_from(v).unwrap_or(0);
            let sizes = game.displays.get(at(d[settings::MONITOR])).or(game.displays.first());
            let size = sizes.and_then(|s| s.get(at(d[settings::RESOLUTION])));
            let mode = match d[settings::SCREEN_MODE] {
                settings::MODE_FULLSCREEN => ScreenMode::Fullscreen,
                settings::MODE_BORDERLESS => ScreenMode::Borderless,
                _ => ScreenMode::Window,
            };
            if let Some(&size) = size {
                platform.set_display(at(d[settings::MONITOR]), size, mode);
            }
            gfx.set_vsync(args.vsync || d[settings::VSYNC] == SETTING_ON);
        }
        Ok(())
    }
}

/// The volume settings and what they change.
const VOLUMES: [(usize, Group); 4] = [
    (settings::MUSIC_VOLUME, Group::Bgm),
    (settings::EFFECT_VOLUME, Group::Se),
    (settings::VOICE_VOLUME, Group::Voice),
    (settings::MOVIE_VOLUME, Group::Movie),
];

/// Port design: the display settings of a first start are the window's.
fn first_display(game: &mut Game, platform: &Platform, vsync: bool) {
    let window = platform.window.size();
    let sizes = game.displays.first().map_or(&[][..], Vec::as_slice);
    let size = config::nearest_size(sizes, (window.0 as i32, window.1 as i32));
    let values = &mut game.settings.now[settings::DISPLAY];
    values[settings::RESOLUTION] = size;
    values[settings::SCREEN_MODE] = settings::MODE_WINDOW;
    values[settings::VSYNC] = i32::from(!vsync);
    game.settings.keep();
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args = parse_args()?;
    let game_dir = match args.game.clone() {
        Some(dir) => dir,
        None => find_game([std::env::current_dir().ok(), program_dir()].into_iter().flatten()).context(
            "game not found: put this program in the game's folder (the one with smt3hd_Data), \
             or pass --game <dir>",
        )?,
    };
    log::info!("game folder: {}", game_dir.display());
    let mut platform = Platform::new("Aerugo: Shin Megami Tensei III", 1280, 720)?;
    let mut gfx = Gfx::new(&platform.window, args.vsync, args.quality)?;
    log::info!("Vulkan device: {}", gfx.device_name);

    let mut view = None;
    if let Some((bundle, needle)) = &args.view_texture {
        let game = &game_dir;
        let path = game.join(GAME_DATA).join(bundle);
        let ar = aerugo_unity::Archive::open(&path)?;
        let hit = ar
            .find(needle)
            .into_iter()
            .find(|(_, r)| ar.texture2d(*r).is_ok())
            .with_context(|| format!("no texture matching {needle:?} in {bundle}"))?
            .clone();
        let tex = ar.texture2d(hit.1)?;
        log::info!("{}: {}x{} {:?} mips={}", hit.0, tex.width, tex.height, tex.format, tex.mip_count);
        view = Some(TextureView { tex: gfx.upload_texture(&tex)? });
    }

    let assets = Rc::new(RefCell::new(Assets::new(&game_dir)));
    let sound = sound::Sound::new(&game_dir, aerugo_platform::AUDIO_RATE)?;
    let out = sound.mixer.clone();
    if !platform.set_audio_source(Box::new(move |buf| out.fill(buf))) {
        log::warn!("no audio output");
    }
    if let Some(bundle) = &args.play_sound {
        let clip = sound.first_clip(&mut assets.borrow_mut(), bundle)?;
        let p = &clip.pcm;
        log::info!(
            "{bundle}: {} frames at {} Hz, {} channels, loop {:?}",
            p.frames(),
            p.rate,
            p.channels,
            clip.loop_points
        );
        // Sounds with stored loop points loop between them; others play once.
        let play =
            aerugo_audio::Play { group: aerugo_audio::Group::Bgm, volume: 1.0, looping: clip.loop_points };
        sound.mixer.lock().play(clip.pcm, play);
    }
    let text_renderer = Rc::new(RefCell::new(TextRenderer::default()));
    let mut ui_renderer = UiRenderer::new(assets.clone(), text_renderer.clone());
    let movies = MoviePlayer::new(assets.clone(), sound.mixer.clone());
    let layouts = input::load_layouts(&game_dir).unwrap_or_else(|e| {
        log::error!("keyboard layouts: {e:#}");
        Vec::new()
    });
    let layout = input::choose_layout(&layouts);
    log::info!("keyboard layout table: {}", layout.map_or("none", |l| l.name.as_str()));
    let keys = input::KeyFrame::new(layout);
    let key_names = layout.map(|l| l.labels.clone()).unwrap_or_default();
    let game_sound = game_sound::GameSound::new(&game_dir, assets.clone(), sound.mixer.clone())?;
    let mut game = Game::new(
        assets.clone(),
        TitleScreens::new(assets, args.language as usize),
        movies,
        args.language,
        keys,
        text_renderer,
        game_sound,
    );
    game.screens.key_names = key_names;
    game.displays = platform.displays();
    game.settings_path = settings_file::path();
    let mut applied = Applied::default();
    match game.settings_path.as_deref().and_then(settings_file::load) {
        Some(kept) => {
            game.settings.restore(kept.values);
            game.contents_seen = kept.contents;
        }
        None => {
            first_display(&mut game, &platform, args.vsync);
            applied.display_changes = game.settings.display_changes;
        }
    }
    game.saves_path = saves_file::path(game.settings_path.as_deref());
    if let (Some(from), Some(own)) = (&args.import, &game.saves_path) {
        let (taken, left) = saves_file::import(from, own)?;
        log::info!("{taken} saved games taken from {} ({left} found no free place)", from.display());
    }
    if let Some(path) = &game.saves_path {
        match saves_file::load(path) {
            Ok(saves) => (game.saves, game.suspended_own) = (saves.map(Rc::new), true),
            Err(e) => log::error!("saved games: {e:#}"),
        }
    }
    // A file asked for is only read.
    if let Some(path) = &args.save {
        let file = std::fs::read(path).with_context(|| path.display().to_string())?;
        let file = SaveFile::open(&file).with_context(|| path.display().to_string())?;
        (game.saves, game.suspended_own) = (Some(Rc::new(file)), false);
    }
    let mut kernel: Kernel<Game> = Kernel::new();
    if view.is_none() {
        game.boot(&mut kernel);
    }
    let mut captures = capture_requests()?;
    let mut scripted_keys = key_script()?;
    let unattended = !scripted_keys.is_empty() || std::env::var_os("AERUGO_DRIVE").is_some();
    let exit_tick: Option<u32> = match std::env::var("AERUGO_EXIT") {
        Ok(v) => Some(v.parse().with_context(|| format!("AERUGO_EXIT {v:?}"))?),
        Err(_) => None,
    };
    let lone_script = std::env::var("AERUGO_SCRIPT").is_ok();
    let mut capture_path: Option<PathBuf> = None;
    let mut clock = FixedTimestep::new();
    clock.speed = std::env::var("AERUGO_SPEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut drive = drive::Drive::asked();
    let started = Instant::now();
    let mut last_frame = started;
    let (mut frames, mut fps_t) = (0u32, Instant::now());
    'main: loop {
        if exit_tick.is_some_and(|t| kernel.frame_count() >= t)
            && capture_path.is_none()
            && captures.is_empty()
        {
            log::info!("at the end: {}", game.standing());
            break 'main;
        }
        // Development: a procedure started by itself is over once the player walks about.
        if lone_script && game.script_tried_for(kernel.frame_count()) > LONE_SCRIPT && game.field_in_control()
        {
            log::info!("the script is over at tick {}: {}", kernel.frame_count(), game.standing());
            break 'main;
        }
        for e in platform.poll() {
            match e {
                PlatformEvent::Quit => break 'main,
                PlatformEvent::Resized(w, h) => gfx.resize(w, h),
                PlatformEvent::Key(Scancode::F11) => platform.toggle_fullscreen(),
                PlatformEvent::Key(Scancode::Escape) if view.is_some() => break 'main,
                PlatformEvent::Key(_) => {}
            }
        }
        applied.update(&mut game, &mut platform, &mut gfx, &sound, &args)?;
        game.movies.update();
        let now = Instant::now();
        let mut frame_dt = now.duration_since(last_frame).as_secs_f32();
        last_frame = now;
        let mut steps = clock.advance();
        if let Some(d) = &mut drive {
            match d.next(|| format!("{} {}", kernel.frame_count(), game.place_line())) {
                Some(ticks) => {
                    (steps.ticks, steps.alpha) = (ticks, 1.0);
                    frame_dt = ticks as f32 / GAME_TICK_HZ as f32;
                }
                None => break 'main,
            }
            captures.extend(d.shots.drain(..).map(|p| (0, p)));
            if let Some(s) = d.spells.take() {
                game.global.spells = s;
            }
            if std::mem::take(&mut d.heals) {
                aerugo_sim::script_params::heal_party(&mut game.global);
                aerugo_sim::battle::aid(&mut kernel.scheduler, std::mem::take(&mut d.weakens));
            }
        }
        for _ in 0..steps.ticks {
            let (mut pressed_keys, _pressed_buttons) = platform.input.latch();
            let mut held = platform.input.keys.clone();
            while scripted_keys.first().is_some_and(|(t, _)| *t <= kernel.frame_count()) {
                let (_, sc) = scripted_keys.remove(0);
                log::info!("tick {}: scripted key {sc:?}", kernel.frame_count());
                held.insert(sc);
                pressed_keys.insert(sc);
            }
            if let Some(d) = &mut drive {
                d.keys(&mut held, &mut pressed_keys);
            }
            game.keys.set(&held, &pressed_keys);
            game.keyboard.config.copy_from_slice(&game.settings.kept[settings::KEYBOARD][..CONFIG_LEN]);
            game.keyboard.update(&game.keys, 1.0 / GAME_TICK_HZ as f32);
            game.pad.update(input::gamepad_bits(&platform.input.buttons, &platform.input.axes));
            game.pad.update_sticks(input::sticks(&platform.input.axes));
            kernel.tick(&mut game);
            if game.exit_requested {
                break 'main;
            }
            if std::mem::take(&mut game.store_requested) {
                // Scripted runs leave the player's desktop alone.
                if unattended {
                    log::info!("store: {STORE}");
                } else if let Err(e) = platform.open_url(STORE) {
                    log::error!("store: {e:#}");
                }
            }
        }
        // Animations run in real time, between and across ticks.
        game.screens.ui.advance_animators(frame_dt);
        game.screens.ui.advance_clips(frame_dt);
        game.scene_screen.advance(frame_dt);
        if captures.is_empty() && capture_path.is_none() && drive.as_mut().is_some_and(|d| !d.draws()) {
            continue;
        }
        // Layout groups place their children from the current sizes and visibility, as the engine does before drawing.
        ui_renderer.measure_layout_texts(&mut game.screens.ui, game.language as usize);
        game.screens.ui.rebuild_layout();
        game.screens.place_lists();
        // The scene is hidden behind the name entry screen.
        let levels = |preview| [BRIGHTNESS, CONTRAST].map(|at| game.settings.level(at, preview));
        ui_renderer.levels = [levels(false), levels(true)];
        let look = Look {
            brightness: BRIGHTNESS_LEVELS[levels(false)[0]],
            contrast: CONTRAST_LEVELS[levels(false)[1]],
            shadows: game.settings.graphics[SHADOWS] == SETTING_ON,
            time: started.elapsed().as_secs_f32(),
        };
        let mut scene = if view.is_some() || game.name_entry.running() {
            None
        } else {
            game.scene_screen.frame(&mut gfx, &game.scene, steps.alpha, steps.ticks > 0, look)
        };
        // The image an encounter holds takes in the fade's colour (alpha 0x80 is full).
        if let Some(h) = scene.as_mut().and_then(|s| s.hold_filter.as_mut()) {
            let [r, g, b, a] = game.fade.layer();
            h.fade = [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, f32::from(a) / 128.0];
        }
        let items: Vec<DrawItem> = match &view {
            Some(v) => v.sprites(&gfx).into_iter().map(DrawItem::Sprite).collect(),
            None => {
                // The movie is drawn under the whole UI, over the canvas area.
                let a = canvas_area(gfx.extent(), game.screens.ui.canvas);
                let area = [
                    a[0] * 2.0 - 1.0,
                    a[1] * 2.0 - 1.0,
                    (a[0] + a[2]) * 2.0 - 1.0,
                    (a[1] + a[3]) * 2.0 - 1.0,
                ];
                let mut items: Vec<DrawItem> =
                    game.movies.sprite(&mut gfx, area)?.into_iter().map(DrawItem::Sprite).collect();
                let lang = game.language as usize;
                items.extend(ui_renderer.items(&mut gfx, &game.screens.ui, game.fade.layer(), lang)?);
                items
            }
        };
        if capture_path.is_none() && captures.first().is_some_and(|(t, _)| kernel.frame_count() >= *t) {
            capture_path = Some(captures.remove(0).1);
            gfx.capture_next_frame();
        }
        gfx.render([0.0, 0.0, 0.0, 1.0], scene.as_ref(), &items)?;
        if let Some(c) = gfx.take_capture() {
            let path = capture_path.take().expect("a capture was requested");
            write_ppm(&path, &c)?;
            log::info!("saved tick {} to {}", kernel.frame_count(), path.display());
        }

        frames += 1;
        let el = fps_t.elapsed();
        if el.as_secs_f32() >= 1.0 {
            let (w, h) = gfx.extent();
            log::info!(
                "{:.0} fps, {}x{} ({:.3}:1), tick {}, present {:?}",
                frames as f32 / el.as_secs_f32(),
                w,
                h,
                w as f32 / h as f32,
                kernel.frame_count(),
                gfx.present_mode
            );
            frames = 0;
            fps_t = Instant::now();
        }
    }
    Ok(())
}
