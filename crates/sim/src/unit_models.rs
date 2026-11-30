//! Which model a numbered unit has.

/// Kinds of units shown with the models of demons and the like.
const DEMON_KINDS: [i32; 2] = [1, 6];
/// Number of those units.
const DEMONS: i32 = 352;

/// Units whose model is not numbered like they are (or unnumbered).
#[rustfmt::skip]
const OTHERS: [(i32, &str); 108] = [
    (162, "0x00"), (163, "0x00"), (164, "0x00"), (165, "0x00"), (166, "0x00"), (169, "0x10a"), (170, "0x10b"), (171, "0x10c"), (172, "0x10d"), (179, "0x00"), (180, "0x00"), (181, "0x00"), (182, "0x00"), (183, "0x00"), (184, "0x00"), (185, "0x00"), (186, "0x00"), (187, "0x00"), (188, "0x00"), (189, "0x00"), (190, "0x00"), (191, "0xc0d"), (192, "0xc0r"), (194, "0x157"), (199, "0x15d"), (200, "0x15e"), (224, "0x00"), (225, "0x00"), (226, "0x00"), (227, "0x00"), (228, "0x00"), (229, "0x00"), (230, "0x00"), (231, "0x00"), (232, "0x00"), (233, "0x00"), (234, "0x00"), (235, "0x00"), (236, "0x00"), (237, "0x00"), (238, "0x00"), (239, "0x00"), (240, "0x00"), (241, "0x00"), (242, "0x00"), (243, "0x00"), (244, "0x00"), (245, "0x00"), (246, "0x00"), (247, "0x00"), (248, "0x00"), (249, "0x00"), (250, "0x00"), (251, "0x00"), (252, "0x00"), (253, "0x00"), (254, "0x00"), (260, "0x76"), (261, "0x34"), (262, "0xa8"), (263, "0x47"), (265, "0x4e"), (273, "0x101"), (274, "0x69"), (275, "0x101"), (277, "0x11"), (284, "0x8b"), (285, "0x8c"), (286, "0x8d"), (298, "0x00"), (300, "0x52"), (301, "0x64"), (302, "0x16"), (303, "0xce"), (304, "0x30"), (305, "0x30"), (306, "0x30"), (307, "0x49"), (308, "0x49"), (309, "0x49"), (310, "0x39"), (311, "0x39"), (312, "0x48"), (313, "0x75"), (314, "0x3b"), (315, "0xa8"), (316, "0x56"), (317, "0x37"), (318, "0x89"), (319, "0x83"), (320, "0x15"), (323, "0x17"), (324, "0x1a"), (325, "0x1b"), (329, "0x02"), (333, "0x68"), (334, "0x6d"), (335, "0x6f"), (337, "0x16"), (339, "0xc0r"), (340, "0xc0r"), (341, "0xc0r"), (345, "0xc3"), (346, "0xc4"), (347, "0xc5"), (348, "0xc6"), (351, "0xc9"), (352, "0xca"),
];

/// A unit's model: bundle, folder and prefab.
pub fn unit_model(kind: i32, number: i32) -> Option<(String, String, String)> {
    if !DEMON_KINDS.contains(&kind) || !(0..DEMONS).contains(&number) {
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
        assert!(unit_model(3, 1).is_none());
    }
}
