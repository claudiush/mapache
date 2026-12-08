use mapache_core::{DataSet, OsmType};

pub struct Fetched {
    pub current: DataSet,
    pub base: DataSet,
}

fn get(url: &str) -> Result<Option<String>, String> {
    let (status, body) = crate::http::status_body(crate::http::status_agent().get(url).call(), 256 << 20, "cannot reach the server")?;
    match status {
        200 => Ok(Some(body)),
        404 | 410 => Ok(None),
        s => Err(crate::http::refused("conflicts", s, &body, &[])),
    }
}

fn merge_xml(into: &mut DataSet, xml: &str) -> Result<(), String> {
    let (ds, _) = crate::osm_xml::read(xml.as_bytes())?;
    into.merge(&ds);
    Ok(())
}

fn plural(t: OsmType) -> &'static str {
    match t {
        OsmType::Node => "nodes",
        OsmType::Way => "ways",
        OsmType::Relation => "relations",
    }
}

pub fn fetch(api: &str, objects: &[(OsmType, i64, u32)]) -> Result<Fetched, String> {
    let mut current = DataSet::new();
    for t in [OsmType::Node, OsmType::Way, OsmType::Relation] {
        let ids: Vec<i64> = objects.iter().filter(|o| o.0 == t && o.1 > 0).map(|o| o.1).collect();
        for chunk in ids.chunks(250) {
            let list = chunk.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
            match get(&format!("{api}/{}?{}={list}", plural(t), plural(t)))? {
                Some(xml) => merge_xml(&mut current, &xml)?,
                None => {
                    for id in chunk {
                        if let Some(xml) = get(&format!("{api}/{}/{id}", t.name()))? {
                            merge_xml(&mut current, &xml)?;
                        }
                    }
                }
            }
        }
    }
    current.finish_load();
    let mut base = DataSet::new();
    for &(t, id, local) in objects {
        let server = match t {
            OsmType::Node => current.find_node(id).map(mapache_core::Prim::Node),
            OsmType::Way => current.find_way(id).map(mapache_core::Prim::Way),
            OsmType::Relation => current.find_relation(id).map(mapache_core::Prim::Relation),
        };
        let Some(sp) = server else { continue };
        let server_version = current.meta(sp).version;
        if server_version <= local {
            continue;
        }
        if local > 0
            && let Some(xml) = get(&format!("{api}/{}/{id}/{local}", t.name()))?
        {
            merge_xml(&mut base, &xml)?;
        }
        if t == OsmType::Way && !current.meta(sp).is_deleted()
            && let Some(xml) = get(&format!("{api}/way/{id}/full"))?
        {
            merge_xml(&mut current, &xml)?;
        }
    }
    base.finish_load();
    Ok(Fetched { current, base })
}
