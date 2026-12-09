use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use mapache_editor::{ActionCall, Editor, Grants};
use serde_json::Value;

const USAGE: &str = "usage:
  mapache-cli actions [<words>]            list the available actions (those
                                           whose id, name or category has the words)
  mapache-cli describe <action>            one action: what it does, its params
                                           and what it reaches
  mapache-cli do <action> [json] ...       run actions in order
  mapache-cli macro <file.json>            run a macro saved from the app (a list
                                           [{\"action\", \"params\"}])
  mapache-cli serve                        read {\"action\", \"params\"[, \"id\"]} lines on
                                           stdin, answer {\"ok\"|\"error\"[, \"id\"]} lines
                                           on stdout (the session lives between lines)
  mapache-cli serve --allow <list>         the same for another program (an agent):
                                           only the access listed (files, network;
                                           \"none\"), and never uploads
  mapache-cli mcp [--allow <list>]         a Model Context Protocol server on stdio,
                                           for AI agents: on the open app when it
                                           runs, else a session of its own (with
                                           only the access listed; never uploads)
  mapache-cli stats <file>...              measure file loading
  mapache-cli login [--notes] | logout [<user>] | whoami
                                           OSM accounts (shared with the app):
                                           login adds one (--notes: may write
                                           notes); logout signs out of the
                                           default or <user>; whoami lists them

osm.upload uses the default account of the server set in the app's
settings.json (the development server by default), or the one its
\"account\" param names; or MAPACHE_OSM_TOKEN with MAPACHE_OSM_SERVER
(\"live\" for openstreetmap.org).";

fn main() -> ExitCode {
    mapache_io::api::set_version(env!("MAPACHE_VERSION"));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("actions") => actions(&args[1..]),
        Some("describe") => match args.get(1) {
            Some(id) => describe(id),
            None => Err(USAGE.into()),
        },
        Some("do") => run_calls(parse_do(&args[1..])),
        Some("macro" | "script") => match args.get(1) {
            Some(f) => std::fs::read_to_string(f)
                .map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_str::<Vec<ActionCall>>(&s).map_err(|e| e.to_string()))
                .and_then(|calls| run_calls(Ok(calls))),
            None => Err(USAGE.into()),
        },
        Some("serve") => match args.get(1).map(String::as_str) {
            None => serve(None),
            Some("--allow") => args.get(2).map_or(Err(USAGE.into()), |list| Grants::parse(list).and_then(|g| serve(Some(g)))),
            Some(_) => Err(USAGE.into()),
        },
        Some("mcp") => match args.get(1).map(String::as_str) {
            None => mcp(Grants::NONE),
            Some("--allow") => args.get(2).map_or(Err(USAGE.into()), |list| Grants::parse(list).and_then(mcp)),
            Some(_) => Err(USAGE.into()),
        },
        Some("login") => login(),
        Some("logout") => logout(args.get(1).map(String::as_str)),
        Some("whoami") => whoami(),
        Some("stats") if args.len() > 1 => {
            let failed = args[1..].iter().filter(|f| stats(Path::new(f)).map_err(|e| eprintln!("{f}: {e}")).is_err()).count();
            if failed == 0 { Ok(()) } else { Err(format!("{failed} of {} files could not be read", args.len() - 1)) }
        }
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn login() -> Result<(), String> {
    let server = editor().server.clone();
    let client_id = mapache_io::osm_auth::client_id(&server).ok_or_else(|| format!("this build can't sign in to the {}: it was built without an app registration there", server.name))?;
    let token = mapache_io::osm_auth::sign_in(
        &server,
        &client_id,
        if std::env::args().any(|a| a == "--notes") { mapache_io::osm_auth::SCOPES_WITH_NOTES } else { mapache_io::osm_auth::SCOPES },
        |url| {
            eprintln!("Sign in to {} in your browser:\n  {url}", server.name);
            let _ = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(url).status();
        },
        std::time::Duration::from_secs(600),
        || false,
    )?;
    let account = mapache_editor::Account::from_token(&server, token)?;
    eprintln!("permissions: {}", account.permissions.join(", "));
    if mapache_editor::config::save_account(&account)? {
        eprintln!("signed in to {} as {}", server.name, account.user);
    } else {
        eprintln!("signed in to {} again as {} (to add another account, sign out of the site in the browser first)", server.name, account.user);
    }
    Ok(())
}

fn whoami() -> Result<(), String> {
    let server = editor().server.clone();
    let all: Vec<_> = mapache_editor::config::load_accounts().into_iter().filter(|a| a.server == server.web).collect();
    let default = mapache_editor::default_account(&all, &server.web).cloned();
    let mine: Vec<_> = all.iter().filter(|a| a.signed_in()).collect();
    if mine.is_empty() {
        return Err(format!("not signed in on the {}", server.name));
    }
    for a in mine {
        let (uid, user) = mapache_io::osm_auth::user_details(&server, &a.token)?;
        println!("{user} (id {uid}) on {}{}", a.server, if default.as_ref().is_some_and(|d| d.same_as(a)) { " (default)" } else { "" });
    }
    if let Some(d) = default.filter(|d| !d.signed_in()) {
        println!("default {} on {}: not signed in", d.user, d.server);
    }
    Ok(())
}

fn logout(user: Option<&str>) -> Result<(), String> {
    let mut ed = editor();
    let server = ed.server.clone();
    ed.accounts = mapache_editor::config::load_accounts();
    let a = ed.account(user)?;
    mapache_editor::config::sign_out_account(&a)?;
    eprintln!("signed out of {} on the {}", a.user, server.name);
    Ok(())
}

fn actions(words: &[String]) -> Result<(), String> {
    let ed = editor();
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let matches = |a: &mapache_editor::ActionSpec| {
        let text = format!("{} {} {}", a.id, a.name, a.category).to_lowercase();
        words.iter().all(|w| text.contains(w.as_str()))
    };
    let list: Vec<_> = ed.actions().into_iter().filter(matches).collect();
    if list.is_empty() {
        return Err(format!("no action matches \"{}\"", words.join(" ")));
    }
    for a in list {
        let params: Vec<String> = a
            .params
            .iter()
            .map(|p| if p.required { p.name.clone() } else { format!("[{}]", p.name) })
            .collect();
        let all: Vec<String> = a.access.iter().cloned().chain(a.access_if.iter().map(|(p, x)| format!("{x} with {p}"))).collect();
        let access = if all.is_empty() { String::new() } else { format!("  [{}]", all.join(", ")) };
        println!("{:<24} {:<34} {}{access}", a.id, a.name, params.join(" "));
    }
    Ok(())
}

fn describe(id: &str) -> Result<(), String> {
    let ed = editor();
    let a = ed.actions().into_iter().find(|a| a.id == id).ok_or_else(|| format!("no action {id} (mapache-cli actions <words> finds them)"))?;
    println!("{} — {} ({})", a.id, a.name, a.category);
    if !a.description.is_empty() {
        println!("{}", a.description);
    }
    if !a.params.is_empty() {
        println!("\nparams:");
        for p in &a.params {
            println!("  {:<16} {}{}", p.name, p.description, if p.required { "" } else { " (optional)" });
        }
    }
    let all: Vec<String> = a.access.iter().cloned().chain(a.access_if.iter().map(|(p, x)| format!("{x} with {p}"))).collect();
    if !all.is_empty() {
        println!("\nreaches: {}", all.join(", "));
    }
    Ok(())
}

fn parse_do(args: &[String]) -> Result<Vec<ActionCall>, String> {
    let mut calls = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let action = args[i].clone();
        let mut params = Value::Null;
        if let Some(next) = args.get(i + 1).filter(|a| a.trim_start().starts_with('{')) {
            params = serde_json::from_str(next).map_err(|e| format!("{action}: invalid JSON: {e}"))?;
            i += 1;
        }
        calls.push(ActionCall { action, params });
        i += 1;
    }
    Ok(calls)
}

fn serve(grants: Option<Grants>) -> Result<(), String> {
    use std::io::{BufRead, Write};
    let mut ed = ready_editor();
    let stdout = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(v) => {
                let id = v.get("id").cloned();
                let out = match serde_json::from_value::<ActionCall>(v) {
                    Ok(call) => match run(&mut ed, &call, grants.as_ref().map(|g| (g, "a macro"))) {
                        Ok(r) => serde_json::json!({ "ok": r }),
                        Err(e) => serde_json::json!({ "error": e }),
                    },
                    Err(e) => serde_json::json!({ "error": format!("not an action: {e}") }),
                };
                match id {
                    Some(id) => {
                        let mut o = out;
                        o["id"] = id;
                        o
                    }
                    None => out,
                }
            }
            Err(e) => serde_json::json!({ "error": format!("not JSON: {e}") }),
        };
        let mut w = stdout.lock();
        writeln!(w, "{answer}").and_then(|_| w.flush()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

struct Own {
    ed: Editor,
    grants: Grants,
    client: String,
}

impl mapache_mcp::Backend for Own {
    fn run(&mut self, action: &str, params: Value) -> Result<Value, String> {
        match action {
            "app.view" => Ok(own_view(&self.ed)),
            "view.zoom_selection" => Err("there is no map: Mapache isn't open (this is a session of its own)".into()),
            _ => run(&mut self.ed, &ActionCall::new(action, params), Some((&self.grants, &self.client))),
        }
    }
    fn mode(&self) -> &'static str {
        "own"
    }
    fn hello(&mut self, client: &str) {
        self.client = client.to_string();
    }
}

fn own_view(ed: &Editor) -> Value {
    let layers: Vec<Value> = ed.layers().iter().map(|l| serde_json::json!({ "name": l.name, "changes": l.ds.changes().len(), "visible": l.visible })).collect();
    let Some(l) = ed.layer() else {
        return serde_json::json!({ "mode": "own", "layers": layers, "selection": [], "bbox": null });
    };
    let d = l.ds.data_bbox();
    let b = (!d.is_empty()).then(|| d.swne());
    let selection: Vec<String> = l.ds.id_strings(l.selection().iter().copied());
    serde_json::json!({ "mode": "own", "layers": layers, "active": l.name, "selection": selection, "bbox": b })
}

fn mcp(grants: Grants) -> Result<(), String> {
    let own = Own { ed: ready_editor(), grants, client: "an agent".into() };
    let dir = mapache_editor::config::dir().unwrap_or_default();
    let mut backend = mapache_mcp::bridge::Switching::new(dir, own);
    let stdin = std::io::stdin();
    mapache_mcp::serve(stdin.lock(), std::io::stdout(), &mut backend)
}

fn ready_editor() -> Editor {
    let mut ed = editor();
    if let Ok(token) = std::env::var("MAPACHE_OSM_TOKEN") {
        let server = std::env::var("MAPACHE_OSM_SERVER").ok().and_then(|k| mapache_io::osm_auth::Server::from_key(&k)).unwrap_or_else(mapache_io::osm_auth::Server::dev).web;
        let server = mapache_io::osm_auth::Server::by_web(&server);
        let account = mapache_editor::Account::from_token(&server, token.clone()).unwrap_or_else(|e| {
            eprintln!("MAPACHE_OSM_TOKEN: {e}");
            mapache_editor::Account { server: server.web.clone(), uid: 0, user: String::new(), token, permissions: Vec::new(), default: false }
        });
        mapache_io::geocode::set_endpoint(server.nominatim());
        ed.server = server;
        ed.accounts = vec![account];
    } else {
        ed.accounts = mapache_editor::config::load_accounts();
    }
    ed
}

fn run(ed: &mut Editor, call: &ActionCall, caller: Option<(&Grants, &str)>) -> Result<Value, String> {
    if matches!(call.action.as_str(), "data.validate" | "data.review")
        && caller.is_none_or(|(g, _)| g.network)
        && !mapache_editor::config::Settings::load().tag_hints_off
        && let Some(l) = ed.layer()
    {
        let ids = mapache_editor::wikidata_facts::wanted(&l.ds);
        if !ids.is_empty()
            && let Err(e) = mapache_editor::wikidata_facts::fetch(&ids)
        {
            eprintln!("{e}");
        }
    }
    let r = match caller {
        Some((g, agent)) => ed.run_as(call, g, agent),
        None => ed.run(call),
    };
    ed.take_events();
    r
}

fn run_calls(calls: Result<Vec<ActionCall>, String>) -> Result<(), String> {
    let calls = calls?;
    let mut ed = ready_editor();
    for call in calls {
        let t = Instant::now();
        let r = run(&mut ed, &call, None).map_err(|e| format!("{}: {e}", call.action))?;
        let out = serde_json::json!({ "action": call.action, "ms": t.elapsed().as_millis() as u64, "result": r });
        println!("{out}");
    }
    Ok(())
}

fn stats(path: &Path) -> Result<(), String> {
    let t = Instant::now();
    let (ds, s) = mapache_io::read_file(path)?;
    println!("{}: {} nodes, {} ways, {} relations, {} incomplete · {:.0?}", path.display(), s.nodes, s.ways, s.relations, s.incomplete, t.elapsed());
    let report = ds.memory_report();
    let total: usize = report.iter().map(|(_, b)| b).sum();
    for (name, bytes) in report {
        println!("  {name:<26} {:>8.1} MB", bytes as f64 / 1e6);
    }
    println!("  {:<26} {:>8.1} MB", "total (approx.)", total as f64 / 1e6);
    Ok(())
}

fn editor() -> Editor {
    let mut ed = Editor::for_user("en");
    let settings = mapache_editor::config::Settings::load();
    mapache_modules::register(&mut ed, &settings, |_| true);
    if let Some(dir) = mapache_editor::config::cache_dir() {
        mapache_mod_brands::load_lazily_from(dir);
    }
    mapache_editor::config::use_wiki_pack(mapache_editor::config::load_wiki_pack().map(std::sync::Arc::new));
    mapache_editor::wikidata_facts::install();
    ed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_dont_pile_up() {
        let mut ed = Editor::new();
        for _ in 0..3 {
            run(&mut ed, &ActionCall::new("file.new", serde_json::json!({})), None).unwrap();
            assert!(ed.take_events().is_empty());
        }
        assert!(run(&mut ed, &ActionCall::new("edit.undo", serde_json::json!({})), None).is_err());
        assert!(ed.take_events().is_empty(), "nor what failed");
    }
}
