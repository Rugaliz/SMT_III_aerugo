//! Which bundles' sounds fields and events load before they start (besides an event's own).

/// The machine sounds of all fields from the first dungeon to the last, and the sets of footsteps some use.
const COMMON: &str = "footse_cmn";
const COMMON_FIELDS: std::ops::RangeInclusive<i32> = 11..=61;
const FOOTSTEPS: [(&str, &[i32]); 8] = [
    ("footse_p00", &[13, 20, 22, 24, 25, 33, 34, 35]),
    ("footse_p01", &[14, 20]),
    ("footse_p02", &[15, 27, 31, 60]),
    ("footse_p03", &[15, 24, 60]),
    ("footse_p04", &[18, 19, 23, 28, 30]),
    ("footse_p05", &[21, 26, 29]),
    ("footse_p06", &[32, 36, 37]),
    ("footse_p07", &[12, 13, 40, 41, 42, 43, 44, 45]),
];
/// Events whose sounds fields use.
const FROM_EVENTS: [(i32, &str); 4] = [(28, "e018"), (30, "e018"), (60, "e015"), (61, "e016")];
/// Fields without a sound bundle of their own.
const NO_OWN: [i32; 18] = [2, 3, 5, 6, 8, 9, 10, 46, 47, 48, 49, 50, 51, 52, 53, 54, 60, 61];

/// The bundles whose sounds `field` uses.
pub fn of_field(field: i32) -> Vec<String> {
    let mut v = Vec::new();
    if COMMON_FIELDS.contains(&field) {
        v.push(COMMON.to_string());
        v.extend(FOOTSTEPS.iter().filter(|s| s.1.contains(&field)).map(|s| s.0.to_string()));
    }
    v.extend(FROM_EVENTS.iter().filter(|e| e.0 == field).map(|e| e.1.to_string()));
    if (1..=*COMMON_FIELDS.end()).contains(&field) && !NO_OWN.contains(&field) {
        v.push(format!("f{field:03}"));
    }
    v
}

/// Sounds several events share, and the events that use each.
const SHARED: [(&str, &[i32]); 3] = [
    ("ecmn1", &[603, 615, 619, 623, 632, 634, 635, 661, 677, 678, 679, 681]),
    ("ecmn2", &[710, 711, 712, 713, 714, 715, 716, 717, 718, 719, 720, 721]),
    ("ecmn3", &[730]),
];
/// Sounds of other events and of battle stages that events use.
const BORROWED: [(i32, &[&str]); 34] = [
    (603, &["e014"]),
    (604, &["e603"]),
    (605, &["e014", "e603"]),
    (615, &["e619"]),
    (616, &["f601", "f619"]),
    (617, &["f614"]),
    (618, &["f601", "f619"]),
    (619, &["f615", "f220"]),
    (623, &["f220"]),
    (629, &["f615"]),
    (632, &["f615", "f220"]),
    (635, &["f628"]),
    (636, &["f629"]),
    (646, &["f623"]),
    (652, &["f623"]),
    (662, &["e615", "f615", "f623"]),
    (670, &["f615"]),
    (671, &["f615"]),
    (676, &["f231", "f240", "f234", "f605", "f629"]),
    (678, &["e677"]),
    (679, &["e677"]),
    (681, &["e677"]),
    (693, &["f216", "f602"]),
    (699, &["f202", "f234", "f616"]),
    (740, &["f240"]),
    (741, &["f241"]),
    (742, &["f240"]),
    (743, &["f240"]),
    (744, &["f240"]),
    (745, &["f240"]),
    (746, &["f240"]),
    (747, &["f240"]),
    (748, &["f240"]),
    (804, &["f619"]),
];
/// Two more events, with the sounds of a third.
const LAST_BORROWERS: ([i32; 2], &str) = ([805, 806], "e804");

/// The bundles whose sounds `event` uses, besides its own.
pub fn of_event(event: i32) -> Vec<&'static str> {
    let mut v: Vec<&str> = SHARED.iter().filter(|s| s.1.contains(&event)).map(|s| s.0).collect();
    v.extend(BORROWED.iter().filter(|b| b.0 == event).flat_map(|b| b.1));
    v.extend(LAST_BORROWERS.0.contains(&event).then_some(LAST_BORROWERS.1));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_and_events_name_their_sounds() {
        assert_eq!(of_field(32), ["footse_cmn", "footse_p06", "f032"]);
        assert_eq!(of_field(28), ["footse_cmn", "footse_p04", "e018", "f028"]);
        assert_eq!(of_field(4), ["f004"]);
        assert!(of_field(2).is_empty() && of_field(0).is_empty());
        assert_eq!(of_event(605), ["e014", "e603"]);
        assert_eq!(of_event(662), ["e615", "f615", "f623"]);
        assert_eq!(of_event(718), ["ecmn2"]);
        assert!(of_event(700).is_empty());
    }
}
