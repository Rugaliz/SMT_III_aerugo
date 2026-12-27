//! Tests against the user's game installation. They skip themselves when `AERUGO_GAME_DIR` is not set.

use std::path::PathBuf;
use std::rc::Rc;

use aerugo_scene::model::{Model, ModelInstance};
use aerugo_unity::archive::Archive;

fn area(field: &str, area: &str) -> Option<ModelInstance> {
    let game = PathBuf::from(std::env::var_os("AERUGO_GAME_DIR")?);
    let ar =
        Archive::open(&game.join("smt3hd_Data/StreamingAssets/PC").join(field)).expect("the field's file");
    let path = format!("Assets/AssetBundle/AssetData/field/f/{field}/{field}_{area}.prefab");
    Some(ModelInstance::new(Rc::new(Model::load(&ar, &path, &mut |_| None).expect("the area's model"))))
}

/// How many objects differ between two poses (by more than rounding).
fn moved(a: &ModelInstance, b: &ModelInstance) -> usize {
    let far = |a: &[f32], b: &[f32]| a.iter().zip(b).any(|(a, b)| (a - b).abs() > 1e-3);
    let differs = |i: usize| {
        let ((p, r, s), (q, u, t)) = (a.locals[i], b.locals[i]);
        // A rotation and its opposite are the same.
        let turned = far(&r, &u) && far(&r, &u.map(|v| -v));
        far(&p, &q) || turned || far(&s, &t) || a.node_active[i] != b.node_active[i]
    };
    (0..a.locals.len()).filter(|&i| differs(i)).count()
}

/// Material values that differ.
fn changed(a: &ModelInstance, b: &ModelInstance) -> usize {
    let power = |m: &ModelInstance| -> Vec<f32> {
        m.materials.iter().map(|m| m.float("_BlendPower").unwrap_or(0.0)).collect()
    };
    power(a).iter().zip(power(b)).filter(|(a, b)| (*a - b).abs() > 1e-3).count()
}

#[test]
fn parts_of_the_scenery_move_and_go_back() {
    let run = |m: &mut ModelInstance, part: &str, state: &str, speed: f32, seconds: f32| {
        m.animators[0].1.run_part(part, state, speed, false);
        m.advance(seconds);
    };
    for (field, n, part) in [
        ("f031", "003", "md_hoji_01"),
        ("f034", "006", "md_hoji_02"),
        ("f035", "009", "md_hoji_01"),
        ("f039", "001", "md_hoji_02"),
    ] {
        let (Some(mut running), Some(mut idle)) = (area(field, n), area(field, n)) else {
            eprintln!("AERUGO_GAME_DIR not set, skipping");
            return;
        };
        let state = format!("{field}_{n}_{part}");
        running.advance(0.0);
        run(&mut running, part, &state, 1.0, 0.25);
        idle.advance(0.0);
        idle.advance(0.25);
        assert!(moved(&running, &idle) > 0, "{state} moves nothing");
        if field == "f035" {
            assert!(changed(&running, &idle) > 0, "{state} changes no material");
        }
        run(&mut running, part, &state, 0.0, 0.0);
        // (Materials' own curves go on.)
        running.advance(0.1);
        idle.advance(0.1);
        assert_eq!((moved(&running, &idle), changed(&running, &idle)), (0, 0), "{state} does not go back");
    }
}
