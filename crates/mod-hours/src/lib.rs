pub mod checks;
pub mod syntax;
pub mod tools;

use mapache_core::{DataSet, Prim};
use mapache_editor::module::{HoursField, HoursForm, HoursSeason, Inspector, Module, ModuleInfo};

pub struct Hours;

const NOT_HOURS: &[&str] = &["opening_hours:signed", "opening_hours:url", "opening_hours:note"];

pub fn is_hours_key(k: &str) -> bool {
    (k == "opening_hours" || k.strip_prefix("opening_hours:").is_some_and(|s| !s.is_empty())) && !NOT_HOURS.contains(&k)
}

const ANY_VALUE: &[&str] = &["shop", "craft", "office", "healthcare"];
const SOME_VALUES: &[(&str, &[&str])] = &[
    (
        "amenity",
        &[
            "restaurant", "cafe", "bar", "pub", "fast_food", "food_court", "ice_cream", "biergarten", "nightclub", "pharmacy", "bank", "bureau_de_change", "post_office", "library", "cinema", "theatre",
            "arts_centre", "community_centre", "townhall", "police", "dentist", "doctors", "clinic", "hospital", "veterinary", "marketplace", "fuel", "car_wash", "car_rental", "bicycle_rental",
            "internet_cafe", "childcare", "kindergarten", "toilets", "recycling", "social_facility", "studio", "casino", "driving_school", "language_school", "music_school", "courthouse",
        ],
    ),
    ("tourism", &["museum", "gallery", "information", "zoo", "aquarium", "theme_park", "attraction", "hotel", "hostel", "camp_site"]),
    ("leisure", &["sports_centre", "fitness_centre", "swimming_pool", "water_park", "amusement_arcade", "escape_game", "bowling_alley", "sauna", "dance"]),
];

pub fn has_hours(ds: &DataSet, p: Prim) -> bool {
    if ds.tag_pairs(p).any(|(k, _)| is_hours_key(k)) {
        return true;
    }
    ANY_VALUE.iter().any(|k| ds.tag(p, k).is_some_and(|v| v != "no" && v != "vacant"))
        || SOME_VALUES.iter().any(|(k, vs)| ds.tag(p, k).is_some_and(|v| vs.contains(&v)))
}

pub fn inspect(ds: &DataSet, sel: &[Prim]) -> Option<Inspector> {
    let targets: Vec<Prim> = sel.iter().copied().filter(|&p| has_hours(ds, p)).collect();
    if targets.is_empty() {
        return None;
    }
    let mut keys: Vec<String> = vec!["opening_hours".into()];
    for &p in &targets {
        for (k, _) in ds.tag_pairs(p) {
            if is_hours_key(k) && !keys.iter().any(|x| x == k) {
                keys.push(k.to_string());
            }
        }
    }
    keys[1..].sort();
    let fields = keys
        .into_iter()
        .map(|key| {
            let first = ds.tag(targets[0], &key).map(str::to_string);
            let mixed = targets.iter().any(|&p| ds.tag(p, &key) != first.as_deref());
            let value = if mixed { None } else { first };
            let hours = if mixed {
                None
            } else {
                match &value {
                    None => Some(syntax::Hours { base: syntax::empty(), seasons: Vec::new() }),
                    Some(v) => syntax::parse_all(v),
                }
            };
            let seasons = hours.as_ref().map(|h| h.seasons.iter().map(|(m, w)| HoursSeason { months: syntax::period_label(m), week: w.to_vec() }).collect()).unwrap_or_default();
            let unreadable = value.as_deref().is_some_and(|v| !v.trim().is_empty() && checks::unreadable_at(v).is_some());
            HoursField { key, value, mixed, week: hours.map(|h| h.base.to_vec()), unreadable, seasons }
        })
        .collect();
    Some(Inspector {
        title: "Opening hours".into(),
        summary: String::new(),
        hours: Some(HoursForm { count: targets.len(), ids: ds.id_strings(targets.iter().copied()), fields, action: "tool.hours_set".into() }),
        ..Default::default()
    })
}

impl Module for Hours {
    fn info(&self) -> ModuleInfo {
        ModuleInfo { id: "hours", name: "Opening hours", description: "Opening hours as a week, to see each day's hours and set them by typing or dragging", opt_in: true, early: false }
    }

    fn tools(&self) -> Vec<Box<dyn mapache_tools::Tool>> {
        vec![Box::new(tools::SetHours)]
    }

    fn inspect(&self, ds: &DataSet, sel: &[Prim]) -> Option<Inspector> {
        inspect(ds, sel)
    }

    fn checks(&self) -> Vec<mapache_validator::Check> {
        vec![checks::check]
    }

    fn check_catalog(&self) -> Vec<(&'static str, &'static str)> {
        checks::CATALOG.to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapache_core::{LatLon, Meta};
    use mapache_editor::module::DayHours;

    pub(crate) fn node(ds: &mut DataSet, tags: &[(&str, &str)]) -> Prim {
        let id = ds.node_count() as i64 + 1;
        let t = ds.make_tags(tags.iter().copied());
        Prim::Node(ds.load_node(Meta { id, version: 1, ..Default::default() }, t, LatLon::from_degrees(40.0, -3.0)))
    }

    #[test]
    fn panel_for_places_that_open() {
        let mut ds = DataSet::new();
        let shop = node(&mut ds, &[("shop", "bakery")]);
        let bench = node(&mut ds, &[("amenity", "bench")]);
        let cafe = node(&mut ds, &[("amenity", "cafe"), ("opening_hours", "Mo-Fr 08:00-12:00"), ("opening_hours:kitchen", "Mo-Fr 09:00-11:00"), ("opening_hours:signed", "no")]);
        assert!(inspect(&ds, &[bench]).is_none());
        let f = inspect(&ds, &[shop]).unwrap().hours.unwrap();
        assert_eq!(f.fields.len(), 1);
        assert_eq!(f.fields[0].week.as_ref().unwrap(), &syntax::empty().to_vec());
        let f = inspect(&ds, &[cafe]).unwrap().hours.unwrap();
        assert_eq!(f.fields.iter().map(|f| f.key.as_str()).collect::<Vec<_>>(), ["opening_hours", "opening_hours:kitchen"]);
        assert_eq!(f.fields[0].week.as_ref().unwrap()[0], DayHours::open(vec![[480, 720]]));
    }

    #[test]
    fn mixed_and_unreadable_values_have_no_week() {
        let mut ds = DataSet::new();
        let a = node(&mut ds, &[("shop", "bakery"), ("opening_hours", "Mo-Fr 08:00-12:00")]);
        let b = node(&mut ds, &[("shop", "bakery"), ("opening_hours", "Sa 08:00-12:00")]);
        let c = node(&mut ds, &[("shop", "bakery"), ("opening_hours", "Mo 09:00-12:00 || \"call\"")]);
        let f = inspect(&ds, &[a, b]).unwrap().hours.unwrap();
        assert!(f.fields[0].mixed && f.fields[0].week.is_none() && f.count == 2);
        let f = inspect(&ds, &[c]).unwrap().hours.unwrap();
        assert!(!f.fields[0].mixed && f.fields[0].week.is_none() && !f.fields[0].unreadable);
        let d = node(&mut ds, &[("shop", "bakery"), ("opening_hours", "asdad")]);
        let f = inspect(&ds, &[d]).unwrap().hours.unwrap();
        assert!(f.fields[0].week.is_none() && f.fields[0].unreadable);
    }
}
