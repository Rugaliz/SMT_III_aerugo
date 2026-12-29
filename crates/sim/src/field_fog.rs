//! The fog of a field's areas beyond their sky tables: areas with fog of their own, and dark places, where only what is
//! near the player shows until Lightoma lights them.

/// Where the scene is, as far as its fog goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub field: i32,
    /// From 1.
    pub area: i32,
    /// A dark place that no Lightoma lights.
    pub dark: bool,
    /// Lightoma is in effect.
    pub lightoma: bool,
}

/// What the fog lies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Scenery,
    Character,
    /// A treasure box.
    Chest,
}

/// Fog: how far one sees (in tenths of the models' units), how thick it gets, and its colour; the scenery's light; and the
/// radius around the player in which it clears.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    pub near: f32,
    pub thick: f32,
    pub color: [f32; 3],
    pub light: Option<f32>,
    pub clear: f32,
}

/// Fog comes no nearer than this, except in the dark.
const NEAREST: f32 = 255.0;
const BLACK: [f32; 3] = [0.01; 3];
/// The clearing around the player: for the scenery, and for units.
const CLEARING: [f32; 2] = [4.0, 3.0];

/// An area's own fog: field, areas (from 1; none: all), how far one sees, how thick, and the colour.
struct Own(i32, &'static [i32], Option<f32>, Option<f32>, Option<[f32; 3]>);

/// In the original's order: before the dark, and after it.
const FIRST: [Own; 3] = [
    Own(0x1F, &[1], Some(1800.0), None, None),
    Own(0x23, &[8], Some(500.0), None, None),
    Own(0x3C, &[5], Some(2100.0), Some(0.75), Some([1.49, 1.49, 1.99])),
];
const LAST: [Own; 24] = [
    Own(0x24, &[18], Some(3000.0), None, None),
    Own(0x23, &[2], Some(700.0), Some(0.3), None),
    Own(0x18, &[18], Some(800.0), Some(0.95), None),
    Own(0x2B, &[13], Some(700.0), Some(0.9), None),
    Own(0x2C, &[7], Some(1400.0), Some(2.8), None),
    Own(0x2C, &[25], Some(400.0), None, Some([0.1; 3])),
    Own(0x10, &[], Some(5000.0), None, None),
    Own(0x22, &[1], Some(3500.0), Some(3.5), None),
    Own(0x14, &[30], Some(400.0), Some(0.8), None),
    Own(0x11, &[1], Some(6500.0), Some(1.25), None),
    Own(0x2B, &[30], None, Some(1.2), None),
    Own(0x20, &[19], None, None, Some([0.001; 3])),
    Own(0x2D, &[30], Some(1500.0), None, None),
    Own(0x1F, &[6], Some(1000.0), Some(1.0), None),
    Own(0x1F, &[7], Some(1000.0), None, None),
    Own(0x1F, &[11], Some(1300.0), None, None),
    Own(0x1F, &[12], Some(1000.0), None, None),
    Own(0x2A, &[5], Some(300.0), Some(0.8), None),
    Own(0x1B, &[1, 3, 4, 5], Some(7000.0), None, None),
    Own(0x0F, &[4], Some(9000.0), None, None),
    Own(0x0F, &[20], None, Some(0.90625), None),
    Own(0x0F, &[3, 4, 5], Some(5000.0), Some(1.0), None),
    Own(0x3D, &[], Some(1500.0), None, Some([0.191_531_26, 0.117_187_5, 0.3125])),
    // (Past the limit of how near fog comes.)
    Own(0x19, &[6], Some(2000.0), None, None),
];
/// An area whose fog is this much darker.
const DARKER: (i32, i32, f32) = (0x23, 5, 0.55);
/// Places dark without Lightoma, whatever door leads there: field, areas, and how far one sees.
const DARK_SCENERY: [(i32, &[i32], f32); 2] = [(0x14, &[15, 9], 200.0), (0x22, &[5, 6, 7, 9], 120.0)];
/// Dark areas with thick fog and faint light: field, areas, how far, how thick, and the light.
const FAINT: (i32, [i32; 2], f32, f32, f32) = (0x25, [15, 16], 140.0, 2.0, 0.1);
/// Areas where characters go dark without Lightoma, and how far one sees them.
const DARK_CHARACTERS: (i32, [i32; 9], f32) = (0x15, [3, 17, 18, 19, 13, 16, 20, 26, 9], 120.0);
const CHESTS_SEEN: f32 = 200.0;
const DARK_SEEN: f32 = 120.0;
/// Chests in these areas without Lightoma: field, areas.
const DARK_CHESTS: [(i32, &[i32]); 2] = [(0x22, &[5, 6, 7, 9]), (0x24, &[7])];
/// Units in this area are seen from as far as this.
const FAR_UNITS: (i32, i32, f32) = (0x1F, 7, 1000.0);

impl Place {
    fn at(&self, field: i32, areas: &[i32]) -> bool {
        self.field == field && (areas.is_empty() || areas.contains(&self.area))
    }

    /// The fog on something, from what the sky table says: `near`, `thick` and `color`.
    pub fn fog(&self, on: On, near: f32, thick: f32, color: [f32; 3]) -> Fog {
        let mut f = Fog { near, thick, color, light: None, clear: 0.0 };
        if self.dark {
            f.clear = CLEARING[usize::from(on != On::Scenery)];
        }
        if on == On::Scenery {
            self.scenery(&mut f)
        } else {
            self.unit(&mut f, on)
        }
        f
    }

    fn scenery(&self, f: &mut Fog) {
        let mut limited = true;
        let own = |f: &mut Fog, o: &Own| {
            if self.at(o.0, o.1) {
                f.near = o.2.unwrap_or(f.near);
                f.thick = o.3.unwrap_or(f.thick);
                f.color = o.4.unwrap_or(f.color);
            }
        };
        FIRST.iter().for_each(|o| own(f, o));
        if (self.field, self.area) == (DARKER.0, DARKER.1) {
            f.color = f.color.map(|v| v * DARKER.2);
        }
        if self.dark {
            (f.near, limited) = (DARK_SEEN, false);
        }
        let past_limit = |o: &&Own| o.0 == PAST_LIMIT;
        for o in LAST.iter().filter(|o| !past_limit(o)) {
            own(f, o);
        }
        if !self.lightoma {
            for (field, areas, near) in DARK_SCENERY {
                if self.at(field, areas) {
                    (f.near, limited) = (near, false);
                }
            }
            let (field, areas, near, thick, light) = FAINT;
            if self.at(field, &areas) {
                (f.near, f.thick, f.light) = (near, thick, Some(light));
            }
        }
        if limited {
            f.near = f.near.max(NEAREST);
        }
        LAST.iter().filter(past_limit).for_each(|o| own(f, o));
        // One sky of this field is changed as a whole.
        let sky =
            f.thick > 1.6 && f.near == 400.0 && f.color[0] > 1.4 && f.color[1] > 1.5 && f.color[2] > 1.9;
        if self.field == PAST_LIMIT && sky {
            (f.thick, f.near) = (0.65, 150.0);
        }
    }

    fn unit(&self, f: &mut Fog, on: On) {
        let mut limited = true;
        let (field, areas, near) = DARK_CHARACTERS;
        if !self.lightoma && self.at(field, &areas) {
            (f.near, limited) = (near, false);
        }
        if on == On::Chest {
            if !self.lightoma && DARK_CHESTS.iter().any(|d| self.at(d.0, d.1)) {
                (f.near, limited) = (DARK_SEEN, false);
            }
            if self.dark {
                (f.near, f.color, limited) = (CHESTS_SEEN, BLACK, false);
            }
        }
        if (self.field, self.area) == (FAR_UNITS.0, FAR_UNITS.1) {
            f.near = FAR_UNITS.2;
        }
        if limited {
            f.near = f.near.max(NEAREST);
        }
    }
}

/// The field whose own fog ignores the limit.
const PAST_LIMIT: i32 = 0x19;

/// The row of the sky table Lightoma puts up in a dark place.
pub fn lit_sky(field: i32, area: i32) -> i32 {
    match (field, area) {
        (0x15, 3) | (0x1D, 2) | (0x25, 16) => 100,
        (0x15, 24) | (0x1A, 19 | 20 | 22) | (0x1D, 10 | 11) => 101,
        (0x15 | 0x1A | 0x1D, _) => 102,
        _ => 100,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dark_leaves_a_clearing() {
        let sky = |p: Place, on| p.fog(on, 400.0, 1.0, [0.2; 3]);
        let mut p = Place { field: 0x1A, area: 4, dark: true, lightoma: false };
        assert_eq!((sky(p, On::Scenery).near, sky(p, On::Scenery).clear), (120.0, 4.0));
        assert_eq!((sky(p, On::Character).near, sky(p, On::Character).clear), (400.0, 3.0));
        assert_eq!((sky(p, On::Chest).near, sky(p, On::Chest).color), (200.0, BLACK));
        (p.dark, p.lightoma) = (false, true);
        assert_eq!((sky(p, On::Scenery).near, sky(p, On::Scenery).clear), (400.0, 0.0));
    }

    #[test]
    fn areas_have_fog_of_their_own() {
        let fog = |field, area| {
            let f = Place { field, area, ..Place::default() }.fog(On::Scenery, 100.0, 1.0, [0.2; 3]);
            (f.near, f.thick)
        };
        assert_eq!(fog(0x11, 1), (6500.0, 1.25));
        assert_eq!(fog(0x11, 2), (255.0, 1.0));
        assert_eq!(fog(0x10, 7), (5000.0, 1.0));
        // The later of two entries counts.
        assert_eq!(fog(0x0F, 4), (5000.0, 1.0));
        assert_eq!(fog(0x19, 6), (2000.0, 1.0));
        assert_eq!(lit_sky(0x1A, 4), 102);
    }
}
