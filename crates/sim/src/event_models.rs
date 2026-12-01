//! Models of the units of events.

/// Pack name, bundle, folder under the event characters, and prefab of each, by tabs.
const MODELS: &str = include_str!("event_models.tsv");
const DIR: &str = "charactor/e";

/// The bundle, folder and prefab of the model `name` of an event's pack.
pub fn event_model(event: i32, name: &str) -> Option<(String, String, String)> {
    let key = format!("E{event:03}/{}", name.to_uppercase());
    MODELS.lines().find_map(|l| {
        let mut f = l.split('\t');
        (f.next()? == key).then_some(())?;
        let (bundle, dir, prefab) = (f.next()?, f.next()?, f.next()?);
        Some((bundle.to_string(), format!("{DIR}/{dir}"), prefab.to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_of_events() {
        let of = |e, n| event_model(e, n).map(|m| [m.0, m.1, m.2].join(" "));
        assert_eq!(of(602, "player_c.PB").unwrap(), "e602 charactor/e/player_first2 player_first2_e602");
        assert_eq!(of(601, "yuuko.pb").unwrap(), "e601 charactor/e/npc_yuuko npc_yuuko_e601");
        assert_eq!(of(601, "nobody.pb"), None);
    }
}
