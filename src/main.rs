//! PocketLattice: measure post-quantum cryptography on your own Android phone.
//!
//! One program. It serves its own interface on 127.0.0.1, talks to the phone through
//! adb, copies one benchmark to the phone's temporary folder, runs it, reads the
//! timings and deletes it again. Nothing is uploaded.

mod adb;
mod probe;
mod report;
mod run;
mod util;

use adb::Adb;
use run::Run;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const SCHEMA: &str = "pocketlattice/1";

#[derive(rust_embed::RustEmbed)]
#[folder = "web/"]
struct Web;

/// The benchmark programs that run on the phone, one per processor type.
#[derive(rust_embed::RustEmbed)]
#[folder = "bin/"]
#[include = "pqbench-*"]
#[exclude = "*.sha256"]
pub struct Bins;

#[derive(rust_embed::RustEmbed)]
#[folder = "sample/"]
pub struct Sample;

#[derive(rust_embed::RustEmbed)]
#[folder = "reference/"]
struct Reference;

/// The public gallery page, written out by `pocketlattice site`.
#[derive(rust_embed::RustEmbed)]
#[folder = "site/"]
struct Site;

const DEFAULT_CONFIG: &str = include_str!("../pocketlattice.config.json");

fn load_config() -> Value {
    std::fs::read_to_string("pocketlattice.config.json").ok().and_then(|s| serde_json::from_str(&s).ok())
        .or_else(|| serde_json::from_str(DEFAULT_CONFIG).ok()).unwrap_or_else(|| json!({}))
}

struct App {
    token: String,
    adb: Arc<Adb>,
    run: Mutex<Option<Arc<Run>>>,
    demo_only: bool,
    hide_model: bool, // --hide-model: start with the phone's name hidden
    study: bool,      // --study: the full study is the profile selected at the start
    config: Value,
    installing: AtomicBool,
}

const HELP: &str = "PocketLattice: measure post-quantum cryptography on your own Android phone.

USAGE
    pocketlattice                    start and open the app in your browser
    pocketlattice --demo             no phone needed: replay a recorded run
    pocketlattice --hide-model       never show or save the phone's maker and model
    pocketlattice --study            start with the full study selected (about 10 minutes a phone)
    pocketlattice validate <file>... check results files or report pages
    pocketlattice report <file> [out] turn a results file into a one-page report
    pocketlattice site <dir> <out>   build the public gallery page from a folder of results files
    pocketlattice reference <dir> <file>  rebuild the in-app comparison list from that folder
    pocketlattice --port 9000 --no-open
    pocketlattice --version

