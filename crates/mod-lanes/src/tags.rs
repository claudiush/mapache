use mapache_core::{DataSet, Prim, WayIdx};

pub const TURNS: &[&str] = &["reverse", "sharp_left", "left", "slight_left", "through", "slight_right", "right", "sharp_right", "merge_to_left", "merge_to_right", "slide_left", "slide_right"];

pub fn turn_angle(turn: &str) -> Option<f64> {
    Some(match turn {
        "through" => 0.0,
        "slight_left" => -45.0,
        "slight_right" => 45.0,
        "left" => -90.0,
        "right" => 90.0,
        "sharp_left" => -135.0,
        "sharp_right" => 135.0,
        _ => return None,
    })
}

pub fn known_turn(v: &str) -> bool {
    v.is_empty() || v == "none" || TURNS.contains(&v)
}

pub type Turns = Vec<String>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lane {
    pub turns: Turns,
    pub bus: String,
    pub access: [String; MODES.len()],
    pub width: String,
    pub change: String,
}

impl Lane {
    pub fn metres(&self) -> Option<f32> {
        mapache_core::measure::metres(&self.width).map(|m| m as f32).filter(|m| *m > 0.0)
    }
}

pub const MODES: [&str; 5] = ["access", "motor_vehicle", "hgv", "taxi", "bicycle"];

pub const ACCESS_VALUES: &[&str] = &["yes", "no", "designated", "permissive", "destination", "delivery"];

impl Lane {
    pub fn is_bus(&self) -> bool {
        self.bus == "designated"
    }
}

pub const CHANGES: &[&str] = &["yes", "no", "not_left", "not_right"];

pub const CYCLEWAYS: &[&str] = &["lane", "track", "shared_lane", "share_busway", "separate", "no"];

pub const PARKINGS: &[&str] = &["lane", "street_side", "on_kerb", "half_on_kerb", "shoulder", "separate", "yes", "no"];

pub const ORIENTATIONS: &[&str] = &["parallel", "diagonal", "perpendicular"];

pub const RESTRICTIONS: &[&str] = &["no_parking", "no_stopping", "no_standing", "loading_only", "charging_only"];

