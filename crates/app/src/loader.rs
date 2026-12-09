use crate::i18n::{tr, trf};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use mapache_core::DataSet;
use mapache_io::vector::VectorLayer;
use mapache_io::{Phase, Progress, ReadStats};
use mapache_render::{Scene, Updates};

pub struct Pending<T>(Receiver<T>);

const LOST: &str = "the task stopped without an answer";

impl<T: Send + 'static> Pending<T> {
    pub fn spawn(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Pending<T> {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        Pending(rx)
    }

    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.0.try_recv() {
            Ok(t) => Some(Ok(t)),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(LOST.into())),
        }
    }
}

impl<T> From<Receiver<T>> for Pending<T> {
    fn from(rx: Receiver<T>) -> Pending<T> {
        Pending(rx)
    }
}

impl<T: Send + 'static> Pending<Result<T, String>> {
    pub fn take(&self) -> Option<Result<T, String>> {
        self.poll().map(|r| r.and_then(|x| x))
    }
}

pub fn workers<J: Send + 'static, R: Send + 'static>(ctx: &egui::Context, n: usize, work: impl Fn(J) -> R + Send + Sync + 'static) -> (std::sync::mpsc::Sender<J>, Receiver<R>) {
    let (jobs, job_rx) = channel::<J>();
    let (done_tx, done) = channel();
    let job_rx = Arc::new(std::sync::Mutex::new(job_rx));
    let work = Arc::new(work);
    for _ in 0..n {
        let (job_rx, done_tx, ctx, work) = (job_rx.clone(), done_tx.clone(), ctx.clone(), work.clone());
        std::thread::spawn(move || loop {
            let Ok(job) = job_rx.lock().unwrap_or_else(|e| e.into_inner()).recv() else { return };
            if done_tx.send(work(job)).is_err() {
                return;
            }
            ctx.request_repaint();
        });
    }
    (jobs, done)
}

pub fn reply<M: Send + 'static>(tx: &std::sync::mpsc::Sender<M>, ctx: &egui::Context, work: impl FnOnce() -> M + Send + 'static) {
    let (tx, ctx) = (tx.clone(), ctx.clone());
    std::thread::spawn(move || {
        let _ = tx.send(work());
        ctx.request_repaint();
    });
}

pub fn detached<T: Send + 'static>(editor: &mapache_editor::Editor, ctx: &egui::Context, id: &str, params: serde_json::Value, then: impl FnOnce(Result<serde_json::Value, String>) -> T + Send + 'static) -> Pending<T> {
    let work = editor.detached(id, &params);
    Pending::spawn(ctx, move || {
        then(match work {
            Some(w) => w(),
            None => Err("not an action of servers or files".to_string()),
        })
    })
}

pub struct Loaded {
    pub path: PathBuf,
    pub ds: DataSet,
    pub stats: ReadStats,
    pub scene: Scene,
    pub updates: Updates,
    pub millis: u64,
}

#[derive(Clone, Debug, Default)]
pub struct RefMeta {
    pub name: Option<String>,
    pub task_url: Option<String>,
    pub site: Option<String>,
}

impl RefMeta {
    pub fn from_params(p: &serde_json::Value) -> Self {
        let s = |k: &str| p.get(k).and_then(serde_json::Value::as_str).map(str::to_string);
        RefMeta { name: s("name"), task_url: s("task_url"), site: s("site") }
    }

    pub fn params(&self, path: &std::path::Path) -> serde_json::Value {
        let mut v = serde_json::json!({ "path": path });
        for (k, x) in [("name", &self.name), ("task_url", &self.task_url), ("site", &self.site)] {
            if let Some(x) = x {
                v[k] = serde_json::json!(x);
            }
        }
        v
    }
}