Everything runs on this computer. The app listens on 127.0.0.1 only.";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("pocketlattice {VERSION}");
        return;
    }
    if args.first().map(String::as_str) == Some("validate") {
        std::process::exit(validate_files(&args[1..]));
    }
    if args.first().map(String::as_str) == Some("report") {
        std::process::exit(match write_report(args.get(1).map(String::as_str), args.get(2).map(String::as_str)) {
            Ok(out) => { println!("written {out}"); 0 }
            Err(why) => { eprintln!("{why}"); 1 }
        });
    }
    if args.first().map(String::as_str) == Some("reference") {
        std::process::exit(match build_reference(args.get(1).map(String::as_str).unwrap_or("community"), args.get(2).map(String::as_str).unwrap_or("reference/devices.json")) {
            Ok(summary) => { println!("{summary}"); 0 }
            Err(why) => { eprintln!("{why}"); 1 }
        });
    }
    if args.first().map(String::as_str) == Some("site") {
        std::process::exit(match build_site(args.get(1).map(String::as_str).unwrap_or("community"), args.get(2).map(String::as_str).unwrap_or("_site")) {
            Ok(summary) => { println!("{summary}"); 0 }
            Err(why) => { eprintln!("{why}"); 1 }
        });
    }
    let demo_only = args.iter().any(|a| a == "--demo");
    let no_open = args.iter().any(|a| a == "--no-open");
    let hide_model = args.iter().any(|a| a == "--hide-model");
    let study = args.iter().any(|a| a == "--study");
    let port: u16 = args.iter().position(|a| a == "--port").and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok()).unwrap_or(8765);

    let config = load_config();
    let app = Arc::new(App {
        token: util::hex(&util::random_bytes(24)),
        adb: Arc::new(Adb::new()),
        run: Mutex::new(None),
        demo_only,
        hide_model,
        study,
        config,
        installing: AtomicBool::new(false),
    });

    let Some((server, port)) = (port..port.saturating_add(20)).find_map(|p| Server::http(("127.0.0.1", p)).ok().map(|s| (s, p))) else {
        eprintln!("could not find a free port");
        std::process::exit(1);
    };
    let server = Arc::new(server);
    let url = format!("http://127.0.0.1:{port}/");
    println!("\n  PocketLattice {VERSION}\n  {url}\n\n  Leave this window open while you measure. Press Ctrl+C to stop.\n");
    if !no_open {
        let url = url.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            let _ = open::that(url);
        });
    }
    let workers: Vec<_> = (0..12)
        .map(|_| {
            let (server, app) = (server.clone(), app.clone());
            std::thread::spawn(move || {
                while let Ok(request) = server.recv() {
                    handle(&app, request);
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
}

fn validate_files(files: &[String]) -> i32 {
    if files.is_empty() {
        eprintln!("usage: pocketlattice validate <file>...");
        return 2;
    }
    let mut bad = 0;
    for f in files {
        let checked = report::read(f).and_then(|v| run::validate(&v));
        match checked {
            Ok(summary) => println!("ok    {f}\n      {summary}"),
            Err(why) => { bad += 1; println!("FAIL  {f}\n      {why}"); }
        }
    }
    if bad > 0 { 1 } else { 0 }
}

/// Writes the report page for a results file next to it, or to `out`.
fn write_report(file: Option<&str>, out: Option<&str>) -> Result<String, String> {
    let file = file.ok_or("usage: pocketlattice report <file> [out.html]")?;
    let result = report::read(file)?;
    run::validate(&result)?;
    let out = match out {
        Some(o) => o.to_string(),
        None => Path::new(file).with_extension("html").to_string_lossy().into_owned(),
    };
    if Path::new(&out) == Path::new(file) {
        return Err("the report would overwrite the file it is made from; give another name".into());
    }
    std::fs::write(&out, report::build(&result)).map_err(|e| format!("could not write {out}: {e}"))?;
    Ok(out)
}

/// "Acme" + "Acme X1" should read "Acme X1".
fn device_name(device: &Value) -> String {
    let (maker, model) = (device["manufacturer"].as_str().unwrap_or("").trim(), device["model"].as_str().unwrap_or("").trim());
    if model.to_lowercase().starts_with(&maker.to_lowercase()) { model.to_string() } else { format!("{maker} {model}").trim().to_string() }
}

/// One line of the gallery: the headline numbers of a results file, without the raw samples.
fn gallery_entry(r: &Value) -> Value {
    let summary = &r["summary"];
    let main = if summary.get("fast").is_some() { "fast".to_string() } else { summary.as_object().and_then(|m| m.keys().next().cloned()).unwrap_or_default() };
    let med = |mode: &str, op: &str| summary[mode][op]["median_us"].clone();
    let tail_mode = if summary.get("unpinned").is_some() { "unpinned" } else { main.as_str() };
    let core = r["modes"].as_array().and_then(|ms| ms.iter().find(|m| m["mode"] == main.as_str())).and_then(|m| m["core"].as_str()).unwrap_or("").to_string();
    let soc = format!("{} {}", r["device"]["soc_manufacturer"].as_str().unwrap_or(""), r["device"]["soc_model"].as_str().unwrap_or("")).trim().to_string();
    json!({
        "name": device_name(&r["device"]), "soc": soc, "android": r["device"]["android_release"], "core": core,
        "attest_pq_us": med(&main, "pq-768-65|attest"), "attest_cl_us": med(&main, "classical|attest"),
        "attest_pq_p99_us": summary[tail_mode]["pq-768-65|attest"]["p99_us"],
        "attest_pq_efficient_us": med("efficient", "pq-768-65|attest"),
        "open_signed_pq_us": med(&main, "pq-768-65|open_reply_signed"), "open_bound_pq_us": med(&main, "pq-768-65|open_reply_bound"),
        "sign_pq_us": med(&main, "ML-DSA-65|sign"), "encaps_pq_us": med(&main, "ML-KEM-768|encaps"),
        "created_utc": r["created_utc"], "credit": r["credit"], "run_id": r["run_id"],
    })
}

/// The list the app compares a phone with: one line per contributed phone and kind of core.
fn build_reference(dir: &str, out: &str) -> Result<String, String> {
    let mut files: Vec<_> = std::fs::read_dir(dir).map_err(|e| format!("cannot read {dir}: {e}"))?.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x == "json").unwrap_or(false)).collect();
    files.sort();
    let mut devices = Vec::new();
    for f in &files {
        let r: Value = std::fs::read_to_string(f).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())).map_err(|e| format!("{}: {e}", f.display()))?;
        run::validate(&r).map_err(|e| format!("{}: {e}", f.display()))?;
        let name = device_name(&r["device"]);
        let detail = format!("{} · Android {}", format!("{} {}", r["device"]["soc_manufacturer"].as_str().unwrap_or(""), r["device"]["soc_model"].as_str().unwrap_or("")).trim(), r["device"]["android_release"].as_str().unwrap_or("?"));
        for (mode, fallback) in [("fast", "fastest core"), ("efficient", "efficient core")] {
            let Some(value) = r["summary"][mode]["pq-768-65|attest"]["median_us"].as_f64() else { continue };
            let core = r["modes"].as_array().and_then(|ms| ms.iter().find(|m| m["mode"] == mode)).and_then(|m| m["core"].as_str()).filter(|c| !c.is_empty()).unwrap_or(fallback).to_string();
            devices.push(json!({"id": format!("{}-{mode}", r["run_id"].as_str().unwrap_or("")), "run_id": r["run_id"], "label": format!("{name}, {core}"), "kind": "phone", "detail": detail, "median_us": {"pq-768-65|attest": value}}));
        }
    }
    let data = json!({"note": "Built from the contributed measurements in community/ by `pocketlattice reference`.", "devices": devices});
    std::fs::write(out, serde_json::to_string_pretty(&data).unwrap_or_default()).map_err(|e| format!("cannot write {out}: {e}"))?;
    Ok(format!("{out} written from {} results file{}", files.len(), if files.len() == 1 { "" } else { "s" }))
}

