use std::path::{Path, PathBuf};

const OSM: &str = r#"<?xml version='1.0' encoding='UTF-8'?>
<osm version="0.6" generator="test">
  <node id="1" version="7" timestamp="2024-03-05T10:20:30Z" changeset="150000123" user="Ana &amp; Co" uid="42" lat="19.4326000" lon="-99.1332000">
    <tag k="amenity" v="bench"/>
    <tag k="name" v="Banca &lt;la &quot;grande&quot;&gt;"/>
  </node>
  <node id="2" version="1" timestamp="2010-01-01T00:00:00Z" changeset="3" user="b" uid="2" lat="19.4327000" lon="-99.1333000"/>
  <node id="3" version="16000000" timestamp="2099-12-31T23:59:59Z" changeset="4000000000" user="c" uid="3" lat="-33.8688000" lon="151.2093000"/>
  <way id="10" version="2" timestamp="2024-03-05T10:20:31Z" changeset="150000123" user="Ana &amp; Co" uid="42">
    <nd ref="1"/>
    <nd ref="2"/>
    <tag k="highway" v="footway"/>
    <tag k="footway" v="sidewalk"/>
  </way>
  <relation id="100" version="3" timestamp="2024-03-05T10:20:32Z" changeset="150000123" user="Ana &amp; Co" uid="42">
    <member type="way" ref="10" role="outer"/>
    <member type="node" ref="3" role=""/>
    <tag k="type" v="multipolygon"/>
  </relation>
</osm>
"#;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mapache-roundtrip-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn save(path: &Path) -> String {
    let (ds, _) = mapache_io::read_file(path).unwrap();
    let mut out = Vec::new();
    mapache_io::osm_xml::write(&ds, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn saving_keeps_everything() {
    let src = temp("in.osm");
    std::fs::write(&src, OSM).unwrap();
    let first = save(&src);
    for kept in [
        r#"timestamp="2024-03-05T10:20:30Z""#,
        r#"version="16000000""#,
        r#"timestamp="2099-12-31T23:59:59Z""#,
        r#"changeset="4000000000""#,
        r#"uid="42" user="Ana &amp; Co""#,
        r#"uid="3" user="c""#,
        r#"v="Banca &lt;la &quot;grande&quot;&gt;""#,
        r#"<member type="way" ref="10" role="outer" />"#,
        r#"<nd ref="2" />"#,
        r#"lat="-33.8688" lon="151.2093""#,
    ] {
        assert!(first.contains(kept), "{kept} not in:\n{first}");
    }
    let again = temp("again.osm");
    std::fs::write(&again, &first).unwrap();
    assert_eq!(save(&again), first);
    let _ = std::fs::remove_dir_all(src.parent().unwrap());
}
