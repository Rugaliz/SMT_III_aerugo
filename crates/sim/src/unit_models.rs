//! Which model a numbered unit has.

/// Kinds of units shown with the models of demons and the like.
const DEMON_KINDS: [i32; 2] = [1, 6];
/// Kind of the other units.
const EXTRA_KIND: i32 = 3;
/// Kind of the units that belong to fields: number, bundle, folder below the characters', and prefab.
const FIELD_KIND: i32 = 2;
const FIELD_UNITS: [(i32, &str, &str, &str); 2] =
    [(1, "f034", "f/hands", "hands"), (20, "fldplayer", "e/hole", "hole")];
/// Number of demons, by kind of model.
const DEMONS: [i32; 2] = [368, 352];

/// Units whose model is not numbered like they are (or unnumbered).
#[rustfmt::skip]
const OTHERS: [(i32, &str); 121] = [
    (162, "0x00"), (163, "0x00"), (164, "0x00"), (165, "0x00"), (166, "0x00"), (169, "0x10a"), (170, "0x10b"), (171, "0x10c"), (172, "0x10d"), (179, "0x00"), (180, "0x00"), (181, "0x00"), (182, "0x00"), (183, "0x00"), (184, "0x00"), (185, "0x00"), (186, "0x00"), (187, "0x00"), (188, "0x00"), (189, "0x00"), (190, "0x00"), (191, "0xc0d"), (192, "0xc0r"), (194, "0x157"), (199, "0x15d"), (200, "0x15e"), (224, "0x00"), (225, "0x00"), (226, "0x00"), (227, "0x00"), (228, "0x00"), (229, "0x00"), (230, "0x00"), (231, "0x00"), (232, "0x00"), (233, "0x00"), (234, "0x00"), (235, "0x00"), (236, "0x00"), (237, "0x00"), (238, "0x00"), (239, "0x00"), (240, "0x00"), (241, "0x00"), (242, "0x00"), (243, "0x00"), (244, "0x00"), (245, "0x00"), (246, "0x00"), (247, "0x00"), (248, "0x00"), (249, "0x00"), (250, "0x00"), (251, "0x00"), (252, "0x00"), (253, "0x00"), (254, "0x00"), (260, "0x76"), (261, "0x34"), (262, "0xa8"), (263, "0x47"), (265, "0x4e"), (273, "0x101"), (274, "0x69"), (275, "0x101"), (277, "0x11"), (284, "0x8b"), (285, "0x8c"), (286, "0x8d"), (298, "0x00"), (300, "0x52"), (301, "0x64"), (302, "0x16"), (303, "0xce"), (304, "0x30"), (305, "0x30"), (306, "0x30"), (307, "0x49"), (308, "0x49"), (309, "0x49"), (310, "0x39"), (311, "0x39"), (312, "0x48"), (313, "0x75"), (314, "0x3b"), (315, "0xa8"), (316, "0x56"), (317, "0x37"), (318, "0x89"), (319, "0x83"), (320, "0x15"), (323, "0x17"), (324, "0x1a"), (325, "0x1b"), (329, "0x02"), (333, "0x68"), (334, "0x6d"), (335, "0x6f"), (337, "0x16"), (339, "0xc0r"), (340, "0xc0r"), (341, "0xc0r"), (345, "0xc3"), (346, "0xc4"), (347, "0xc5"), (348, "0xc6"), (351, "0xc9"), (353, "0xcb"), (354, "0xcc"), (355, "0xcd"), (357, "0x157"), (358, "0xb0"), (359, "0x40"), (360, "0x41"), (361, "0x80"), (362, "0x00"), (363, "0x00"), (364, "0x00"), (365, "0x00"), (366, "0x00"), (367, "0x00")
];