/// Write the static gallery: the page, its assets and data.json built from every results file in `dir`.
fn build_site(dir: &str, out: &str) -> Result<String, String> {
    let mut files: Vec<_> = std::fs::read_dir(dir).map_err(|e| format!("cannot read {dir}: {e}"))?.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x == "json").unwrap_or(false)).collect();
    files.sort();
    let mut devices = Vec::new();
    let mut raw_files: Vec<(String, String)> = Vec::new();
    for f in &files {
        let value: Value = std::fs::read_to_string(f).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())).map_err(|e| format!("{}: {e}", f.display()))?;
        run::validate(&value).map_err(|e| format!("{}: {e}", f.display()))?;
        if value["demo"] == true { return Err(format!("{}: this is a demo file and cannot be listed", f.display())); }
        let mut entry = gallery_entry(&value);
        let file_name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        entry["file"] = json!(format!("files/{file_name}"));
        raw_files.push((file_name, value.to_string()));
        devices.push(entry);
    }
    let out = std::path::Path::new(out);
    std::fs::create_dir_all(out.join("fonts")).map_err(|e| e.to_string())?;
    let write = |name: &str, data: &[u8]| std::fs::write(out.join(name), data).map_err(|e| format!("cannot write {name}: {e}"));
    for name in ["index.html", "site.css", "site.js"] {
        write(name, &Site::get(name).ok_or(format!("{name} is missing from this build"))?.data)?;
    }
    for name in Web::iter().filter(|n| n == "app.css" || n == "lattice.js" || n == "charts.js" || n.starts_with("fonts/")) {
        write(&name, &Web::get(&name).unwrap().data)?;
    }
    // every contributed file, and a spreadsheet with one line per phone
    std::fs::create_dir_all(out.join("files")).map_err(|e| e.to_string())?;
    for (name, text) in &raw_files {
        write(&format!("files/{name}"), text.as_bytes())?;
    }
    let columns = ["name", "soc", "android", "core", "attest_pq_us", "attest_cl_us", "attest_pq_p99_us", "attest_pq_efficient_us", "open_signed_pq_us", "open_bound_pq_us", "sign_pq_us", "encaps_pq_us", "created_utc", "file"];
    let cell = |v: &Value| {
        let s = match v { Value::String(s) => s.clone(), Value::Null => String::new(), other => other.to_string() };
        if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
    };
    let mut csv = columns.join(",") + "\r\n";
    for d in &devices {
        csv += &(columns.iter().map(|c| cell(&d[*c])).collect::<Vec<_>>().join(",") + "\r\n");
    }
    write("results.csv", csv.as_bytes())?;
    let data = json!({"built_utc": util::utc_iso(), "repo_url": load_config()["repo_url"], "devices": devices});
    write("data.json", serde_json::to_string_pretty(&data).unwrap_or_default().as_bytes())?;
    Ok(format!("gallery written to {} from {} results file{}", out.display(), devices.len(), if devices.len() == 1 { "" } else { "s" }))
}

// ------------------------------------------------------------------------------------ http
fn header<'a>(req: &'a Request, name: &'static str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

