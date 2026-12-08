use std::collections::BTreeMap;

use mapache_core::{OsmType, Prim};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Version {
    pub version: u32,
    pub changeset: u64,
    pub user: String,
    pub timestamp: i64,
    pub visible: bool,
    pub tags: BTreeMap<String, String>,
    pub geometry: String,
}

fn elements(xml: &str, kind: &str) -> Vec<String> {
    let open = format!("<{kind} ");
    let close = format!("</{kind}>");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let tail = &rest[i..];
        let Some(gt) = tail.find('>') else { break };
        let end = if tail[..gt].ends_with('/') {
            gt + 1
        } else {
            match tail.find(&close) {
                Some(j) => j + close.len(),
                None => break,
            }
        };
        out.push(format!("<osm>{}</osm>", &tail[..end]));
        rest = &tail[end..];
    }
    out
}

pub fn parse(xml: &str, kind: OsmType) -> Result<Vec<Version>, String> {
    let mut out = Vec::new();
    for el in elements(xml, kind.name()) {
        let (ds, _) = crate::osm_xml::read(el.as_bytes())?;
        let p = match kind {
            OsmType::Node => ds.node_indices().next().map(Prim::Node),
            OsmType::Way => ds.way_indices().find(|&w| !ds.way(w).meta.is_incomplete()).map(Prim::Way),
            OsmType::Relation => ds.relation_indices().find(|&r| !ds.relation(r).meta.is_incomplete()).map(Prim::Relation),
        };
        let Some(p) = p else { continue };
        let m = ds.meta(p);
        let geometry = match p {
            Prim::Node(n) => {
                let c = ds.coord(n);
                if m.is_deleted() {
                    String::new()
                } else {
                    format!("{:.7}, {:.7}", c.lat(), c.lon())
                }
            }
            Prim::Way(w) => ds.way(w).nodes.iter().map(|&n| ds.node(n).meta.id.to_string()).collect::<Vec<_>>().join(" "),
            Prim::Relation(r) => ds.relation(r).members.iter().map(|mm| format!("{}:{}", ds.osm_id(mm.prim), ds.str(mm.role))).collect::<Vec<_>>().join(" "),
        };
        out.push(Version {
            version: m.version,
            changeset: m.changeset as u64,
            user: ds.str(m.user).to_string(),
            timestamp: m.timestamp,
            visible: !m.is_deleted(),
            tags: ds.tag_vec(p).into_iter().collect(),
            geometry,
        });
    }
    out.sort_by_key(|v| v.version);
    Ok(out)
}

pub fn fetch(api: &str, kind: OsmType, id: i64) -> Result<Vec<Version>, String> {
    let url = format!("{api}/{}/{id}/history", kind.name());
    let (status, body) = crate::http::status_body(crate::http::status_agent().get(&url).call(), 64 << 20, "history")?;
    match status {
        200 => parse(&body, kind),
        s => Err(crate::http::refused("history", s, &body, &[(404, "not on the server (new, or from another server)")])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        let xml = r#"<osm version="0.6">
 <node id="5" visible="true" version="1" changeset="10" timestamp="2020-01-01T00:00:00Z" user="ana" uid="1" lat="1.0" lon="2.0">
  <tag k="amenity" v="bench"/>
 </node>
 <node id="5" visible="true" version="2" changeset="11" timestamp="2021-01-01T00:00:00Z" user="bo" uid="2" lat="1.0" lon="2.0">
  <tag k="amenity" v="bench"/>
  <tag k="backrest" v="yes"/>
 </node>
 <node id="5" visible="false" version="3" changeset="12" timestamp="2022-01-01T00:00:00Z" user="cy" uid="3"/>
</osm>"#;
        let v = parse(xml, OsmType::Node).unwrap();
        assert_eq!(v.len(), 3);
        assert_eq!((v[1].user.as_str(), v[1].changeset), ("bo", 11));
        assert_eq!(v[1].tags.get("backrest").map(String::as_str), Some("yes"));
        assert!(!v[2].visible && v[2].tags.is_empty());
        let w = parse(r#"<osm><way id="9" version="1" changeset="1" user="a"><nd ref="1"/><nd ref="2"/><tag k="highway" v="path"/></way></osm>"#, OsmType::Way).unwrap();
        assert_eq!(w[0].geometry, "1 2");
    }
}