/// Other units (kind 3): number, bundle, folder below the characters', and prefab.
#[rustfmt::skip]
const EXTRAS: [(i32, &str, &str, &str); 57] = [
    (4, "extra", "e/npc_tiaki", "npc_tiaki_field02"),
    (5, "extra", "f/npc_mane_field", "npc_mane_a"),
    (6, "extra", "f/npc_mane_field", "npc_mane_b"),
    (7, "extra", "f/npc_mane_field", "npc_mane_c"),
    (8, "extra", "e/npc_tiaki", "npc_tiaki_field01"),
    (9, "extra", "e/npc_extra01", "npc_extra01"),
    (10, "extra", "f/npc_mane_field", "npc_mane_d"),
    (11, "f037", "e/devil_0x16", "devil_0x16_f037"),
    (12, "extra", "f/npc_mane_field", "npc_mane_e"),
    (13, "extra", "f/npc_mane_field", "npc_mane_f"),
    (14, "extra", "f/npc_mane_field", "npc_mane_g"),
    (16, "extra", "e/npc_hutomimi", "npc_hutomimi_f025"),
    (17, "extra", "f/npc_mane_field", "npc_mane_h"),
    (18, "extra", "e/npc_hutomimi", "npc_hutomimi_f035"),
    (23, "e045", "e/npc_luci_old", "npc_luci_old_f015"),
    (24, "common", "e/npc_data", "npc_051"),
    (25, "common", "e/npc_data", "npc_052"),
    (26, "e044", "e/npc_data", "futomimi_f044"),
    (27, "e044", "e/npc_data", "sakahagi_f044"),
    (28, "extra", "e/player_tatoo", "amara_eve_p"),
    (29, "extrar", "e/raidou", "raidou_f015"),
    (30, "extram", "e/dante", "dante_d0"),
    (54, "e602", "e/npc_hijiri", "npc_hijiri_e602"),
    (60, "e602", "e/npc_hijiri", "npc_hijiri_e602"),
    (61, "e602", "e/player_first2", "player_first2_e602"),
    (62, "extra", "e/npc_isamu", "npc_isamu_fieldevent01"),
    (65, "e619", "e/npc_hijiri", "npc_hijiri_e619"),
    (69, "e623", "e/npc_hijiri", "npc_hijiri_e623"),
    (70, "e619", "e/mani", "mani_e619"),
    (72, "e615", "e/npc_hikawa", "npc_hikawa_e615"),
    (78, "e619", "e/player_tatoo", "player_tatoo_e619"),
    (80, "e618", "e/player_tatoo", "player_tatoo_e618"),
    (83, "e623", "e/mani", "mani_e623"),
    (85, "e604", "e/player_first", "player_first_e604"),
    (86, "e604", "e/npc_isamu", "npc_isamu_e604"),
    (98, "e601", "e/npc_yuuko", "npc_yuuko_e601"),
    (101, "e621", "e/player_tatoo", "player_tatoo_e621"),
    (102, "e621", "e/npc_tiaki", "npc_tiaki_e621"),
    (103, "e603", "e/player_first2", "player_first2_e603"),
    (104, "e603", "e/npc_tiaki", "npc_tiaki_e603"),
    (105, "e605", "e/npc_tiaki", "npc_tiaki_e605"),
    (115, "e629", "e/player_tatoo", "player_tatoo_e629"),
    (118, "e632", "e/npc_hijiri", "npc_hijiri_e632"),
    (119, "e632", "e/player_tatoo", "player_tatoo_e632"),
    (129, "dlc", "e/dante", "dante_d0"),
    (130, "f800", "e/npc_jakyo", "npc_jakyo"),
    (131, "f801", "e/npc_kaihuku", "npc_kaihuku_e801"),
    (132, "f802", "e/npc_mane", "npc_mane_e802"),
    (133, "f803", "e/npc_rag", "npc_rag_e803"),
    (134, "f803", "e/e803_chain", "f803_chain"),
    (135, "e804", "e/mani", "mani_e804"),
    (136, "e804", "e/mani_n", "mani_n_e804"),
    (137, "e805", "e/mani", "mani_e805"),
    (138, "e806", "e/mani_n", "mani_n_e806"),
    (139, "e710", "e/npc_luci_old", "npc_luci_old_e710"),
    (140, "e710", "e/e710_dontyou", "f710_dontyou"),
    (141, "e710", "e/e710_lightfilter", "f710_lightfilter"),
];

/// A unit's model: bundle, folder and prefab.
pub fn unit_model(kind: i32, number: i32) -> Option<(String, String, String)> {
    if kind == EXTRA_KIND || kind == FIELD_KIND {
        let list: &[_] = if kind == FIELD_KIND { &FIELD_UNITS } else { &EXTRAS };
        let e = list.iter().find(|e| e.0 == number)?;
        return Some((e.1.into(), format!("charactor/{}", e.2), e.3.into()));
    }
    let kind = DEMON_KINDS.iter().position(|&k| k == kind)?;
    if !(0..DEMONS[kind]).contains(&number) {
        return None;
    }
    let other = OTHERS.iter().find(|o| o.0 == number).map(|o| o.1.to_string());
    let name = other.unwrap_or_else(|| format!("0x{number:02x}"));
    let prefab = format!("devil_{name}");
    Some((format!("dvl{name}"), format!("charactor/b/{prefab}"), prefab))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_have_their_models() {
        let m = unit_model(6, 331).unwrap();
        assert_eq!((m.0.as_str(), m.1.as_str()), ("dvl0x14b", "charactor/b/devil_0x14b"));
        assert_eq!(unit_model(6, 169).unwrap().2, "devil_0x10a");
        assert_eq!(unit_model(1, 352).unwrap().0, "dvl0x160");
        assert_eq!(unit_model(1, 353).unwrap().0, "dvl0xcb");
        assert!(unit_model(1, 368).is_none() && unit_model(6, 353).is_none());
        assert!(unit_model(3, 1).is_none());
        let m = unit_model(3, 8).unwrap();
        assert_eq!((m.0.as_str(), m.1.as_str()), ("extra", "charactor/e/npc_tiaki"));
    }

    #[test]
    fn every_enemy_met_has_a_model() {
        for (n, e) in crate::encounter_tables::ENCOUNTERS.iter().enumerate() {
            for &d in e.demons.iter().filter(|&&d| d != 0) {
                assert!(unit_model(1, i32::from(d)).is_some(), "encounter {n}: demon {d}");
            }
        }
    }
}
