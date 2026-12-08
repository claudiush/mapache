use mapache_render::mapcss::Style;

#[test]
#[ignore]
fn josm_styles_load() {
    let Some(dir) = std::env::var_os("MAPACHE_STYLES_DIR") else { return };
    let mut stack = vec![std::path::PathBuf::from(dir)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "mapcss") {
                let src = std::fs::read_to_string(&p).unwrap_or_default();
                match Style::parse(&src) {
                    Ok(s) => {
                        eprintln!("{:50} {:5} rules {:5} skipped", p.file_name().unwrap().to_string_lossy(), s.rule_count(), s.skipped);
                        let mut why: Vec<(usize, String)> = Vec::new();
                        for w in &s.warnings {
                            let w = w.split_once(": ").map(|x| x.1).unwrap_or(w).to_string();
                            match why.iter_mut().find(|(_, x)| *x == w) {
                                Some(e) => e.0 += 1,
                                None => why.push((1, w)),
                            }
                        }
                        why.sort_by_key(|a| std::cmp::Reverse(a.0));
                        for (n, w) in why.iter().take(8) {
                            eprintln!("    {n:4} × {w}");
                        }
                    }
                    Err(e) => eprintln!("{:50} ERROR {e}", p.file_name().unwrap().to_string_lossy()),
                }
            }
        }
    }
}
