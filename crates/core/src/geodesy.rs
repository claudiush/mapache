use std::sync::OnceLock;

use geographiclib_rs::{DirectGeodesic, Geodesic, InverseGeodesic, PolygonArea, Winding};

use crate::geo::{project, unproject, EastNorth, LatLon};

pub const A: f64 = 6_378_137.0;
pub const F: f64 = 1.0 / 298.257_223_563;

fn wgs84() -> &'static Geodesic {
    static G: OnceLock<Geodesic> = OnceLock::new();
    G.get_or_init(Geodesic::wgs84)
}

pub fn distance(a: LatLon, b: LatLon) -> f64 {
    distance_deg((a.lat(), a.lon()), (b.lat(), b.lon()))
}

pub fn cumulative(line: &[LatLon]) -> Vec<f64> {
    let mut out = Vec::with_capacity(line.len());
    let mut d = 0.0;
    for (i, &p) in line.iter().enumerate() {
        if i > 0 {
            d += distance(line[i - 1], p);
        }
        out.push(d);
    }
    out
}

pub fn line_length(line: &[LatLon]) -> f64 {
    line.windows(2).map(|s| distance(s[0], s[1])).sum()
}

pub fn distance_deg(a: (f64, f64), b: (f64, f64)) -> f64 {
    wgs84().inverse(a.0, a.1, b.0, b.1)
}

pub fn inverse(a: LatLon, b: LatLon) -> (f64, f64) {
    let (s, azi1, _azi2, _a12): (f64, f64, f64, f64) = wgs84().inverse(a.lat(), a.lon(), b.lat(), b.lon());
    (s, azi1)
}

pub fn bearing(a: LatLon, b: LatLon) -> f64 {
    inverse(a, b).1.rem_euclid(360.0)
}

pub fn direct_deg(a: (f64, f64), azimuth: f64, s: f64) -> (f64, f64) {
    wgs84().direct(a.0, a.1, azimuth, s)
}

pub fn direct(a: LatLon, azimuth: f64, s: f64) -> LatLon {
    let (lat, lon) = direct_deg((a.lat(), a.lon()), azimuth, s);
    LatLon::from_degrees(lat, lon)
}

pub fn ring_area(ring: &[LatLon]) -> f64 {
    let pts = match ring {
        [first, .., last] if first == last => &ring[..ring.len() - 1],
        _ => ring,
    };
    if pts.len() < 3 {
        return 0.0;
    }
    ring_perimeter_area(pts.iter().copied()).1
}

pub fn ring_perimeter_area(pts: impl IntoIterator<Item = LatLon>) -> (f64, f64) {
    let mut pa = PolygonArea::new(wgs84(), Winding::CounterClockwise);
    for p in pts {
        pa.add_point(p.lat(), p.lon());
    }
    let (perimeter, area, _) = pa.compute(true);
    (perimeter, area.abs())
}

pub fn degree_lengths(lat: f64) -> (f64, f64) {
    let e2 = F * (2.0 - F);
    let (sin, cos) = lat.to_radians().sin_cos();
    let w = (1.0 - e2 * sin * sin).sqrt();
    let (m, n) = (A * (1.0 - e2) / (w * w * w), A / w);
    (m.to_radians(), (n * cos).to_radians())
}

pub fn mercator_scales(lat: f64) -> (f64, f64) {
    let (north, east) = degree_lengths(lat);
    let per_degree_east = A.to_radians();
    let cos = lat.to_radians().cos();
    (east / per_degree_east, north * cos / per_degree_east)
}

pub fn bbox_size(b: &crate::geo::BBox) -> (f64, f64) {
    let mid = (b.min.lat() + b.max.lat()) / 2.0;
    let width = (b.max.lon() - b.min.lon()) * degree_lengths(mid).1;
    let height = distance_deg((b.min.lat(), b.min.lon()), (b.max.lat(), b.min.lon()));
    (width, height)
}

pub fn segment_distance(p: LatLon, a: LatLon, b: LatLon) -> f64 {
    let flat = Flat::new(p);
    crate::plane::segment_distance([0.0, 0.0], flat.to_xy(a), flat.to_xy(b))
}