pub const PARKING_ACCESS: &[&str] = &["yes", "private", "no"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parking {
    pub kind: Option<String>,
    pub orientation: Option<String>,
    pub restriction: Option<String>,
    pub fee: Option<String>,
    pub maxstay: Option<String>,
    pub access: Option<String>,
}

const PARKING_DETAILS: [&str; 5] = ["orientation", "restriction", "fee", "maxstay", "access"];

impl Parking {
    fn detail(&self, k: &str) -> Option<&String> {
        match k {
            "orientation" => self.orientation.as_ref(),
            "restriction" => self.restriction.as_ref(),
            "fee" => self.fee.as_ref(),
            "maxstay" => self.maxstay.as_ref(),
            _ => self.access.as_ref(),
        }
    }
    fn detail_mut(&mut self, k: &str) -> &mut Option<String> {
        match k {
            "orientation" => &mut self.orientation,
            "restriction" => &mut self.restriction,
            "fee" => &mut self.fee,
            "maxstay" => &mut self.maxstay,
            _ => &mut self.access,
        }
    }
}

impl Parking {
    pub fn parks(&self) -> bool {
        matches!(self.kind.as_deref(), Some("lane" | "street_side" | "on_kerb" | "half_on_kerb" | "shoulder" | "yes"))
    }
    pub fn depth(&self) -> f32 {
        parking_depth(self.orientation.as_deref())
    }
}

pub fn parking_depth(orientation: Option<&str>) -> f32 {
    match orientation {
        Some("perpendicular") => 5.0,
        Some("diagonal") => 4.5,
        _ => 2.0,
    }
}

pub fn read_parking(ds: &DataSet, p: Prim) -> [Parking; 2] {
    ["left", "right"].map(|s| {
        let get = |k: &str| ds.tag(p, &format!("parking:{s}{k}")).or(ds.tag(p, &format!("parking:both{k}"))).map(str::to_string);
        if let Some(kind) = get("") {
            let mut park = Parking { kind: Some(kind), ..Default::default() };
            for k in PARKING_DETAILS {
                *park.detail_mut(k) = get(&format!(":{k}"));
            }
            return park;
        }
        let mut park = read_old_parking(ds, p, s);
        let cond = |k: &str| ds.tag(p, &format!("parking:condition:{s}{k}")).or(ds.tag(p, &format!("parking:condition:both{k}")));
        match cond("") {
            Some("free") => park.fee = Some("no".into()),
            Some("ticket" | "disc") => park.fee = Some("yes".into()),
            Some("residents" | "customers" | "private") => park.access = Some("private".into()),
            Some("loading") => park.restriction = Some("loading_only".into()),
            Some(r @ ("no_parking" | "no_stopping" | "no_standing")) => park.restriction = Some(r.into()),
            _ => {}
        }
        if let Some(m) = cond(":maxstay") {
            park.maxstay = Some(m.into());
        }
        park
    })
}

fn read_old_parking(ds: &DataSet, p: Prim, s: &str) -> Parking {
    {
        let old = ds.tag(p, &format!("parking:lane:{s}")).or(ds.tag(p, "parking:lane:both"));
        match old {
            Some(o @ ("parallel" | "diagonal" | "perpendicular")) => {
                let place = ds.tag(p, &format!("parking:lane:{s}:{o}")).or(ds.tag(p, &format!("parking:lane:both:{o}")));
                let kind = match place {
                    Some("half_on_kerb") => "half_on_kerb",
                    Some("on_kerb") => "on_kerb",
                    Some("lay_by" | "street_side") => "street_side",
                    Some("shoulder") => "shoulder",
                    _ => "lane",
                };
                Parking { kind: Some(kind.into()), orientation: Some(o.into()), ..Default::default() }
            }
            Some(r @ ("no_parking" | "no_stopping" | "no_standing")) => Parking { kind: Some("no".into()), restriction: Some(r.into()), ..Default::default() },
            Some("no" | "fire_lane") => Parking { kind: Some("no".into()), ..Default::default() },
            Some("separate") => Parking { kind: Some("separate".into()), ..Default::default() },
            _ => Parking::default(),
        }
    }
}

pub fn old_parking_keys(ds: &DataSet, p: Prim) -> Vec<String> {
    ds.tag_pairs(p).filter(|(k, _)| k.starts_with("parking:lane:") || *k == "parking:condition" || k.starts_with("parking:condition:")).map(|(k, _)| k.to_string()).collect()
}

pub fn write_parking(ds: &DataSet, w: WayIdx, park: &[Parking; 2]) -> Vec<(String, Option<String>)> {
    let p = Prim::Way(w);
    let subs: Vec<String> = std::iter::once(String::new()).chain(PARKING_DETAILS.iter().map(|k| format!(":{k}"))).collect();
    let mut want: Vec<(String, Option<String>)> = subs.iter().flat_map(|k| ["both", "left", "right"].map(|s| (format!("parking:{s}{k}"), None))).collect();
    let mut put = |k: String, v: Option<String>| {
        if let Some(e) = want.iter_mut().find(|e| e.0 == k) {
            e.1 = v;
        }
    };
    let details = |pk: &Parking, k: &str| pk.detail(k).cloned().filter(|_| k != "orientation" || pk.parks());
    if park[0] == park[1] {
        put("parking:both".into(), park[0].kind.clone());
        for k in PARKING_DETAILS {
            put(format!("parking:both:{k}"), details(&park[0], k));
        }
    } else {
        for (i, s) in ["left", "right"].iter().enumerate() {
            put(format!("parking:{s}"), park[i].kind.clone());
            for k in PARKING_DETAILS {
                put(format!("parking:{s}:{k}"), details(&park[i], k));
            }
        }
    }
    want.extend(old_parking_keys(ds, p).into_iter().map(|k| (k, None)));
    changed(ds, p, want)
}

pub type CycleOneway = Option<i8>;

pub use mapache_core::highway::oneway;

pub fn contraflow(ds: &DataSet, w: WayIdx) -> bool {
    let ow = oneway(ds, w);
    let other = if ow > 0 { "lanes:backward" } else { "lanes:forward" };
    ow != 0 && count(ds, Prim::Way(w), other).is_some_and(|n| n > 0)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lanes {
    pub oneway: i8,
    pub forward: Vec<Lane>,
    pub backward: Vec<Lane>,
    pub both_ways: u32,
    pub centre_turns: Option<String>,
    pub tagged: bool,
    pub split_guessed: bool,
    pub bus_key: &'static str,
    pub cycle: [Option<String>; 2],
    pub cycle_oneway: [CycleOneway; 2],
    pub parking: [Parking; 2],
    pub left_hand: bool,
    pub placement: Option<Placement>,
    pub divider: Option<String>,
    pub markings: Option<bool>,
}

pub const PAINTED_DIVIDERS: &[&str] = &["dashed_line", "solid_line", "double_solid_line"];

pub const DIVIDERS: &[&str] = &["no", "dashed_line", "solid_line", "double_solid_line"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub dir: &'static str,
    pub lane: usize,
    pub at: i8,
}

fn parse_placement(v: &str) -> Option<(i8, usize)> {
    let (at, n) = v.trim().split_once(':')?;
    let at = match at {
        "left_of" => -1,
        "middle_of" => 0,
        "right_of" => 1,
        _ => return None,
    };
    n.trim().parse().ok().filter(|n| *n >= 1).map(|n| (at, n))
}

pub fn read_placement(ds: &DataSet, p: Prim, oneway: i8, lanes: (usize, usize)) -> Option<Placement> {
    match oneway {
        0 => {
            let f = ds.tag(p, "placement:forward").and_then(parse_placement).map(|(at, n)| Placement { dir: "forward", lane: n - 1, at });
            f.or_else(|| ds.tag(p, "placement:backward").and_then(parse_placement).map(|(at, n)| Placement { dir: "backward", lane: n - 1, at }))
        }
        1 => ds.tag(p, "placement").and_then(parse_placement).map(|(at, n)| Placement { dir: "forward", lane: n - 1, at }),
        _ => ds.tag(p, "placement").and_then(parse_placement).map(|(at, n)| Placement { dir: "backward", lane: lanes.1.saturating_sub(n), at: -at }),
    }
}

pub fn write_placement(ds: &DataSet, w: WayIdx, l: &Lanes, placement: Option<Placement>) -> Vec<(String, Option<String>)> {
    let p = Prim::Way(w);
    let mut want: Vec<(String, Option<String>)> = ["placement", "placement:forward", "placement:backward"].iter().map(|k| (k.to_string(), None)).collect();
    if placement.is_none() && ds.tag(p, "placement") == Some("transition") {
        want[0].1 = Some("transition".into());
    }
    if let Some(pl) = placement {
        let name = |at: i8| match at {
            -1 => "left_of",
            0 => "middle_of",
            _ => "right_of",
        };
        let (k, at, n) = match l.oneway {
            0 => (if pl.dir == "backward" { 2 } else { 1 }, pl.at, pl.lane + 1),
            1 => (0, pl.at, pl.lane + 1),
            _ => (0, -pl.at, l.backward.len().saturating_sub(pl.lane)),
        };
        want[k].1 = Some(format!("{}:{n}", name(at)));
    }
    changed(ds, p, want)
}

impl Lanes {
    pub fn dir(&self, d: &str) -> &Vec<Lane> {
        if d == "backward" { &self.backward } else { &self.forward }
    }
    pub fn dir_mut(&mut self, d: &str) -> &mut Vec<Lane> {
        if d == "backward" { &mut self.backward } else { &mut self.forward }
    }
    pub fn total(&self) -> usize {
        self.forward.len() + self.backward.len() + self.both_ways as usize
    }

    pub fn shared(&self) -> bool {
        self.oneway == 0 && self.tagged && self.forward.is_empty() && self.backward.is_empty() && self.both_ways == 1 && self.centre_turns.is_none()
    }

    pub fn centre_x(&self) -> Option<f32> {
        if self.both_ways == 0 {
            return None;
        }
        let (f, b, c) = (if self.oneway >= 0 { self.forward.len() } else { 0 }, if self.oneway <= 0 { self.backward.len() } else { 0 }, self.both_ways as usize);
        let k = if self.left_hand { f } else { b };
        Some(k as f32 + c as f32 / 2.0 - (f + b + c) as f32 / 2.0)
    }

    pub fn lane_x(&self, dir: &str, i: usize) -> f32 {
        let (f, b, c) = (if self.oneway >= 0 { self.forward.len() } else { 0 }, if self.oneway <= 0 { self.backward.len() } else { 0 }, self.both_ways as usize);
        let total = (f + b + c) as f32;
        let k = match (dir, self.left_hand) {
            ("forward", false) => b + c + i,
            ("forward", true) => i,
            (_, false) => b - 1 - i.min(b.saturating_sub(1)),
            (_, true) => f + c + b - 1 - i.min(b.saturating_sub(1)),
        };
        k as f32 + 0.5 - total / 2.0
    }
}

pub fn split(v: &str) -> Vec<Turns> {
    v.split('|').map(|l| l.split(';').map(str::trim).filter(|t| !t.is_empty() && *t != "none").map(str::to_string).collect()).collect()
}

pub fn join(lanes: &[Turns]) -> Option<String> {
    if lanes.iter().all(|l| l.is_empty()) {
        return None;
    }
    Some(lanes.iter().map(|l| if l.is_empty() { "none".to_string() } else { l.join(";") }).collect::<Vec<_>>().join("|"))
}

pub(crate) fn count(ds: &DataSet, p: Prim, key: &str) -> Option<usize> {
    ds.tag(p, key).and_then(|v| v.trim().parse().ok())
}

fn lanes_of(n: usize, turns: Option<&str>, bus: Option<&str>, bus_count: Option<usize>, left_hand: bool) -> Vec<Lane> {
    let t = turns.map(split).unwrap_or_default();
    let b = values(bus, n);
    let k = bus_count.unwrap_or(0).min(n);
    let (from, to) = if left_hand { (0, k) } else { (n - k, n) };
    (0..n)
        .map(|i| Lane {
            turns: t.get(i).cloned().unwrap_or_default(),
            bus: match (bus, &b[i]) {
                (Some(_), v) => v.clone(),
                (None, _) if (from..to).contains(&i) => "designated".into(),
                _ => String::new(),
            },
            ..Default::default()
        })
        .collect()
}

fn bus_key(ds: &DataSet, p: Prim) -> &'static str {
    let has = |k: &str| ds.tag_pairs(p).any(|(key, _)| key.starts_with(&format!("{k}:lanes")) || key.starts_with(&format!("lanes:{k}")));
    if !has("bus") && has("psv") { "psv" } else { "bus" }
}

fn contraflow_side(oneway: i8, left_hand: bool) -> Option<usize> {
    (oneway != 0).then_some(if (oneway > 0) != left_hand { 0 } else { 1 })
}

pub fn read_cycle(ds: &DataSet, p: Prim, oneway: i8, left_hand: bool) -> [Option<String>; 2] {
    let both = ds.tag(p, "cycleway:both");
    let plain = ds.tag(p, "cycleway");
    let side = contraflow_side(oneway, left_hand);
    [0, 1].map(|i| {
        let own = ds.tag(p, &format!("cycleway:{}", ["left", "right"][i])).or(both);
        let v = own.or(match plain {
            Some(v) if v.starts_with("opposite_") => v.strip_prefix("opposite_").filter(|_| side.is_none_or(|c| c == i)),
            v => v,
        });
        v.filter(|v| *v != "opposite").map(|v| v.strip_prefix("opposite_").unwrap_or(v).to_string())
    })
}

pub fn read_cycle_oneway(ds: &DataSet, p: Prim, oneway: i8, left_hand: bool) -> [CycleOneway; 2] {
    let parse = |v: &str| match v {
        "yes" | "1" => Some(1),
        "-1" => Some(-1),
        "no" => Some(0),
        _ => None,
    };
    let both = ds.tag(p, "cycleway:both:oneway").and_then(parse);
    let plain = ds.tag(p, "cycleway").is_some_and(|v| v.starts_with("opposite_"));
    let side = contraflow_side(oneway, left_hand);
    let against = if oneway < 0 { 1 } else { -1 };
    [0, 1].map(|i| {
        let s = ["left", "right"][i];
        let own = ds.tag(p, &format!("cycleway:{s}:oneway")).and_then(parse).or(both);
        let old = match ds.tag(p, &format!("cycleway:{s}")).or(ds.tag(p, "cycleway:both")) {
            Some(v) => v.starts_with("opposite_"),
            None => plain && side.is_none_or(|c| c == i),
        };
        own.or(old.then_some(against))
    })
}

fn values(v: Option<&str>, n: usize) -> Vec<String> {
    let b: Vec<&str> = v.map(|v| v.split('|').map(str::trim).collect()).unwrap_or_default();
    (0..n).map(|i| b.get(i).map(|x| x.to_string()).unwrap_or_default()).collect()
}

fn read_access(ds: &DataSet, p: Prim, lanes: &mut [Lane], dirs: &[&str]) {
    let first = |base: &str| dirs.iter().find_map(|d| ds.tag(p, &if d.is_empty() { base.to_string() } else { format!("{base}:{d}") }));
    let n = lanes.len();
    for (lane, v) in lanes.iter_mut().zip(values(first("width:lanes"), n)) {
        lane.width = v;
    }
    for (lane, v) in lanes.iter_mut().zip(values(first("change:lanes"), n)) {
        lane.change = v;
    }
    for (m, mode) in MODES.iter().enumerate() {
        for (lane, v) in lanes.iter_mut().zip(values(first(&format!("{mode}:lanes")), n)) {
            lane.access[m] = v;
        }
    }
}

fn join_by<'a>(lanes: &'a [Lane], value: impl Fn(&'a Lane) -> &'a str, unsaid: &'a str) -> Option<String> {
    let v: Vec<&str> = lanes.iter().map(|l| Some(value(l)).filter(|x| !x.is_empty()).unwrap_or(unsaid)).collect();
    (!v.iter().all(|x| *x == unsaid)).then(|| v.join("|"))
}

pub fn join_widths(lanes: &[Lane]) -> Option<String> {
    join_by(lanes, |l| &l.width, "")
}

pub fn join_changes(lanes: &[Lane]) -> Option<String> {
    join_by(lanes, |l| &l.change, "yes")
}

pub fn join_access(lanes: &[Lane], m: usize) -> Option<String> {
    join_by(lanes, |l| &l.access[m], "")
}

pub fn read(ds: &DataSet, w: WayIdx) -> Lanes {
    let p = Prim::Way(w);
    let oneway = oneway(ds, w);
    let total = count(ds, p, "lanes");
    let bk = bus_key(ds, p);
    let lh = crate::side::left_hand(ds, w);
    let markings = match ds.tag(p, "lane_markings") {
        Some("yes") => Some(true),
        Some("no") => Some(false),
        _ => None,
    };
    let mut l = Lanes { oneway, bus_key: bk, cycle: read_cycle(ds, p, oneway, lh), cycle_oneway: read_cycle_oneway(ds, p, oneway, lh), parking: read_parking(ds, p), left_hand: lh, markings, divider: ds.tag(p, "divider").map(str::to_string), ..Default::default() };
    if oneway != 0 && !contraflow(ds, w) {
        let dir = if oneway > 0 { "forward" } else { "backward" };
        let turns = ds.tag(p, "turn:lanes").or(ds.tag(p, &format!("turn:lanes:{dir}")));
        let bus = ds.tag(p, &format!("{bk}:lanes")).or(ds.tag(p, &format!("{bk}:lanes:{dir}")));
        let n = total.or(count(ds, p, &format!("lanes:{dir}"))).or(turns.map(|t| t.split('|').count()));
        l.tagged = n.is_some();
        *l.dir_mut(dir) = lanes_of(n.unwrap_or(1), turns, bus, count(ds, p, &format!("lanes:{bk}")), lh);
        read_access(ds, p, l.dir_mut(dir), &["", dir]);
        l.placement = read_placement(ds, p, oneway, (l.forward.len(), l.backward.len()));
        return l;
    }
    let mut both = count(ds, p, "lanes:both_ways").unwrap_or(0);
    let (tf, tb) = (ds.tag(p, "turn:lanes:forward"), ds.tag(p, "turn:lanes:backward"));
    let mut f = count(ds, p, "lanes:forward").or(tf.map(|t| t.split('|').count()));
    let mut b = count(ds, p, "lanes:backward").or(tb.map(|t| t.split('|').count()));
    match (f, b, total) {
        (None, None, Some(1)) if both == 0 => {
            (f, b) = (Some(0), Some(0));
            both = 1;
        }
        (Some(x), None, Some(t)) => b = Some(t.saturating_sub(x + both)),
        (None, Some(x), Some(t)) => f = Some(t.saturating_sub(x + both)),
        (None, None, Some(t)) => {
            let rest = t.saturating_sub(both);
            f = Some(rest.div_ceil(2));
            b = Some(rest / 2);
            l.split_guessed = oneway == 0;
        }
        _ => {}
    }
    l.tagged = total.is_some() || f.is_some() || b.is_some();
    let bus = |d: &str| (ds.tag(p, &format!("{bk}:lanes:{d}")), count(ds, p, &format!("lanes:{bk}:{d}")));
    let ((bf, cf), (bb, cb)) = (bus("forward"), bus("backward"));
    let unsaid = if l.tagged { 0 } else { 1 };
    l.forward = lanes_of(f.unwrap_or(unsaid), tf, bf, cf, lh);
    l.backward = lanes_of(b.unwrap_or(unsaid), tb, bb, cb, lh);
    read_access(ds, p, &mut l.forward, &["forward"]);
    read_access(ds, p, &mut l.backward, &["backward"]);
    l.both_ways = both as u32;
    l.centre_turns = ds.tag(p, "turn:lanes:both_ways").map(str::to_string);
    l.placement = read_placement(ds, p, oneway, (l.forward.len(), l.backward.len()));
    l
}

fn keys_read(ds: &DataSet, w: WayIdx, bk: &str) -> Vec<String> {
    let ow = oneway(ds, w);
    let prefixes = ["turn", bk, "width", "change"].into_iter().chain(MODES);
    if ow != 0 && !contraflow(ds, w) {
        let d = if ow > 0 { "forward" } else { "backward" };
        let mut keys = vec!["lanes".to_string(), format!("lanes:{d}")];
        for prefix in prefixes {
            keys.extend([format!("{prefix}:lanes"), format!("{prefix}:lanes:{d}")]);
        }
        keys
    } else {
        let mut keys: Vec<String> = ["lanes", "lanes:forward", "lanes:backward", "lanes:both_ways", "turn:lanes:both_ways"].map(String::from).to_vec();
        for prefix in prefixes {
            keys.extend([format!("{prefix}:lanes:forward"), format!("{prefix}:lanes:backward")]);
        }
        keys
    }
}

pub fn join_bus(lanes: &[Lane]) -> Option<String> {
    join_by(lanes, |l| &l.bus, "yes")
}

fn turns_of(lanes: &[Lane]) -> Vec<Turns> {
    lanes.iter().map(|l| l.turns.clone()).collect()
}

pub fn write(ds: &DataSet, w: WayIdx, l: &Lanes) -> Vec<(String, Option<String>)> {
    let p = Prim::Way(w);
    let bk = if l.bus_key.is_empty() { "bus" } else { l.bus_key };
    let mut want: Vec<(String, Option<String>)> = keys_read(ds, w, bk).into_iter().map(|k| (k, None)).collect();
    let plain_count = oneway(ds, w) != 0 && !contraflow(ds, w);
    let mut put = |k: &str, v: Option<String>| match want.iter_mut().find(|e| e.0 == k) {
        Some(e) => e.1 = v,
        None => want.push((k.to_string(), v)),
    };
    let buses = |lanes: &[Lane]| lanes.iter().filter(|l| l.is_bus()).count();
    let mut count_of = |k: String, n: usize| {
        if ds.tag(p, &k).is_some() {
            put(&k, (n > 0).then(|| n.to_string()));
        }
    };
    let other = if l.oneway > 0 { &l.backward } else { &l.forward };
    if l.total() > 0 {
        if l.oneway != 0 && other.is_empty() {
            let lanes = if l.oneway > 0 { &l.forward } else { &l.backward };
            count_of(format!("lanes:{bk}"), buses(lanes));
            put("lanes", Some(lanes.len().to_string()));
            put("turn:lanes", join(&turns_of(lanes)));
            put(&format!("{bk}:lanes"), join_bus(lanes));
            for (m, mode) in MODES.iter().enumerate() {
                put(&format!("{mode}:lanes"), join_access(lanes, m));
            }
            put("width:lanes", join_widths(lanes));
            put("change:lanes", join_changes(lanes));
        } else {
            if plain_count {
                count_of(format!("lanes:{bk}"), buses(&l.forward) + buses(&l.backward));
            }
            count_of(format!("lanes:{bk}:forward"), buses(&l.forward));
            count_of(format!("lanes:{bk}:backward"), buses(&l.backward));
            let (nf, nb) = (l.forward.len(), l.backward.len());
            let shared = l.shared();
            put("lanes", (nf > 0 && nb > 0 || shared || ds.tag(p, "lanes").is_some()).then(|| l.total().to_string()));
            let said = ["lanes:forward", "lanes:backward"].iter().any(|k| ds.tag(p, k).is_some());
            let implied = shared || (l.oneway == 0 && !said && (nf == nb || (l.split_guessed && nf == nb + 1)));
            for (k, n) in [("lanes:forward", nf), ("lanes:backward", nb)] {
                let keep_zero = ds.tag(p, k).is_some();
                put(k, (!implied && (n > 0 || keep_zero)).then(|| n.to_string()));
            }
            let both_said = !shared || ds.tag(p, "lanes:both_ways").is_some();
            put("lanes:both_ways", (l.both_ways > 0 && both_said).then(|| l.both_ways.to_string()));
            put("turn:lanes:both_ways", l.centre_turns.clone());
            put("turn:lanes:forward", join(&turns_of(&l.forward)));
            put("turn:lanes:backward", join(&turns_of(&l.backward)));
            put(&format!("{bk}:lanes:forward"), join_bus(&l.forward));
            put(&format!("{bk}:lanes:backward"), join_bus(&l.backward));
            for (m, mode) in MODES.iter().enumerate() {
                put(&format!("{mode}:lanes:forward"), join_access(&l.forward, m));
                put(&format!("{mode}:lanes:backward"), join_access(&l.backward, m));
            }
            put("width:lanes:forward", join_widths(&l.forward));
            put("width:lanes:backward", join_widths(&l.backward));
            put("change:lanes:forward", join_changes(&l.forward));
            put("change:lanes:backward", join_changes(&l.backward));
        }
    }
    changed(ds, p, want)
}

pub fn write_cycle(ds: &DataSet, w: WayIdx, cycle: &[Option<String>; 2], oneway: &[CycleOneway; 2]) -> Vec<(String, Option<String>)> {
    let p = Prim::Way(w);
    let ow = |o: CycleOneway| o.map(|v| match v { 1 => "yes", -1 => "-1", _ => "no" }.to_string());
    let mut want: Vec<(&str, Option<String>)> = ["cycleway", "cycleway:both", "cycleway:left", "cycleway:right", "cycleway:both:oneway", "cycleway:left:oneway", "cycleway:right:oneway"].map(|k| (k, None)).to_vec();
    let old_opposite = want[..4].iter().any(|(k, _)| ds.tag(p, k).is_some_and(|v| v.starts_with("opposite")));
    if old_opposite && self::oneway(ds, w) != 0 && ds.tag(p, "oneway:bicycle").is_none() {
        want.push(("oneway:bicycle", Some("no".into())));
    }
    if cycle[0] == cycle[1] {
        want[1].1 = cycle[0].clone();
    } else {
        want[2].1 = cycle[0].clone();
        want[3].1 = cycle[1].clone();
    }
    if oneway[0] == oneway[1] && cycle[0] == cycle[1] {
        want[4].1 = ow(oneway[0]);
    } else {
        want[5].1 = ow(oneway[0]);
        want[6].1 = ow(oneway[1]);
    }
    for s in 0..2 {
        if cycle[s].as_deref().is_none_or(|v| v == "no" || v == "separate") {
            want[5 + s].1 = None;
        }
    }
    changed(ds, p, want)
}

pub fn changed<K: AsRef<str> + Into<String>>(ds: &DataSet, p: Prim, want: Vec<(K, Option<String>)>) -> Vec<(String, Option<String>)> {
    want.into_iter().filter(|(k, v)| ds.tag(p, k.as_ref()) != v.as_deref()).map(|(k, v)| (k.into(), v)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_road as road;

    fn turns(v: &[&[&str]]) -> Vec<Turns> {
        v.iter().map(|l| l.iter().map(|s| s.to_string()).collect()).collect()
    }

    fn turns_in(l: &[Lane]) -> Vec<Turns> {
        turns_of(l)
    }

    #[test]
    fn split_and_join() {
        assert_eq!(split("left;through|none|right"), turns(&[&["left", "through"], &[], &["right"]]));
        assert_eq!(join(&turns(&[&["left"], &[], &["right"]])).as_deref(), Some("left|none|right"));
        assert_eq!(join(&turns(&[&[], &[]])), None);
    }

    #[test]
    fn one_way_road() {
        let (ds, w) = road(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "3"), ("turn:lanes", "left|through|through;right")]);
        let l = read(&ds, w);
        assert_eq!((l.oneway, l.tagged), (1, true));
        assert_eq!(turns_in(&l.forward), turns(&[&["left"], &["through"], &["through", "right"]]));
        assert!(l.backward.is_empty());
        assert!(write(&ds, w, &l).is_empty());
        let (ds, w) = road(&[("highway", "primary"), ("oneway", "-1"), ("lanes", "2")]);
        assert_eq!(read(&ds, w).backward.len(), 2);
    }

    #[test]
    fn two_way_road_from_its_counts() {
        let (ds, w) = road(&[("highway", "secondary"), ("lanes", "5"), ("lanes:forward", "3"), ("lanes:both_ways", "1"), ("turn:lanes:forward", "left|through|right")]);
        let l = read(&ds, w);
        assert_eq!((l.forward.len(), l.backward.len(), l.both_ways), (3, 1, 1));
        assert_eq!(l.forward[0].turns, vec!["left".to_string()]);
        let ch = write(&ds, w, &l);
        assert_eq!(ch, vec![("lanes:backward".to_string(), Some("1".to_string()))]);
    }

    #[test]
    fn total_alone_is_halved() {
        let (ds, w) = road(&[("highway", "residential"), ("lanes", "3")]);
        let l = read(&ds, w);
        assert_eq!((l.forward.len(), l.backward.len()), (2, 1));
        let (ds, w) = road(&[("highway", "residential")]);
        let l = read(&ds, w);
        assert!(!l.tagged);
        assert_eq!((l.forward.len(), l.backward.len()), (1, 1));
    }

    #[test]
    fn total_alone_written_without_a_split() {
        let (ds, w) = road(&[("highway", "residential"), ("lanes", "1")]);
        let l = read(&ds, w);
        assert!(l.shared());
        assert_eq!((l.forward.len(), l.backward.len(), l.both_ways), (0, 0, 1));
        assert!(write(&ds, w, &l).is_empty());
        let (ds, w) = road(&[("highway", "residential"), ("lanes", "3")]);
        let mut l = read(&ds, w);
        l.forward[0].width = "3".into();
        let ch = write(&ds, w, &l);
        assert!(!ch.iter().any(|(k, _)| k == "lanes:forward" || k == "lanes:backward"), "{ch:?}");
        let (ds, w) = road(&[("highway", "residential"), ("lanes", "1"), ("lanes:forward", "1")]);
        let l = read(&ds, w);
        assert_eq!((l.forward.len(), l.backward.len()), (1, 0));
        assert!(write(&ds, w, &l).is_empty());
    }

    #[test]
    fn directional_keys_on_a_one_way_road_tidied() {
        let (ds, w) = road(&[("highway", "primary"), ("oneway", "yes"), ("lanes:forward", "2"), ("turn:lanes:forward", "left|through")]);
        let l = read(&ds, w);
        assert_eq!(l.forward.len(), 2);
        let mut ch = write(&ds, w, &l);
        ch.sort();
        assert_eq!(
            ch,
            vec![
                ("lanes".to_string(), Some("2".to_string())),
                ("lanes:forward".to_string(), None),
                ("turn:lanes".to_string(), Some("left|through".to_string())),
                ("turn:lanes:forward".to_string(), None),
            ]
        );
    }

    #[test]
    fn bus_lanes() {
        let (ds, w) = road(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "3"), ("bus:lanes", "yes|yes|designated")]);
        let l = read(&ds, w);
        assert_eq!(l.forward.iter().map(Lane::is_bus).collect::<Vec<_>>(), [false, false, true]);
        assert!(write(&ds, w, &l).is_empty());
        let (ds, w) = road(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "2"), ("lanes:psv", "1")]);
        let l = read(&ds, w);
        assert_eq!((l.bus_key, l.forward[1].is_bus(), l.forward[0].is_bus()), ("psv", true, false));
        assert_eq!(write(&ds, w, &l), vec![("psv:lanes".to_string(), Some("yes|designated".to_string()))]);
        let mut l = l;
        l.forward[1].bus = "yes".into();
        let mut ch = write(&ds, w, &l);
        ch.sort();
        assert_eq!(ch, vec![("lanes:psv".to_string(), None)]);
    }

    #[test]
    fn where_each_lane_is() {
        let l = Lanes { forward: vec![Lane::default(); 2], backward: vec![Lane::default(); 1], both_ways: 1, ..Default::default() };
        assert_eq!((l.lane_x("backward", 0), l.lane_x("forward", 0), l.lane_x("forward", 1)), (-1.5, 0.5, 1.5));
        let l = Lanes { left_hand: true, ..l };
        assert_eq!((l.lane_x("forward", 0), l.lane_x("forward", 1), l.lane_x("backward", 0)), (-1.5, -0.5, 1.5));
    }

    #[test]
    fn bus_lane_by_the_kerb_on_the_left() {
        let (ds, w) = road(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "2"), ("lanes:bus", "1"), ("driving_side", "left")]);
        let l = read(&ds, w);
        assert!(l.left_hand);
        assert_eq!(l.forward.iter().map(Lane::is_bus).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn bike_lanes_by_side() {
        let (ds, w) = road(&[("highway", "secondary"), ("cycleway", "lane")]);
        assert_eq!(read(&ds, w).cycle, [Some("lane".to_string()), Some("lane".to_string())]);
        let mut ch = write_cycle(&ds, w, &[None, Some("lane".into())], &[None, None]);
        ch.sort();
        assert_eq!(ch, vec![("cycleway".to_string(), None), ("cycleway:right".to_string(), Some("lane".to_string()))]);
        assert_eq!(write_cycle(&ds, w, &[Some("track".into()), Some("track".into())], &[None, None]), vec![("cycleway".to_string(), None), ("cycleway:both".to_string(), Some("track".to_string()))]);
        let (ds, w) = road(&[("highway", "residential"), ("oneway", "yes"), ("cycleway:left", "opposite_lane")]);
        let l = read(&ds, w);
        assert_eq!((l.cycle[0].as_deref(), l.cycle_oneway[0]), (Some("lane"), Some(-1)));
        let mut ch = write_cycle(&ds, w, &l.cycle, &l.cycle_oneway);
        ch.sort();
        assert_eq!(ch, written(&[("cycleway:left", Some("lane")), ("cycleway:left:oneway", Some("-1")), ("oneway:bicycle", Some("no"))]));
    }

    fn written(v: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
        v.iter().map(|(k, v)| (k.to_string(), v.map(str::to_string))).collect()
    }

    #[test]
    fn old_opposite_bike_lanes() {
        let (ds, w) = road(&[("highway", "residential"), ("oneway", "yes"), ("cycleway", "opposite_lane"), ("driving_side", "right")]);
        let l = read(&ds, w);
        assert_eq!((l.cycle.clone(), l.cycle_oneway), ([Some("lane".to_string()), None], [Some(-1), None]));
        let mut ch = write_cycle(&ds, w, &l.cycle, &l.cycle_oneway);
        ch.sort();
        assert_eq!(ch, written(&[("cycleway", None), ("cycleway:left", Some("lane")), ("cycleway:left:oneway", Some("-1")), ("oneway:bicycle", Some("no"))]));
        let (ds, w) = road(&[("highway", "residential"), ("oneway", "yes"), ("cycleway", "opposite_lane"), ("driving_side", "left")]);
        assert_eq!(read(&ds, w).cycle, [None, Some("lane".to_string())]);
        let (ds, w) = road(&[("highway", "residential"), ("oneway", "-1"), ("cycleway", "opposite_track"), ("driving_side", "right"), ("oneway:bicycle", "no")]);
        let l = read(&ds, w);
        assert_eq!((l.cycle.clone(), l.cycle_oneway), ([None, Some("track".to_string())], [None, Some(1)]));
        let mut ch = write_cycle(&ds, w, &l.cycle, &l.cycle_oneway);
        ch.sort();
        assert_eq!(ch, written(&[("cycleway", None), ("cycleway:right", Some("track")), ("cycleway:right:oneway", Some("yes"))]));
        let (ds, w) = road(&[("highway", "residential"), ("oneway", "yes"), ("cycleway", "opposite")]);
        let l = read(&ds, w);
        assert_eq!((l.cycle.clone(), l.cycle_oneway), ([None, None], [None, None]));
        let mut ch = write_cycle(&ds, w, &l.cycle, &l.cycle_oneway);
        ch.sort();
        assert_eq!(ch, written(&[("cycleway", None), ("oneway:bicycle", Some("no"))]));
    }

    #[test]
    fn parking_read_and_written() {
        let (ds, w) = road(&[("highway", "residential"), ("parking:both", "lane"), ("parking:both:orientation", "parallel")]);
        let p = read_parking(&ds, Prim::Way(w));
        assert_eq!(p[0], Parking { kind: Some("lane".into()), orientation: Some("parallel".into()), ..Default::default() });
        assert!(write_parking(&ds, w, &p).is_empty());
        let (ds, w) = road(&[("highway", "residential"), ("parking:lane:right", "diagonal"), ("parking:lane:right:diagonal", "on_kerb"), ("parking:lane:left", "no_stopping")]);
        let p = read_parking(&ds, Prim::Way(w));
        assert_eq!((p[0].kind.as_deref(), p[1].kind.as_deref(), p[1].orientation.as_deref()), (Some("no"), Some("on_kerb"), Some("diagonal")));
        let mut ch = write_parking(&ds, w, &p);
        ch.sort();
        assert_eq!(
            ch,
            vec![
                ("parking:lane:left".to_string(), None),
                ("parking:lane:right".to_string(), None),
                ("parking:lane:right:diagonal".to_string(), None),
                ("parking:left".to_string(), Some("no".to_string())),
                ("parking:left:restriction".to_string(), Some("no_stopping".to_string())),
                ("parking:right".to_string(), Some("on_kerb".to_string())),
                ("parking:right:orientation".to_string(), Some("diagonal".to_string())),
            ]
        );
    }

    #[test]
    fn parking_restrictions() {
        let (ds, w) = road(&[("highway", "residential"), ("parking:right", "no"), ("parking:right:restriction", "no_stopping"), ("parking:left", "lane"), ("parking:left:fee", "yes"), ("parking:left:maxstay", "2 hours")]);
        let p = read_parking(&ds, Prim::Way(w));
        assert_eq!((p[1].restriction.as_deref(), p[0].fee.as_deref(), p[0].maxstay.as_deref()), (Some("no_stopping"), Some("yes"), Some("2 hours")));
        let (ds, w) = road(&[("highway", "residential"), ("parking:lane:both", "parallel"), ("parking:condition:both", "ticket"), ("parking:condition:both:maxstay", "1 hour")]);
        let p = read_parking(&ds, Prim::Way(w));
        let mut ch = write_parking(&ds, w, &p);
        ch.sort();
        let new: Vec<&str> = ch.iter().filter(|c| c.1.is_some()).map(|c| c.0.as_str()).collect();
        assert_eq!(new, ["parking:both", "parking:both:fee", "parking:both:maxstay", "parking:both:orientation"]);
        assert!(ch.iter().any(|c| c.0 == "parking:condition:both" && c.1.is_none()));
    }

    #[test]
    fn access_by_lane() {
        let (ds, w) = road(&[("highway", "primary"), ("oneway", "yes"), ("lanes", "3"), ("hgv:lanes", "||no")]);
        let l = read(&ds, w);
        assert_eq!(l.forward[2].access[2], "no");
        assert!(write(&ds, w, &l).is_empty());
        let mut l = l;
        l.forward[2].access[2].clear();
        assert_eq!(write(&ds, w, &l), vec![("hgv:lanes".to_string(), None)]);
    }
}
