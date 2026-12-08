use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use mapache_core::{BBox, DataSet, LatLon, Prim};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde_json::Value;

use crate::proj::{parse_wkt, Crs};

#[derive(Clone, Debug, PartialEq)]
pub enum Geometry {
    Point(LatLon),
    Line(Vec<LatLon>),
    Polygon(Vec<Vec<LatLon>>),
}

#[derive(Clone, Debug, Default)]
pub struct Feature {
    pub parts: Vec<Geometry>,
    pub properties: Vec<(String, String)>,
}

impl Feature {
    pub fn label(&self) -> String {
        const KEYS: [&str; 6] = ["name", "nombre", "nom", "title", "label", "id"];
        self.properties
            .iter()
            .find(|(k, _)| KEYS.contains(&k.to_ascii_lowercase().as_str()))
            .or_else(|| self.properties.first())
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    pub fn bbox(&self) -> BBox {
        let mut b = BBox::EMPTY;
        for g in &self.parts {
            match g {
                Geometry::Point(p) => b.extend(*p),
                Geometry::Line(l) => l.iter().for_each(|p| b.extend(*p)),
                Geometry::Polygon(rings) => rings.iter().flatten().for_each(|p| b.extend(*p)),
            }
        }
        b
    }

    pub fn contains(&self, p: LatLon) -> bool {
        self.parts.iter().any(|g| match g {
            Geometry::Polygon(rings) => rings.first().is_some_and(|o| mapache_core::geo::ring_contains(o, p)) && !rings[1..].iter().any(|h| mapache_core::geo::ring_contains(h, p)),
            _ => false,
        })
    }

    pub fn outer_rings(&self) -> Vec<&[LatLon]> {
        self.parts
            .iter()
            .filter_map(|g| if let Geometry::Polygon(r) = g { r.first().map(|v| v.as_slice()) } else { None })
            .collect()
    }

    pub fn lines(&self) -> Vec<&[LatLon]> {
        self.parts
            .iter()
            .flat_map(|g| match g {
                Geometry::Line(l) => vec![l.as_slice()],
                Geometry::Polygon(rings) => rings.iter().map(|r| r.as_slice()).collect(),
                Geometry::Point(_) => vec![],
            })
            .filter(|l| l.len() >= 2)
            .collect()
    }

    pub fn is_area(&self) -> bool {
        self.parts.iter().any(|g| matches!(g, Geometry::Polygon(_)))
    }
}

#[derive(Clone, Debug, Default)]
pub struct VectorLayer {
    pub features: Vec<Feature>,
    pub warnings: Vec<String>,
}

impl VectorLayer {
    pub fn bbox(&self) -> BBox {
        let mut b = BBox::EMPTY;
        for f in &self.features {
            b.union(&f.bbox());
        }
        b
    }
}

pub fn read_vector(path: &Path) -> Result<VectorLayer, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    let layer = match ext.as_str() {
        "geojson" | "json" => {
            let s = std::fs::read_to_string(path).map_err(err)?;
            read_geojson(&s)?
        }
        "kml" => {
            let s = std::fs::read_to_string(path).map_err(err)?;
            read_kml(&s)?
        }
        "kmz" => {
            let mut zip = zip::ZipArchive::new(BufReader::new(File::open(path).map_err(err)?)).map_err(|e| e.to_string())?;
            let name = (0..zip.len())
                .filter_map(|i| zip.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
                .find(|n| n.to_ascii_lowercase().ends_with(".kml"))
                .ok_or("the KMZ has no .kml inside")?;
            let s = crate::read_capped(zip.by_name(&name).map_err(|e| e.to_string())?, 512 << 20, &name)?;
            read_kml(&s)?
        }
        "shp" => read_shapefile(path)?,
        "gpx" => {
            let s = std::fs::read_to_string(path).map_err(err)?;
            read_gpx(&s)?
        }
        "osm" => from_osm(&crate::osm_xml::read_file(path)?.0),
        other => return Err(format!("unsupported reference layer format: .{other} (use GeoJSON, KML, KMZ, Shapefile, GPX or OSM)")),
    };
    if layer.features.is_empty() {
        return Err("the file has no features".into());
    }
    Ok(layer)
}

pub fn from_osm(ds: &DataSet) -> VectorLayer {
    let props = |p: Prim| ds.tag_vec(p);
    let ring = |nodes: &[mapache_core::NodeIdx]| nodes.iter().map(|&n| ds.coord(n)).collect::<Vec<_>>();
    let mut features = Vec::new();
    let mut in_area = std::collections::HashSet::new();
    for r in ds.relation_indices().filter(|&r| ds.is_live(Prim::Relation(r)) && mapache_core::multipolygon::is_multipolygon(ds, r)) {
        let polygons = mapache_core::multipolygon::placed_polygons(ds, r);
        if polygons.is_empty() {
            continue;
        }
        for m in &ds.relation(r).members {
            if let Prim::Way(w) = m.prim
                && ds.tags(m.prim).is_empty()
            {
                in_area.insert(w);
            }
        }
        let parts = polygons.iter().map(|(outer, holes)| Geometry::Polygon(std::iter::once(outer).chain(holes).map(|r| ring(r)).collect())).collect();
        features.push(Feature { parts, properties: props(Prim::Relation(r)) });
    }
    for w in ds.way_indices().filter(|&w| ds.is_live(Prim::Way(w)) && !in_area.contains(&w)) {
        let way = ds.way(w);
        if way.nodes.len() < 2 {
            continue;
        }
        if !way.nodes.iter().all(|&n| ds.is_placed(n)) {
            let parts: Vec<Geometry> = way.nodes.split(|&n| !ds.is_placed(n)).filter(|s| s.len() >= 2).map(|s| Geometry::Line(ring(s))).collect();
            if !parts.is_empty() {
                features.push(Feature { parts, properties: props(Prim::Way(w)) });
            }
            continue;
        }
        let pts = ring(&way.nodes);
        let closed = mapache_core::is_ring(&pts);
        let g = if closed { Geometry::Polygon(vec![pts]) } else { Geometry::Line(pts) };
        features.push(Feature { parts: vec![g], properties: props(Prim::Way(w)) });
    }
    for n in ds.node_indices().filter(|&n| ds.is_live(Prim::Node(n)) && !ds.tags(Prim::Node(n)).is_empty()) {
        features.push(Feature { parts: vec![Geometry::Point(ds.coord(n))], properties: props(Prim::Node(n)) });
    }
    VectorLayer { features, warnings: Vec::new() }
}

fn ll_json(v: &Value, crs: &Crs) -> Option<LatLon> {
    let a = v.as_array()?;
    let (x, y) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
    let (lat, lon) = crs.to_latlon(x, y);
    Some(LatLon::from_degrees(lat, lon))
}

fn line_json(v: &Value, crs: &Crs) -> Vec<LatLon> {
    v.as_array().map(|a| a.iter().filter_map(|p| ll_json(p, crs)).collect()).unwrap_or_default()
}

fn geom_json(g: &Value, crs: &Crs, out: &mut Vec<Geometry>) {
    let c = &g["coordinates"];
    match g["type"].as_str().unwrap_or("") {
        "Point" => out.extend(ll_json(c, crs).map(Geometry::Point)),
        "MultiPoint" => out.extend(line_json(c, crs).into_iter().map(Geometry::Point)),
        "LineString" => out.push(Geometry::Line(line_json(c, crs))),
        "MultiLineString" => out.extend(c.as_array().into_iter().flatten().map(|l| Geometry::Line(line_json(l, crs)))),
        "Polygon" => out.push(Geometry::Polygon(c.as_array().into_iter().flatten().map(|r| line_json(r, crs)).collect())),
        "MultiPolygon" => out.extend(
            c.as_array()
                .into_iter()
                .flatten()
                .map(|p| Geometry::Polygon(p.as_array().into_iter().flatten().map(|r| line_json(r, crs)).collect())),
        ),
        "GeometryCollection" => g["geometries"].as_array().into_iter().flatten().for_each(|x| geom_json(x, crs, out)),
        _ => {}
    }
}

fn props_json(p: &Value) -> Vec<(String, String)> {
    p.as_object()
        .map(|o| {
            o.iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

pub fn read_geojson(s: &str) -> Result<VectorLayer, String> {
    let v: Value = serde_json::from_str(s).map_err(|e| format!("GeoJSON: {e}"))?;
    let mut layer = VectorLayer::default();
    let crs_name = v["crs"]["properties"]["name"].as_str().unwrap_or("");
    let crs = if crs_name.contains("3857") || crs_name.contains("900913") {
        Crs::WebMercator
    } else if crs_name.is_empty() || crs_name.contains("4326") || crs_name.contains("CRS84") {
        Crs::Geographic
    } else {
        return Err(format!("GeoJSON in an unsupported CRS ({crs_name}); use WGS84"));
    };
    let mut add = |f: &Value| {
        let mut parts = Vec::new();
        geom_json(&f["geometry"], &crs, &mut parts);
        if !parts.is_empty() {
            layer.features.push(Feature { parts, properties: props_json(&f["properties"]) });
        }
    };
    match v["type"].as_str() {
        Some("FeatureCollection") => v["features"].as_array().into_iter().flatten().for_each(&mut add),
        Some("Feature") => add(&v),
        Some(_) => add(&serde_json::json!({ "geometry": v })),
        None => return Err("not a GeoJSON object".into()),
    }
    Ok(layer)
}

fn kml_coords(text: &str) -> Vec<LatLon> {
    text.split_whitespace()
        .filter_map(|t| {
            let mut it = t.split(',');
            let lon: f64 = it.next()?.parse().ok()?;
            let lat: f64 = it.next()?.parse().ok()?;
            Some(LatLon::from_degrees(lat, lon))
        })
        .collect()
}

pub fn read_gpx(s: &str) -> Result<VectorLayer, String> {
    let mut r = Reader::from_str(s);
    let mut layer = VectorLayer::default();
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut props: Vec<(String, String)> = Vec::new();
    let mut seg: Vec<LatLon> = Vec::new();
    let mut parts: Vec<Geometry> = Vec::new();
    let mut point: Option<LatLon> = None;
    let mut times: (Option<String>, Option<String>) = (None, None);
    let latlon = |e: &quick_xml::events::BytesStart| -> Option<LatLon> {
        let mut lat = None;
        let mut lon = None;
        for a in e.attributes().flatten() {
            match a.key.local_name().as_ref() {
                "lat" => lat = a.value.parse::<f64>().ok(),
                "lon" => lon = a.value.parse::<f64>().ok(),
                _ => {}
            }
        }
        Some(LatLon::from_degrees(lat?, lon?))
    };
    loop {
        let ev = r.read_event().map_err(|e| format!("GPX: {e}"))?;
        let (e, empty) = match &ev {
            Event::Start(e) => (Some(e.clone()), false),
            Event::Empty(e) => (Some(e.clone()), true),
            _ => (None, false),
        };
        if let Some(e) = e {
            let name = e.local_name().as_ref().to_string();
            match name.as_str() {
                "trk" | "rte" => {
                    props.clear();
                    parts.clear();
                    times = (None, None);
                }
                "trkseg" => seg.clear(),
                "trkpt" | "rtept" => {
                    if let Some(p) = latlon(&e) {
                        seg.push(p);
                    }
                }
                "wpt" => {
                    props.clear();
                    point = latlon(&e);
                    if empty
                        && let Some(p) = point.take()
                    {
                        layer.features.push(Feature { parts: vec![Geometry::Point(p)], properties: Vec::new() });
                    }
                }
                _ => {}
            }
            if !empty {
                stack.push(name);
                text.clear();
            }
            continue;
        }
        match ev {
            Event::Text(t) => text.push_str(&t),
            Event::CData(t) => text.push_str(&t),
            Event::GeneralRef(e) => text.push_str(&crate::osm_xml::general_ref(&e)),
            Event::End(_) => {
                let name = stack.pop().unwrap_or_default();
                let parent = stack.last().map(String::as_str).unwrap_or("");
                match name.as_str() {
                    "name" | "desc" | "type" | "ele" if matches!(parent, "trk" | "rte" | "wpt") => {
                        props.push((name.clone(), text.trim().to_string()));
                    }
                    "time" if parent == "trkpt" => {
                        if times.0.is_none() {
                            times.0 = Some(text.trim().to_string());
                        }
                        times.1 = Some(text.trim().to_string());
                    }
                    "time" if parent == "wpt" => props.push(("time".into(), text.trim().to_string())),
                    "trkseg" if seg.len() >= 2 => parts.push(Geometry::Line(std::mem::take(&mut seg))),
                    "trk" | "rte" => {
                        if name == "rte" && seg.len() >= 2 {
                            parts.push(Geometry::Line(std::mem::take(&mut seg)));
                        }
                        if !parts.is_empty() {
                            let mut properties = std::mem::take(&mut props);
                            if let (Some(a), Some(b)) = (&times.0, &times.1) {
                                properties.push(("start".into(), a.clone()));
                                properties.push(("end".into(), b.clone()));
                            }
                            layer.features.push(Feature { parts: std::mem::take(&mut parts), properties });
                        }
                    }
                    "wpt" => {
                        if let Some(p) = point.take() {
                            layer.features.push(Feature { parts: vec![Geometry::Point(p)], properties: std::mem::take(&mut props) });
                        }
                    }
                    _ => {}
                }
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(layer)
}

pub fn read_kml(s: &str) -> Result<VectorLayer, String> {
    let mut r = Reader::from_str(s);
    let mut layer = VectorLayer::default();
    let mut stack: Vec<String> = Vec::new();
    let mut feature: Option<Feature> = None;
    let mut rings: Vec<Vec<LatLon>> = Vec::new();
    let mut data_name = String::new();
    let mut text = String::new();
    loop {
        match r.read_event().map_err(|e| format!("KML: {e}"))? {
            Event::Start(e) => {
                let name = e.local_name().as_ref().to_string();
                match name.as_str() {
                    "Placemark" => feature = Some(Feature::default()),
                    "Polygon" => rings.clear(),
                    "Data" | "SimpleData" => {
                        data_name = crate::osm_xml::attr(&e, "name").unwrap_or_default();
                    }
                    _ => {}
                }
                stack.push(name);
                text.clear();
            }
            Event::Text(t) => text.push_str(&t),
            Event::CData(t) => text.push_str(&t),
            Event::GeneralRef(e) => text.push_str(&crate::osm_xml::general_ref(&e)),
            Event::End(_) => {
                let name = stack.pop().unwrap_or_default();
                let parent = stack.last().map(String::as_str).unwrap_or("");
                if let Some(f) = feature.as_mut() {
                    match name.as_str() {
                        "coordinates" => {
                            let pts = kml_coords(&text);
                            let geom_kind = stack.iter().rev().find(|n| matches!(n.as_str(), "Point" | "LineString" | "LinearRing"));
                            match geom_kind.map(String::as_str) {
                                Some("Point") => f.parts.extend(pts.first().copied().map(Geometry::Point)),
                                Some("LineString") => f.parts.push(Geometry::Line(pts)),
                                Some("LinearRing") => {
                                    if stack.iter().any(|n| n == "outerBoundaryIs") {
                                        rings.insert(0, pts);
                                    } else {
                                        rings.push(pts);
                                    }
                                }
                                _ => {}
                            }
                        }
                        "Polygon" => f.parts.push(Geometry::Polygon(std::mem::take(&mut rings))),
                        "name" if parent == "Placemark" => f.properties.insert(0, ("name".into(), text.trim().to_string())),
                        "value" if parent == "Data" => f.properties.push((data_name.clone(), text.trim().to_string())),
                        "SimpleData" => f.properties.push((data_name.clone(), text.trim().to_string())),
                        "Placemark" => {
                            let f = feature.take().unwrap();
                            if !f.parts.is_empty() {
                                layer.features.push(f);
                            }
                        }
                        _ => {}
                    }
                }
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(layer)
}

fn field_text(v: &shapefile::dbase::FieldValue) -> Option<String> {
    use shapefile::dbase::FieldValue::*;
    Some(match v {
        Character(Some(s)) | Memo(s) => s.trim().to_string(),
        Numeric(Some(n)) => n.to_string(),
        Float(Some(n)) => n.to_string(),
        Integer(n) => n.to_string(),
        Double(n) => n.to_string(),
        Logical(Some(b)) => b.to_string(),
        Character(None) | Numeric(None) | Float(None) | Logical(None) => return None,
        other => format!("{other:?}"),
    })
}

pub fn read_shapefile(path: &Path) -> Result<VectorLayer, String> {
    let mut layer = VectorLayer::default();
    let prj = path.with_extension("prj");
    let crs = match std::fs::read_to_string(&prj) {
        Ok(wkt) => parse_wkt(&wkt)?,
        Err(_) => {
            layer.warnings.push("no .prj file: coordinates assumed to be WGS84 longitude/latitude".into());
            Crs::Geographic
        }
    };
    let mut reader = shapefile::Reader::from_path(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let pt = |x: f64, y: f64| {
        let (lat, lon) = crs.to_latlon(x, y);
        LatLon::from_degrees(lat, lon)
    };
    macro_rules! points {
        ($v:expr) => {
            $v.iter().map(|p| pt(p.x, p.y)).collect::<Vec<_>>()
        };
    }
    macro_rules! polygon {
        ($poly:expr, $parts:expr) => {{
            let mut current: Vec<Vec<LatLon>> = Vec::new();
            for ring in $poly.rings() {
                match ring {
                    shapefile::PolygonRing::Outer(pts) => {
                        if !current.is_empty() {
                            $parts.push(Geometry::Polygon(std::mem::take(&mut current)));
                        }
                        current.push(points!(pts));
                    }
                    shapefile::PolygonRing::Inner(pts) => current.push(points!(pts)),
                }
            }
            if !current.is_empty() {
                $parts.push(Geometry::Polygon(current));
            }
        }};
    }
    for item in reader.iter_shapes_and_records() {
        let (shape, record) = item.map_err(|e| format!("{}: {e}", path.display()))?;
        let mut parts = Vec::new();
        use shapefile::Shape::*;
        match shape {
            Point(p) => parts.push(Geometry::Point(pt(p.x, p.y))),
            PointM(p) => parts.push(Geometry::Point(pt(p.x, p.y))),
            PointZ(p) => parts.push(Geometry::Point(pt(p.x, p.y))),
            Multipoint(m) => parts.extend(m.points().iter().map(|p| Geometry::Point(pt(p.x, p.y)))),
            Polyline(l) => parts.extend(l.parts().iter().map(|p| Geometry::Line(points!(p)))),
            PolylineM(l) => parts.extend(l.parts().iter().map(|p| Geometry::Line(points!(p)))),
            PolylineZ(l) => parts.extend(l.parts().iter().map(|p| Geometry::Line(points!(p)))),
            Polygon(p) => polygon!(p, parts),
            PolygonM(p) => polygon!(p, parts),
            PolygonZ(p) => polygon!(p, parts),
            _ => {}
        }
        if parts.is_empty() {
            continue;
        }
        let properties = record.into_iter().filter_map(|(k, v)| field_text(&v).map(|t| (k, t))).collect();
        layer.features.push(Feature { parts, properties });
    }
    Ok(layer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_in_a_hole_is_outside() {
        let sq = |a: f64, b: f64| vec![(a, a), (a, b), (b, b), (b, a)].into_iter().map(|(la, lo)| LatLon::from_degrees(la, lo)).collect::<Vec<_>>();
        let f = Feature { parts: vec![Geometry::Polygon(vec![sq(0.0, 10.0), sq(4.0, 6.0)])], properties: vec![] };
        assert!(f.contains(LatLon::from_degrees(2.0, 2.0)));
        assert!(!f.contains(LatLon::from_degrees(5.0, 5.0)), "in the hole");
        assert!(!f.contains(LatLon::from_degrees(20.0, 20.0)));
    }

    pub(crate) const TM_TASK: &str = r#"<?xml version='1.0' encoding='utf8'?>
<osm version="0.6" upload="never" creator="HOT Tasking Manager"><way id="-1" action="modify" visible="true"><nd ref="-1" /><nd ref="-2" /><nd ref="-3" /><nd ref="-4" /><nd ref="-5" /></way><node action="modify" visible="true" id="-1" lon="40.418701" lat="-10.800933" /><node action="modify" visible="true" id="-2" lon="40.424194" lat="-10.800933" /><node action="modify" visible="true" id="-3" lon="40.424194" lat="-10.795537" /><node action="modify" visible="true" id="-4" lon="40.418701" lat="-10.795537" /><node action="modify" visible="true" id="-5" lon="40.418701" lat="-10.800933" /></osm>"#;

    #[test]
    fn osm_data_as_features() {
        let (ds, _) = crate::osm_xml::read(TM_TASK.as_bytes()).unwrap();
        assert!(ds.upload_never);
        let v = from_osm(&ds);
        assert_eq!(v.features.len(), 1);
        let rings = v.features[0].outer_rings();
        assert_eq!(rings.len(), 1);
        assert!(mapache_core::geo::ring_contains(rings[0], LatLon::from_degrees(-10.798, 40.421)));
        assert!(!mapache_core::geo::ring_contains(rings[0], LatLon::from_degrees(-10.79, 40.421)));
        let mut out = Vec::new();
        crate::osm_xml::write(&ds, &mut out).unwrap();
        assert!(String::from_utf8(out).unwrap().contains("upload='never'"));
    }

    #[test]
    fn multipolygons_and_boundaries_hold_each_hole_once() {
        let xml = r#"<osm version="0.6"><node id="1" version="1" lat="0" lon="0"/><node id="2" version="1" lat="0" lon="10"/><node id="3" version="1" lat="10" lon="10"/><node id="4" version="1" lat="10" lon="0"/><node id="5" version="1" lat="2" lon="2"/><node id="6" version="1" lat="2" lon="8"/><node id="7" version="1" lat="8" lon="8"/><node id="8" version="1" lat="8" lon="2"/><node id="9" version="1" lat="4" lon="4"/><node id="10" version="1" lat="4" lon="6"/><node id="11" version="1" lat="6" lon="6"/><node id="12" version="1" lat="6" lon="4"/><way id="1" version="1"><nd ref="1"/><nd ref="2"/><nd ref="3"/><nd ref="4"/><nd ref="1"/></way><way id="2" version="1"><nd ref="5"/><nd ref="6"/><nd ref="7"/><nd ref="8"/><nd ref="5"/></way><way id="3" version="1"><nd ref="9"/><nd ref="10"/><nd ref="11"/><nd ref="12"/><nd ref="9"/></way><way id="4" version="1"><nd ref="1"/><nd ref="2"/><nd ref="99"/></way><relation id="1" version="1"><member type="way" ref="1" role="outer"/><member type="way" ref="2" role="outer"/><member type="way" ref="3" role="inner"/><tag k="type" v="boundary"/><tag k="boundary" v="administrative"/></relation></osm>"#;
        let (ds, _) = crate::osm_xml::read(xml.as_bytes()).unwrap();
        let v = from_osm(&ds);
        let holes: usize = v.features.iter().flat_map(|f| &f.parts).map(|g| if let Geometry::Polygon(r) = g { r.len() - 1 } else { 0 }).sum();
        assert_eq!(holes, 1);
        let lines: Vec<usize> = v.features.iter().flat_map(|f| &f.parts).filter_map(|g| if let Geometry::Line(p) = g { Some(p.len()) } else { None }).collect();
        assert_eq!(lines, [2]);
    }

    #[test]
    fn gpx_tracks_routes_and_waypoints() {
        let gpx = r#"<?xml version="1.0"?><gpx version="1.1" xmlns="http://www.topografix.com/GPX/1/1">
<wpt lat="1.0" lon="2.0"><name>Spring</name><ele>120</ele></wpt>
<trk><name>Walk &amp; talk</name><trkseg>
 <trkpt lat="1.0" lon="2.0"><time>2024-01-01T10:00:00Z</time></trkpt>
 <trkpt lat="1.001" lon="2.001"><time>2024-01-01T10:05:00Z</time></trkpt>
</trkseg><trkseg><trkpt lat="1.002" lon="2.002"/><trkpt lat="1.003" lon="2.003"/></trkseg></trk>
<rte><name>Plan</name><rtept lat="0" lon="0"/><rtept lat="0" lon="1"/></rte>
</gpx>"#;
        let l = read_gpx(gpx).unwrap();
        assert_eq!(l.features.len(), 3);
        assert!(matches!(l.features[0].parts[0], Geometry::Point(_)));
        assert_eq!(l.features[0].properties[0], ("name".to_string(), "Spring".to_string()));
        assert_eq!(l.features[1].parts.len(), 2, "two segments");
        assert!(l.features[1].properties.contains(&("name".to_string(), "Walk & talk".to_string())));
        assert!(l.features[1].properties.iter().any(|(k, v)| k == "end" && v.ends_with("10:05:00Z")));
        assert!(matches!(&l.features[2].parts[0], Geometry::Line(v) if v.len() == 2));
    }

    #[test]
    fn geojson_feature_collection() {
        let s = r#"{"type":"FeatureCollection","features":[
          {"type":"Feature","properties":{"name":"Colonia Roma","pop":42},
           "geometry":{"type":"Polygon","coordinates":[[[-99.17,19.41],[-99.15,19.41],[-99.15,19.42],[-99.17,19.42],[-99.17,19.41]]]}},
          {"type":"Feature","properties":null,"geometry":{"type":"MultiPolygon","coordinates":[[[[0,0],[1,0],[1,1],[0,0]]],[[[2,2],[3,2],[3,3],[2,2]]]]}}
        ]}"#;
        let l = read_geojson(s).unwrap();
        assert_eq!(l.features.len(), 2);
        assert_eq!(l.features[0].label(), "Colonia Roma");
        assert!(l.features[0].properties.contains(&("pop".into(), "42".into())));
        assert_eq!(l.features[1].outer_rings().len(), 2);
        let b = l.features[0].bbox();
        assert!((b.min.lat() - 19.41).abs() < 1e-9 && (b.min.lon() + 99.17).abs() < 1e-9);
    }

    #[test]
    fn kml_polygon_with_hole_and_data() {
        let s = r#"<?xml version="1.0"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document>
          <Placemark><name>Centro</name>
            <ExtendedData><Data name="clave"><value>09015</value></Data><Data name="uso &amp; zona"><value>mixto</value></Data></ExtendedData>
            <Polygon><outerBoundaryIs><LinearRing><coordinates>
              -99.14,19.43,0 -99.13,19.43,0 -99.13,19.44,0 -99.14,19.44,0 -99.14,19.43,0
            </coordinates></LinearRing></outerBoundaryIs>
            <innerBoundaryIs><LinearRing><coordinates>-99.137,19.433 -99.136,19.433 -99.136,19.434 -99.137,19.433</coordinates></LinearRing></innerBoundaryIs>
            </Polygon></Placemark>
          <Placemark><name>Ruta</name><LineString><coordinates>-99.1,19.4 -99.2,19.5</coordinates></LineString></Placemark>
        </Document></kml>"#;
        let l = read_kml(s).unwrap();
        assert_eq!(l.features.len(), 2);
        assert_eq!(l.features[0].label(), "Centro");
        assert!(l.features[0].properties.contains(&("clave".into(), "09015".into())));
        assert!(l.features[0].properties.contains(&("uso & zona".into(), "mixto".into())), "a name's entities decoded");
        let Geometry::Polygon(rings) = &l.features[0].parts[0] else { panic!() };
        assert_eq!(rings.len(), 2);
        assert_eq!(rings[0].len(), 5);
        assert!(matches!(l.features[1].parts[0], Geometry::Line(_)));
    }

    #[test]
    fn shapefile_roundtrip_with_utm_prj() {
        let dir = std::env::temp_dir().join(format!("mapache-shp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shp = dir.join("zona.shp");
        let (e, n) = (486017.3309, 2148700.2198);
        let ring = vec![
            shapefile::Point::new(e, n),
            shapefile::Point::new(e, n + 100.0),
            shapefile::Point::new(e + 100.0, n + 100.0),
            shapefile::Point::new(e + 100.0, n),
            shapefile::Point::new(e, n),
        ];
        let poly = shapefile::Polygon::new(shapefile::PolygonRing::Outer(ring));
        let table = shapefile::dbase::TableWriterBuilder::new()
            .add_character_field("NOMBRE".try_into().unwrap(), 30);
        let mut w = shapefile::Writer::from_path(&shp, table).unwrap();
        let mut rec = shapefile::dbase::Record::default();
        rec.insert("NOMBRE".into(), shapefile::dbase::FieldValue::Character(Some("Zocalo".into())));
        w.write_shape_and_record(&poly, &rec).unwrap();
        drop(w);
        std::fs::write(dir.join("zona.prj"), r#"PROJCS["WGS_1984_UTM_Zone_14N",GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],PARAMETER["False_Northing",0.0],PARAMETER["Central_Meridian",-99.0],PARAMETER["Scale_Factor",0.9996],PARAMETER["Latitude_Of_Origin",0.0],UNIT["Meter",1.0]]"#).unwrap();
        let l = read_vector(&shp).unwrap();
        assert_eq!(l.features.len(), 1);
        assert_eq!(l.features[0].label(), "Zocalo");
        let b = l.features[0].bbox();
        assert!((b.min.lat() - 19.4326).abs() < 1e-6 && (b.min.lon() + 99.1332).abs() < 1e-6, "{b:?}");
        std::fs::remove_dir_all(dir).ok();
    }
}