pub enum Done {
    Opened(Loaded),
    Fetched { call: mapache_editor::ActionCall, journal: bool, fetched: mapache_editor::download::Fetched },
    Reference { path: PathBuf, data: VectorLayer, meta: RefMeta },
    SignedIn(mapache_editor::Account, Option<mapache_editor::Account>),
    Uploaded { total: usize, sent: mapache_io::upload::Uploaded, server: String, user: String },
    Conflicts(Box<mapache_io::conflicts::Fetched>),
    History(mapache_core::OsmId, Result<Vec<mapache_io::history::Version>, String>),
    JosmRules(usize, usize),
    StyleInstalled { id: String, title: String, url: String },
    Imported(PathBuf),
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Open,
    Download,
    Reference,
    SignIn,
    Upload,
    Conflicts,
    History,
    Rules,
}

const SKIP_AFTER: u64 = 15;

pub struct Loading {
    pub name: String,
    pub progress: Arc<Progress>,
    preparing: Arc<AtomicBool>,
    pub started: Instant,
    kind: Kind,
    rx: Receiver<Result<Done, String>>,
    pub query: Option<String>,
    pub objects: Option<serde_json::Value>,
}

fn spawn(
    name: String,
    kind: Kind,
    ctx: egui::Context,
    work: impl FnOnce(&Arc<Progress>, &AtomicBool) -> Result<Done, String> + Send + 'static,
) -> Loading {
    let progress = Progress::new(0);
    let preparing = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel();
    {
        let (progress, preparing) = (progress.clone(), preparing.clone());
        std::thread::spawn(move || {
            let r = work(&progress, &preparing);
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }
    Loading { name, progress, preparing, started: Instant::now(), kind, rx, query: None, objects: None }
}

impl Loading {
    pub fn open(path: PathBuf, look: mapache_render::Look, ctx: egui::Context) -> Self {
        let name = trf("Opening {file}", &[("file", &path.file_name().unwrap_or_default().to_string_lossy())]);
        spawn(name, Kind::Open, ctx, move |progress, preparing| {
            let t = Instant::now();
            let (ds, stats) = mapache_io::read_file_with(&path, progress)?;
            progress.check()?;
            preparing.store(true, Ordering::Relaxed);
            let tp = Instant::now();
            let mut scene = Scene::new(&ds, look);
            let updates = scene.build_all_parallel(&ds);
            if std::env::var_os("MAPACHE_TIMING").is_some() {
                eprintln!("  read {:?}, scene {:?}", tp.duration_since(t), tp.elapsed());
            }
            progress.check()?;
            Ok(Done::Opened(Loaded { path, ds, stats, scene, updates, millis: t.elapsed().as_millis() as u64 }))
        })
    }

    pub fn download(d: mapache_editor::download::Download, ctx: egui::Context) -> Self {
        let server = tr(&d.server.name).to_string();
        let label = d.label.clone();
        let name = match d.call.action.as_str() {
            "osm.download_polygon" if label.is_empty() => tr("Download inside a polygon").to_string(),
            "osm.download_polygon" => trf("Downloading data inside {label}", &[("label", &label)]),
            "osm.download_along" if label.is_empty() => tr("Download along a line").to_string(),
            "osm.download_along" => trf("Downloading data along {label}", &[("label", &label)]),
            "osm.download_query" => trf("Running the query “{label}”", &[("label", &label)]),
            "osm.download_object" => crate::i18n::trnf("Downloading {n} object from {server}", "Downloading {n} objects from {server}", d.count, &[("server", &server)]),
            "relation.download_members" => crate::i18n::trnf("Downloading {n} missing member from {server}", "Downloading {n} missing members from {server}", d.count, &[("server", &server)]),
            "osm.update" => crate::i18n::trnf("Updating {n} object from {server}", "Updating {n} objects from {server}", d.count, &[("server", &server)]),
            "osm.update_areas" => crate::i18n::trnf("Updating {n} downloaded area from {server}", "Updating {n} downloaded areas from {server}", d.count, &[("server", &server)]),
            "osm.download_referrers" => crate::i18n::trnf("Downloading what uses {n} object from {server}", "Downloading what uses {n} objects from {server}", d.count, &[("server", &server)]),
            _ => trf("Downloading from {server}", &[("server", &server)]),
        };
        let query = (d.call.action == "osm.download_query").then(|| d.call.params["query"].as_str().unwrap_or("").to_string());
        let objects = (d.call.action == "osm.download_object").then(|| d.call.params["ids"].clone());
        let mapache_editor::download::Download { call, journal, work, .. } = d;
        let mut l = spawn(name, Kind::Download, ctx, move |progress, _| Ok(Done::Fetched { call, journal, fetched: work(progress)? }));
        l.query = query;
        l.objects = objects;
        l
    }

    pub fn reference(path: PathBuf, meta: RefMeta, ctx: egui::Context) -> Self {
        let name = trf("Reading {file}", &[("file", &path.file_name().unwrap_or_default().to_string_lossy())]);
        spawn(name, Kind::Reference, ctx, move |_, _| {
            let data = mapache_io::vector::read_vector(&path)?;
            Ok(Done::Reference { path, data, meta })
        })
    }

    pub fn import_reference(url: String, meta: RefMeta, ctx: egui::Context) -> Self {
        let name = trf("Fetching {url}", &[("url", &url)]);
        spawn(name, Kind::Download, ctx, move |_, _| {
            let bytes = mapache_io::http::get_bytes(&url, 64 << 20, "import")?;
            let file = mapache_io::url::file_name(&url);
            let ext = ["gpx", "geojson", "json", "kml"].into_iter().find(|e| file.ends_with(&format!(".{e}"))).unwrap_or("osm");
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("mapache-{}-reference-{n}.{ext}", std::process::id()));
            std::fs::write(&path, bytes).map_err(|e| format!("import: {e}"))?;
            let data = mapache_io::vector::read_vector(&path)?;
            Ok(Done::Reference { path, data, meta })
        })
    }

    pub fn sign_in(server: mapache_io::osm_auth::Server, client_id: String, scopes: String, want: Option<mapache_editor::Account>, ctx: egui::Context) -> Self {
        let name = trf("Signing in to {server}", &[("server", &tr(&server.name))]);
        spawn(name, Kind::SignIn, ctx, move |progress, _| {
            let mut opened = Ok(());
            let token = mapache_io::osm_auth::sign_in(
                &server,
                &client_id,
                &scopes,
                |url| opened = webbrowser::open(url).map_err(|e| format!("cannot open the browser: {e}")),
                std::time::Duration::from_secs(300),
                || progress.is_cancelled(),
            )?;
            opened?;
            Ok(Done::SignedIn(mapache_editor::Account::from_token(&server, token)?, want))
        })
    }

    pub fn upload(u: mapache_editor::upload::Upload, ctx: egui::Context) -> Self {
        let server = u.account.server();
        let name = trf("Uploading to {server}", &[("server", &tr(&server.name))]);
        spawn(name, Kind::Upload, ctx, move |progress, _| {
            progress.total.store(u.total as u64, Ordering::Relaxed);
            let sent = u.send(&mut |done, _| progress.read.store(done as u64, Ordering::Relaxed))?;
            Ok(Done::Uploaded { total: u.total, sent, server: server.web, user: u.account.user })
        })
    }

    pub fn conflicts(api: String, objects: Vec<(mapache_core::OsmType, i64, u32)>, ctx: egui::Context) -> Self {
        let name = crate::i18n::trn("Checking {n} object on the server", "Checking {n} objects on the server", objects.len());
        spawn(name, Kind::Conflicts, ctx, move |_, _| Ok(Done::Conflicts(Box::new(mapache_io::conflicts::fetch(&api, &objects)?))))
    }

    pub fn import(url: String, ctx: egui::Context) -> Self {
        let name = trf("Fetching {url}", &[("url", &url)]);
        spawn(name, Kind::Download, ctx, move |_, _| {
            let bytes = mapache_io::http::get_bytes(&url, 512 << 20, "import")?;
            let file = mapache_io::url::file_name(&url);
            let file = if file.ends_with(".osm") || file.ends_with(".osc") { file.to_string() } else { "import.osm".to_string() };
            let path = std::env::temp_dir().join(format!("mapache-{}-{file}", std::process::id()));
            std::fs::write(&path, bytes).map_err(|e| format!("import: {e}"))?;
            Ok(Done::Imported(path))
        })
    }

    pub fn history(work: Option<mapache_editor::Detached>, id: mapache_core::OsmId, ctx: egui::Context) -> Self {
        spawn(trf("History of {id}", &[("id", &id)]), Kind::History, ctx, move |_, _| {
            let versions = work.ok_or("no history action")?().and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()));
            Ok(Done::History(id, versions))
        })
    }

    pub fn josm_rules(ctx: egui::Context) -> Self {
        spawn("Getting JOSM's validator rules".into(), Kind::Rules, ctx, move |_, _| {
            let (rules, mapcss, _) = mapache_editor::config::download_josm_rules()?;
            Ok(Done::JosmRules(rules, mapcss))
        })
    }

    pub fn install_style(url: String, id: String, title: String, ctx: egui::Context) -> Self {
        spawn(trf("Installing the style {title}", &[("title", &title)]), Kind::Rules, ctx, move |_, _| {
            let dir = mapache_editor::config::styles_dir().ok_or("no config folder")?.join(&id);
            mapache_io::styles::install(&url, &dir)?;
            Ok(Done::StyleInstalled { id, title, url })
        })
    }

    pub fn cancellable(&self) -> bool {
        self.kind != Kind::Upload
    }

    pub fn can_skip(&self) -> bool {
        self.kind == Kind::Download && self.progress.read.load(Ordering::Relaxed) == 0 && self.progress.source().is_some_and(|(_, waited)| waited.as_secs() >= SKIP_AFTER)
    }

    pub fn is_upload(&self) -> bool {
        self.kind == Kind::Upload
    }

    fn in_parts(&self) -> bool {
        self.kind == Kind::Upload && self.progress.total.load(Ordering::Relaxed) > mapache_io::upload::PART as u64
    }

    pub fn poll(&self) -> Option<Result<Done, String>> {
        self.rx.try_recv().ok()
    }

    pub fn stage(&self) -> String {
        let mb = self.progress.read.load(Ordering::Relaxed) as f64 / 1e6;
        if self.preparing.load(Ordering::Relaxed) {
            return tr("Preparing the map").into();
        }
        match (self.kind, self.progress.phase()) {
            (Kind::SignIn, _) => tr("Waiting for the browser").into(),
            (Kind::Upload, _) if self.in_parts() => {
                trf("Sending changes · {done} of {total}", &[("done", &self.progress.read.load(Ordering::Relaxed)), ("total", &self.progress.total.load(Ordering::Relaxed))])
            }
            (Kind::Upload, _) => tr("Sending changes").into(),
            (Kind::Conflicts, _) => tr("Comparing versions").into(),
            (Kind::History, _) => tr("Asking the server").into(),
            (Kind::Rules, _) => tr("Downloading").into(),
            (Kind::Download, Phase::Reading) if mb < 0.001 => match self.progress.source() {
                Some((host, _)) => trf("Waiting for {host}", &[("host", &host)]),
                None => tr("Waiting for the server").into(),
            },
            (Kind::Download, Phase::Reading) => match self.progress.source() {
                Some((host, _)) => trf("Receiving · {mb} MB from {host}", &[("mb", &format!("{mb:.1}")), ("host", &host)]),
                None => trf("Receiving · {mb} MB", &[("mb", &format!("{mb:.1}"))]),
            },
            (Kind::Reference, _) => tr("Reading").into(),
            (_, Phase::Reading) => tr("Reading").into(),
            (_, Phase::Indexing) => tr("Indexing").into(),
            (_, Phase::Done) => tr("Preparing the map").into(),
        }
    }

    pub fn fraction(&self) -> Option<f32> {
        if self.preparing.load(Ordering::Relaxed) {
            return Some(0.95);
        }
        if self.in_parts() {
            return Some(self.progress.fraction());
        }
        match (self.kind, self.progress.phase()) {
            (Kind::Download | Kind::Reference, Phase::Reading) | (Kind::SignIn | Kind::Upload | Kind::Conflicts | Kind::History | Kind::Rules, _) => None,
            (_, Phase::Reading) => Some(self.progress.fraction() * 0.75),
            (_, Phase::Indexing) => Some(0.8),
            (_, Phase::Done) => Some(0.9),
        }
    }
}
