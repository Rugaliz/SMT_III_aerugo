# Roadmap

## Milestone 1: foundations (in progress)

- [x] SDL3 window, keyboard and gamepad input, audio output stream
- [x] Vulkan 1.3 renderer: swapchain at any size, uncapped present modes, textured sprites
- [x] Fixed 30 Hz simulation clock with interpolation factor
- [x] Unity asset bundle reader (LZ4 bundles, serialized files, type trees, textures)
- [x] The game's random number generator
- [ ] Automatic detection of the Steam installation
- [x] Process scheduler that runs the game's systems each tick
- [x] Sequence director and boot into the title
- [x] UI object trees from the game's layouts, 16:9 canvas, image drawing, full-screen fade
- [x] Opening: warning screen (Japanese), Atlus logo
- [x] Keyboard and gamepad buttons to the game's pad (skipping logos and movies); mouse to do
- [x] Sound banks decode (all 12,552 samples of the installation)
- [x] Audio output: mixer with the original's four groups, SDL3 stream
- [x] Sound id tables (numbers and names to sounds)
- [ ] The game's sound manager: channels, music fades and cross-fades
- [x] Movies: ASF container (all 37 movies demux)
- [x] Movies: WMA v2 audio decoder of our own
- [x] Movies: WMV3 (VC-1) video decoder of our own (every frame of all 37 movies checked)
- [x] Movie player: background decoding, sound through the movie group, frames converted on the GPU
- [x] Title: opening movies, press-start movie and the loop back to the logos
- [x] Title name over the movies, "press start" animation
- [x] Text: message tables, font assets, distance-field text shader, the text component's layout (plain text,
      word wrapping, alignment, margins)
- [x] UI layout groups (vertical/horizontal, layout elements, content size fitters), canvas group alpha
- [x] Text material tags (`<material="...">`) with materials from the player's resources
- [x] Main menu: entrance animation, entries by mode and installed content, cursor, help text, cancel back to
      "press start", confirm fade
- [x] NEW GAME: difficulty select (mode select) with its confirmation, cancel back to the title, and the
      transition into the opening (which holds: events are not ported)
- [x] Animator state machines (integer parameters, transitions, write defaults)
- [x] Load game: the save file, the list of saves, going on in the field at the terminal
- [x] Exit, license information, localization credits
- [x] Settings: six tabs, key bindings, kept between runs
- [x] Downloadable contents: the store, messages about new contents
- [x] Continue: the suspended game
- [ ] Pointer input, button guide
- [x] Sliced (nine-slice) images
- [x] Per-language textures on interface images
- [ ] Per-controller textures and button icons
- [x] Event flags and script variables
- [ ] New game state (game data, configuration), music
- [x] Event loading: the event's script and text tables
- [x] Script interpreter and script processes (event script commands: messages, waits, fades, sub-procedures,
      flags; the rest skipped for now)
- [x] Message windows: message scripts, control codes, character-by-character reveal, page turning, window
      open/close fades, the OK marker
- [x] Message line breaking and the text's width and offset in the window
- [x] Image and text widths in automatic layouts (the speaker name box); text heights to do
- [x] Choice windows: answers, cursor, slide-in, the chosen answer back to the script
- [x] Name entry (western languages): letter panels, full name and nickname, the question; names in messages
- [x] Nested canvases, scale and text color animation, truncated texts
- [x] Sound in the game: music with crossfades, sound effects, event voices
- [x] The opening event to its end, with its 3D scene: field and characters (skinned meshes, animation, cross-fades),
      camera paths, scene lights, fog and toon shading, depth of field, bloom, screen blur and distortion, the sky
      filter, picture flashes
- [x] Interface images' glow materials (additive and brightened)
- [x] Entering the field after the opening: doors, area scripts, sky tables (lights, fog, filter), place titles, the
      train announcement and the arrival at the station
- [x] The field: walking, collision, the follow camera
- [x] The field: areas that start scripts, doors to other fields, the prompt, other characters
- [x] The event at Yoyogi Park: placed lights, faces and lip movement, motion sounds
- [x] Characters' shadows
- [x] The town's overview, its places' pictures, things to examine on the ground
- [x] The hospital: people, fixed cameras, opening doors, the lift, the events up to the roof and its movie
- [x] Pre-animated scenes: their stage, posed characters, cameras, lights, fog, sky, sounds, fades, screen filter, distortion and blur
- [x] Effects of pre-animated scenes: lightning spheres; particle effects of events: smoke and spiralling gas
- [x] The awakening events into the changed hospital; magatama owned and worn (their stats and skills are not yet)
- [ ] Other effects (particles, billboards, models and the other procedural kinds), their screen blurs, the full screen blur of movies
- [x] Field panels: the place's name and the moon, its phases moving with the player's steps
- [ ] The field: people to talk to marked on the ground, map, people's shadows
- [x] Sky filter: its three modes, blending between filters, breathing, event alpha changes
- [ ] Scene: final dithering, other events' looks
- [ ] Other variables in messages, button guides, the mouse, the other languages' name entry screens
- [ ] Text colour tags, fallback fonts, line-breaking rules for Japanese, Chinese and Korean
- [x] The UI brightness/contrast material the original applies to its screens

## Later milestones

- Menus
- Audio: the game's sound banks, music and voices
- The field
- Events: the rest of the script commands
- Battle, demons and fusion