pub fn grown(b: &crate::geo::BBox, m: f64) -> crate::geo::BBox {
    let (north, east) = degree_lengths(b.min.lat().abs().max(b.max.lat().abs()));
    let (dlat, dlon) = (m / north, m / east.max(1.0));
    crate::geo::BBox::from_degrees(b.min.lat() - dlat, b.min.lon() - dlon, b.max.lat() + dlat, b.max.lon() + dlon)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flat {
    origin: (f64, f64),
    north: f64,
    east: f64,
}

impl Flat {
    pub fn new(origin: LatLon) -> Self {
        Self::at(origin.lat(), origin.lon())
    }

    pub fn at(lat: f64, lon: f64) -> Self {
        let (north, east) = degree_lengths(lat);
        Flat { origin: (lat, lon), north, east: east.max(1e-3) }
    }

    pub fn scales(&self) -> (f64, f64) {
        (self.north, self.east)
    }

    pub fn to_xy(&self, p: LatLon) -> [f64; 2] {
        self.to_xy_deg((p.lat(), p.lon()))
    }

    pub fn to_xy_deg(&self, p: (f64, f64)) -> [f64; 2] {
        [(p.1 - self.origin.1) * self.east, (p.0 - self.origin.0) * self.north]
    }

    pub fn to_deg(&self, xy: [f64; 2]) -> (f64, f64) {
        (self.origin.0 + xy[1] / self.north, self.origin.1 + xy[0] / self.east)
    }

    pub fn to_map(&self, xy: [f64; 2]) -> LatLon {
        let (lat, lon) = self.to_deg(xy);
        LatLon::from_degrees(lat, lon)
    }

    pub fn bbox_around(p: LatLon, r: f64) -> crate::geo::BBox {
        let f = Flat::new(p);
        let (dlat, dlon) = (r / f.north, r / f.east);
        crate::geo::BBox::from_degrees(p.lat() - dlat, p.lon() - dlon, p.lat() + dlat, p.lon() + dlon)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    origin: (f64, f64),
}

impl Plane {
    pub fn new(origin: LatLon) -> Self {
        Plane { origin: (origin.lat(), origin.lon()) }
    }

    pub fn at(lat: f64, lon: f64) -> Self {
        Plane { origin: (lat, lon) }
    }

    pub fn origin(&self) -> LatLon {
        LatLon::from_degrees(self.origin.0, self.origin.1)
    }

    pub fn to_plane(&self, p: LatLon) -> [f64; 2] {
        self.to_plane_deg((p.lat(), p.lon()))
    }

    pub fn to_plane_deg(&self, p: (f64, f64)) -> [f64; 2] {
        if p == self.origin {
            return [0.0, 0.0];
        }
        let (s, azi, _azi2, _a12): (f64, f64, f64, f64) = wgs84().inverse(self.origin.0, self.origin.1, p.0, p.1);
        let (sin, cos) = azi.to_radians().sin_cos();
        [s * sin, s * cos]
    }

    pub fn to_deg(&self, xy: [f64; 2]) -> (f64, f64) {
        let s = xy[0].hypot(xy[1]);
        if s == 0.0 {
            return self.origin;
        }
        let azi = xy[0].atan2(xy[1]).to_degrees();
        direct_deg(self.origin, azi, s)
    }

    pub fn to_plane_en(&self, p: EastNorth) -> [f64; 2] {
        self.to_plane_deg(unproject(p))
    }

    pub fn to_en(&self, xy: [f64; 2]) -> EastNorth {
        let (lat, lon) = self.to_deg(xy);
        project(lat, lon)
    }

    pub fn to_map(&self, xy: [f64; 2]) -> LatLon {
        let (lat, lon) = self.to_deg(xy);
        LatLon::from_degrees(lat, lon)
    }

    pub fn en(&self, p: LatLon) -> EastNorth {
        let [x, y] = self.to_plane(p);
        EastNorth::new(x, y)
    }

    pub fn ll(&self, p: EastNorth) -> LatLon {
        self.to_map([p.x, p.y])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_lengths_on_the_ellipsoid() {
        let o = LatLon::from_degrees(0.0, 0.0);
        assert!((distance(o, LatLon::from_degrees(0.0, 1.0)) - 111_319.490_793).abs() < 1e-3);
        assert!((distance(o, LatLon::from_degrees(1.0, 0.0)) - 110_574.388_558).abs() < 1e-3);
        let (_, azi) = inverse(o, LatLon::from_degrees(0.0, 0.001));
        assert!((azi - 90.0).abs() < 1e-9);
    }

    #[test]
    fn the_plane_there_and_back_at_any_latitude() {
        for lat in [0.0, 19.4326, -33.45, 45.0, 60.17, 78.2] {
            let plane = Plane::at(lat, -99.13);
            for xy in [[0.0, 0.0], [12.5, -3.25], [-850.0, 1200.0], [1999.0, 1999.0]] {
                let (la, lo) = plane.to_deg(xy);
                let back = plane.to_plane_deg((la, lo));
                assert!((back[0] - xy[0]).abs() < 1e-6 && (back[1] - xy[1]).abs() < 1e-6, "{lat}: {xy:?} → {back:?}");
            }
        }
    }

    #[test]
    fn the_plane_keeps_lengths_within_a_part_in_a_million() {
        for lat in [0.0, 19.4326, 45.0, 60.17, 78.2] {
            let plane = Plane::at(lat, 10.0);
            let pts: [[f64; 2]; 7] = [[-2000.0, 0.0], [2000.0, 0.0], [0.0, 2000.0], [0.0, -2000.0], [1400.0, 1400.0], [-1400.0, -1400.0], [350.0, -900.0]];
            for a in pts {
                for b in pts {
                    let flat = (a[0] - b[0]).hypot(a[1] - b[1]);
                    if flat == 0.0 {
                        continue;
                    }
                    let real = distance_deg(plane.to_deg(a), plane.to_deg(b));
                    assert!(((real - flat) / flat).abs() < 1e-6, "{lat}: {a:?}–{b:?} {flat} vs {real}");
                }
            }
        }
    }

    #[test]
    fn a_rectangle_built_on_the_plane_measures_true() {
        let plane = Plane::at(19.4443, -99.1668);
        let (s, c) = 25f64.to_radians().sin_cos();
        let turn = |p: [f64; 2]| [p[0] * c - p[1] * s, p[0] * s + p[1] * c];
        let ring: Vec<LatLon> = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]].iter().map(|&p| plane.to_map(turn(p))).collect();
        assert!((distance(ring[0], ring[1]) - 100.0).abs() < 0.02);
        assert!((distance(ring[1], ring[2]) - 50.0).abs() < 0.02);
        assert!((ring_area(&ring) - 5000.0).abs() < 2.0, "{}", ring_area(&ring));
        let mut closed = ring.clone();
        closed.push(ring[0]);
        closed.reverse();
        assert!((ring_area(&closed) - ring_area(&ring)).abs() < 1e-6);
    }

    #[test]
    fn local_scales_match_the_geodesics() {
        for lat in [0.0, 19.4326, -45.0, 60.17, 78.2] {
            let (north, east) = degree_lengths(lat);
            let o = (lat, 3.0);
            let n = distance_deg(o, (lat + 1e-4, 3.0)) / 1e-4;
            let e = distance_deg(o, (lat, 3.0 + 1e-4)) / 1e-4;
            assert!((n - north).abs() / north < 1e-6 && (e - east).abs() / east < 1e-6, "{lat}: {n} {north} {e} {east}");
            let (se, sn) = mercator_scales(lat);
            let p = project(lat, 3.0);
            let ge = distance_deg(o, unproject(EastNorth::new(p.x + 1.0, p.y)));
            let gn = distance_deg(o, unproject(EastNorth::new(p.x, p.y + 1.0)));
            assert!((ge - se).abs() < 1e-6 && (gn - sn).abs() < 1e-6, "{lat}: {ge} {se} {gn} {sn}");
        }
        let (n, e) = degree_lengths(0.0);
        assert!((n - 110_574.3).abs() < 1.0 && (e - 111_319.5).abs() < 0.1, "{n} {e}");
    }

    #[test]
    fn flat_is_true_near_its_origin() {
        let f = Flat::at(45.0, 7.0);
        for xy in [[100.0, 0.0], [0.0, 100.0], [-70.0, 70.0]] {
            let d = distance_deg((45.0, 7.0), f.to_deg(xy));
            let want = xy[0].hypot(xy[1]);
            assert!((d - want).abs() < 2e-3, "{xy:?}: {d} {want}");
            let back = f.to_xy_deg(f.to_deg(xy));
            assert!((back[0] - xy[0]).abs() < 1e-9 && (back[1] - xy[1]).abs() < 1e-9);
        }
    }

    #[test]
    fn nearness_and_grown_boxes_on_the_ground() {
        let (a, b) = (LatLon::from_degrees(60.0, 10.0), LatLon::from_degrees(60.001, 10.0));
        let p = LatLon::from_degrees(60.0005, 10.0 + 5.0 / degree_lengths(60.0005).1);
        assert!((segment_distance(p, a, b) - 5.0).abs() < 0.01, "{}", segment_distance(p, a, b));
        let g = grown(&crate::geo::BBox::from_degrees(59.0, 10.0, 61.0, 11.0), 100.0);
        let east = distance_deg((61.0, 11.0), (61.0, g.max.lon()));
        assert!(east >= 99.99 && distance_deg((61.0, 11.0), (g.max.lat(), 11.0)) >= 99.99, "{east}");
    }

    #[test]
    fn web_mercator_builds_off_true() {
        let lat: f64 = 19.4326;
        let o = LatLon::from_degrees(lat, -99.13);
        let k = 1.0 / lat.to_radians().cos();
        let e = o.project();
        let north = LatLon::from_en(crate::geo::EastNorth::new(e.x, e.y + 10.0 * k));
        let east = LatLon::from_en(crate::geo::EastNorth::new(e.x + 10.0 * k, e.y));
        let (n, ea) = (distance(o, north), distance(o, east));
        assert!((n - 9.944).abs() < 0.01, "north {n}");
        assert!((ea - 10.004).abs() < 0.01, "east {ea}");
    }
}