fn respond(req: Request, code: u16, body: Vec<u8>, content_type: &str, extra: &[(&str, String)]) {
    let mut resp = Response::from_data(body).with_status_code(code);
    let mut add = |k: &str, v: &str| {
        if let Ok(h) = Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            resp.add_header(h);
        }
    };
    add("Content-Type", content_type);
    add("Cache-Control", "no-store");
    add("X-Content-Type-Options", "nosniff");
    add("Referrer-Policy", "no-referrer");
    for (k, v) in extra {
        add(k, v);
    }
    let _ = req.respond(resp);
}

fn send_json(req: Request, code: u16, value: Value) {
    respond(req, code, value.to_string().into_bytes(), "application/json; charset=utf-8", &[]);
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').filter_map(|kv| kv.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| util::percent_decode(v))
}

fn handle(app: &App, mut req: Request) {
    let url = req.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let (path, query) = (path.to_string(), query.to_string());
    let host = header(&req, "Host").unwrap_or("").split(':').next().unwrap_or("").to_string();
    if host != "127.0.0.1" && host != "localhost" {
        return respond(req, 403, b"forbidden".to_vec(), "text/plain", &[]);
    }
    let authorised = util::same(header(&req, "X-PocketLattice-Token").unwrap_or(""), &app.token);
    let is_get = *req.method() == Method::Get;
    let is_post = *req.method() == Method::Post;

    if !path.starts_with("/api/") {
        if !is_get {
            return respond(req, 405, b"method not allowed".to_vec(), "text/plain", &[]);
        }
        let rel = if path == "/" { "index.html" } else { path.trim_start_matches('/') };
        return match Web::get(rel) {
            Some(file) => {
                let mut data = file.data.into_owned();
                if rel == "index.html" {
                    data = String::from_utf8_lossy(&data).replace("__POCKETLATTICE_TOKEN__", &app.token).into_bytes();
                }
                respond(req, 200, data, content_type(rel), &[])
            }
            None => respond(req, 404, b"not found".to_vec(), "text/plain", &[]),
        };
    }

    // The download is a plain link, so its token travels in the query string.
    if is_get && (path == "/api/result/download" || path == "/api/result/report") {
        if !util::same(&query_value(&query, "t").unwrap_or_default(), &app.token) {
            return send_json(req, 401, json!({"error": "unauthorised"}));
        }
        let run = app.run.lock().unwrap().clone();
        let found = run.and_then(|r| { let res = r.result.lock().unwrap().clone(); let file = r.file.lock().unwrap().clone(); res.zip(file) });
        return match found {
            Some((result, file)) if path == "/api/result/report" => {
                let name = format!("{}.html", file.trim_end_matches(".json"));
                respond(req, 200, report::build(&result).into_bytes(), "text/html; charset=utf-8", &[("Content-Disposition", format!("attachment; filename=\"{name}\""))])
            }
            Some((result, file)) => respond(req, 200, serde_json::to_vec_pretty(&result).unwrap_or_default(), "application/json", &[("Content-Disposition", format!("attachment; filename=\"{file}\""))]),
            None => send_json(req, 404, json!({"error": "no result"})),
        };
    }
    if !authorised {
        return send_json(req, 401, json!({"error": "unauthorised"}));
    }

    if is_get {
        return match path.as_str() {
            "/api/state" => {
                let found = app.adb.path().is_some() || app.adb.locate();
                let hide = app.hide_model || query_value(&query, "hide").as_deref() == Some("1");
                let mut devices = if found && !app.demo_only { app.adb.devices() } else { Vec::new() };
                if hide {
                    for d in devices.iter_mut() {
                        d["model"] = json!("");
                    }
                }
                let run = app.run.lock().unwrap().as_ref().map(|r| json!({"status": r.status()}));
                send_json(req, 200, json!({
                    "version": VERSION, "demo_only": app.demo_only, "hide_model": app.hide_model, "os": if cfg!(windows) { "Windows" } else if cfg!(target_os = "macos") { "Darwin" } else { "Linux" },
                    "adb": {"found": found, "version": if found { app.adb.version() } else { String::new() }, "installing": app.installing.load(Ordering::SeqCst), "can_download": Adb::can_download()},
                    "devices": devices, "profiles": run::profiles(), "default_profile": if app.study { "study" } else { "standard" }, "config": app.config, "run": run,
                }))
            }
            "/api/device" => {
                let id = query_value(&query, "id").unwrap_or_default();
                let out = app.adb.shell(&id, probe::PROBE, Duration::from_secs(30));
                if out.stdout.trim().is_empty() {
                    return send_json(req, 500, json!({"error": if out.stderr.trim().is_empty() { "the phone did not answer".to_string() } else { out.stderr.trim().chars().take(200).collect() }}));
                }
                let mut info = probe::parse_probe(&out.stdout);
                if app.hide_model || query_value(&query, "hide").as_deref() == Some("1") {
                    probe::hide_model(&mut info);
                }
                let modes = probe::plan_modes(info["device"]["cores"].as_array().map(|v| v.as_slice()).unwrap_or(&[]), info["has_taskset"].as_bool().unwrap_or(false), false);
                info["modes"] = json!(modes);
                send_json(req, 200, info)
            }
            "/api/run" => {
                let run = app.run.lock().unwrap().clone();
                match run {
                    None => send_json(req, 200, json!({"status": "idle", "events": []})),
                    Some(r) => {
                        let since: usize = query_value(&query, "since").and_then(|s| s.parse().ok()).unwrap_or(0);
                        let events: Vec<Value> = r.events.lock().unwrap().iter().skip(since).take(60).cloned().collect();
                        send_json(req, 200, json!({"status": r.status(), "events": events}))
                    }
                }
            }
            "/api/result" => {
                let run = app.run.lock().unwrap().clone();
                let found = run.and_then(|r| { let res = r.result.lock().unwrap().clone(); let file = r.file.lock().unwrap().clone(); res.zip(file) });
                match found {
                    Some((result, file)) => send_json(req, 200, json!({"file": file, "result": result})),
                    None => send_json(req, 404, json!({"error": "no result"})),
                }
            }
            "/api/reference" => {
                let data = Reference::get("devices.json").and_then(|f| serde_json::from_slice::<Value>(&f.data).ok()).unwrap_or_else(|| json!({"devices": []}));
                send_json(req, 200, data)
            }
            _ => send_json(req, 404, json!({"error": "not found"})),
        };
    }

    if is_post {
        let mut raw = String::new();
        let _ = req.as_reader().take(65536).read_to_string(&mut raw);
        let body: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
        return match path.as_str() {
            "/api/adb/install" => {
                if app.installing.swap(true, Ordering::SeqCst) {
                    return send_json(req, 200, json!({"ok": true}));
                }
                let outcome = app.adb.install_platform_tools();
                app.installing.store(false, Ordering::SeqCst);
                match outcome {
                    Ok(()) => send_json(req, 200, json!({"ok": true})),
                    Err(e) => send_json(req, 500, json!({"error": e.chars().take(200).collect::<String>()})),
                }
            }
            "/api/run" => {
                let mut slot = app.run.lock().unwrap();
                if slot.as_ref().map(|r| r.status() == "running").unwrap_or(false) {
                    return send_json(req, 409, json!({"error": "a run is already in progress"}));
                }
                let demo = body["demo"].as_bool().unwrap_or(false) || app.demo_only;
                let profile = body["profile"].as_str().filter(|p| run::profiles().get(*p).is_some()).unwrap_or("standard").to_string();
                let device = body["id"].as_str().map(str::to_string);
                if !demo && device.is_none() {
                    return send_json(req, 400, json!({"error": "no device selected"}));
                }
                let hide = app.hide_model || body["hide_model"].as_bool().unwrap_or(false);
                *slot = Some(Run::start(app.adb.clone(), device, profile, demo, body["credit"].as_str().unwrap_or("").to_string(), hide));
                send_json(req, 200, json!({"ok": true}))
            }
            "/api/run/cancel" => {
                if let Some(r) = app.run.lock().unwrap().as_ref() {
                    r.cancel();
                }
                send_json(req, 200, json!({"ok": true}))
            }
            "/api/result/credit" => {
                // add or change the optional credit line before the file is downloaded
                if let Some(r) = app.run.lock().unwrap().clone() {
                    let credit: String = body["credit"].as_str().unwrap_or("").trim().chars().take(80).collect();
                    let mut result = r.result.lock().unwrap();
                    if let Some(Value::Object(map)) = result.as_mut() {
                        map.remove("credit");
                        if !credit.is_empty() {
                            map.insert("credit".into(), json!(credit));
                        }
                        if !r.demo {
                            if let Some(file) = r.file.lock().unwrap().as_ref() {
                                let _ = std::fs::write(std::path::Path::new("results").join(file), Value::Object(map.clone()).to_string());
                            }
                        }
                    }
                }
                send_json(req, 200, json!({"ok": true}))
            }
            _ => send_json(req, 404, json!({"error": "not found"})),
        };
    }
    send_json(req, 405, json!({"error": "method not allowed"}))
}
