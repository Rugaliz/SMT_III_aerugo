//! Tests against the user's game installation. They skip themselves when `AERUGO_GAME_DIR` is not set.

use std::collections::HashSet;
use std::path::PathBuf;

use aerugo_sim::Rng;
use aerugo_sim::effects::{Effect, EffectMesh};
use aerugo_sim::particles::SpriteBatch;
use aerugo_unity::{Archive, ReadOpts};

/// The bytes of text asset `path` in bundle `bundle`.
fn text_asset(bundle: &str, path: &str) -> Option<Vec<u8>> {
    let game = PathBuf::from(std::env::var_os("AERUGO_GAME_DIR")?);
    let ar = Archive::open(&game.join("smt3hd_Data/StreamingAssets/PC").join(bundle)).expect("open bundle");
    let want = format!("assets/assetbundle/assetdata/{path}").to_lowercase();
    let (_, r) = ar.container.iter().find(|(p, _)| p.to_lowercase() == want).expect("file in bundle");
    let opts = ReadOpts { max_array: 0, max_bytes: 0, max_string: usize::MAX };
    let (_, v, raw) = ar.read(*r, opts).expect("read text asset");
    let off = v["m_Script"]["$off"].as_u64().unwrap() as usize;
    let len = v["m_Script"]["$bytes"].as_u64().unwrap() as usize;
    Some(raw[off..off + len].to_vec())
}

#[test]
fn demon_appearance_effect_draws_all_its_parts() {
    let Some(d) = text_asset("f_bin", "dds3data/fld/f/bin/DEVILGEN.BED.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let (mut rng, mut order, mut unported) = (Rng::seeded(1), Rng::seeded(2), HashSet::new());
    let mut e =
        Effect::new("DEVILGEN", &d, 0, ([0.0; 3], [0.0, 0.0, 0.0, 1.0]), 0.0, &mut rng, &mut unported);
    assert!(unported.is_empty(), "{unported:?}");
    let (mut materials, mut pictures, mut bolt) = (HashSet::new(), HashSet::new(), false);
    for _ in 0..40 {
        let (mut out, mut sprites): (Vec<EffectMesh>, Vec<SpriteBatch>) = (Vec::new(), Vec::new());
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut out, &mut sprites);
        materials.extend(out.iter().map(|m| m.material));
        pictures.extend(sprites.iter().filter(|b| !b.sprites.is_empty()).map(|b| b.picture));
        for m in &out {
            assert_eq!(m.positions.len(), m.colors.len());
            assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
            // A bolt: 20 steps of two rows of five points.
            bolt |= m.positions.len() == 200 && m.indices.len() == 39 * 24;
        }
    }
    // Rings and pipes in subtractive (3) and additive (2) blending, the bolt, and smoke (picture 0) and sparks (7).
    assert!(materials.contains(&3) && materials.contains(&2), "{materials:?}");
    assert!(bolt);
    assert_eq!(pictures, HashSet::from([0, 7]));
}
