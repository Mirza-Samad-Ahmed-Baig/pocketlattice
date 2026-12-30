//! One benchmark run. Events are appended to a list that the browser polls.
use crate::adb::Adb;
use crate::probe::{binary_for, hide_model, parse_probe, plan_modes, PROBE};
use crate::{util, Bins, Sample, SCHEMA, VERSION};
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REMOTE_DIR: &str = "/data/local/tmp/pocketlattice";

pub fn profiles() -> Value {
    json!({
        "quick": {"iterations": 150, "repeats": 1, "cooldown_s": 4, "label": "Quick", "about": "about 1 minute"},
        "standard": {"iterations": 300, "repeats": 2, "cooldown_s": 8, "label": "Standard", "about": "about 3 minutes"},
        "thorough": {"iterations": 500, "repeats": 3, "cooldown_s": 12, "label": "Thorough", "about": "about 6 minutes"},
        "study": {"iterations": 500, "repeats": 3, "cooldown_s": 12, "label": "Full study", "about": "about 10 minutes", "extended": true,
                  "note": "also every kind of core, every parameter set, hybrids, hash-based signatures, whole TLS 1.3 handshakes, sporadic use and a minute of sustained load"},
    })
}

/// What the extended part of a study run adds: timed operations, and two-second windows of sustained load.
const EXT_SETS: &str = "params,hybrid,slh,tls,sparse";
const EXT_OPS: u64 = 47;
const CORE_OPS: u64 = 20;
const SUSTAIN_SECONDS: u64 = 60;
const SUSTAIN_WINDOWS: u64 = (SUSTAIN_SECONDS + 20) / 2;

/// Everything one invocation of the benchmark printed.
#[derive(Default)]
struct Output {
    ops: Map<String, Value>,
    sizes: Map<String, Value>,
    skipped: Vec<Value>,
    sustain: Option<Value>,
    windows: Vec<Value>,
    err: String,
}

enum Stop {
    Cancelled,
    Failed(String),
}

pub struct Run {
    pub events: Mutex<Vec<Value>>,
    pub status: Mutex<&'static str>,
    pub result: Mutex<Option<Value>>,
    pub file: Mutex<Option<String>>,
    pub demo: bool,
    cancelled: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl Run {
    pub fn start(adb: Arc<Adb>, device: Option<String>, profile: String, demo: bool, credit: String, hide: bool) -> Arc<Run> {
        let run = Arc::new(Run {
            events: Mutex::new(Vec::new()),
            status: Mutex::new("running"),
            result: Mutex::new(None),
            file: Mutex::new(None),
            demo,
            cancelled: AtomicBool::new(false),
            child: Mutex::new(None),
        });
        let r = run.clone();
        std::thread::spawn(move || {
            let outcome = if demo { r.replay() } else { r.measure(&adb, device.as_deref().unwrap_or(""), &profile, credit.trim(), hide) };
            match outcome {
                Ok(()) => {}
                Err(Stop::Cancelled) => { *r.status.lock().unwrap() = "cancelled"; r.emit("cancelled", json!({})); }
                Err(Stop::Failed(message)) => { *r.status.lock().unwrap() = "error"; r.emit("error", json!({"message": message})); }
            }
        });
        run
    }

    pub fn status(&self) -> &'static str {
        *self.status.lock().unwrap()
    }

    fn emit(&self, kind: &str, data: Value) {
        let mut events = self.events.lock().unwrap();
        let mut obj = Map::new();
        obj.insert("i".into(), json!(events.len()));
        obj.insert("kind".into(), json!(kind));
        if let Value::Object(fields) = data {
            obj.extend(fields);
        }
        events.push(Value::Object(obj));
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }

    fn stopped(&self) -> Result<(), Stop> {
        if self.cancelled.load(Ordering::SeqCst) { Err(Stop::Cancelled) } else { Ok(()) }
    }

    /// Sleep in small steps so that a cancel is noticed quickly.
    fn pause(&self, seconds: f64) -> Result<(), Stop> {
        let mut left = seconds;
        while left > 0.0 {
            self.stopped()?;
            std::thread::sleep(Duration::from_millis(50));
            left -= 0.05;
        }
        self.stopped()
    }

    fn battery(&self, adb: &Adb, dev: &str) -> Value {
        let out = adb.shell(dev, "dumpsys battery | grep temperature", Duration::from_secs(10)).stdout;
        let digits: String = out.chars().filter(|c| c.is_ascii_digit()).collect();
        digits.parse::<f64>().map(|t| json!(t / 10.0)).unwrap_or(Value::Null)
    }

    /// How busy the phone is (one-minute load average), Android's own thermal status (0 is "none"),
    /// and the processor and skin temperatures its thermal service reports. Phones rarely let the
    /// shell read their temperature sensors directly; this service is the way that works.
    fn conditions(&self, adb: &Adb, dev: &str) -> Map<String, Value> {
        let out = adb.shell(dev, "echo \"load:$(cat /proc/loadavg)\"; dumpsys thermalservice 2>/dev/null | grep -E 'Thermal Status|Current temperatures from HAL|mName=(CPU|SKIN),'", Duration::from_secs(10)).stdout;
        parse_conditions(&out)
    }

    // ---------------------------------------------------------------- a real phone
    fn measure(&self, adb: &Adb, dev: &str, profile: &str, credit: &str, hide: bool) -> Result<(), Stop> {
        let result = self.measure_inner(adb, dev, profile, credit, hide);
        // always remove the benchmark from the phone, whatever happened
        let cleaned = adb.shell(dev, &format!("rm -rf {REMOTE_DIR}"), Duration::from_secs(15)).ok;
        self.emit("cleanup", json!({"text": if cleaned { "Benchmark removed from the phone" } else { "Could not confirm removal; delete /data/local/tmp/pocketlattice if it exists" }}));
        if result.is_ok() {
            *self.status.lock().unwrap() = "done";
            self.emit("done", json!({"file": self.file.lock().unwrap().clone()}));
        }
        result
    }

    fn measure_inner(&self, adb: &Adb, dev: &str, profile: &str, credit: &str, hide: bool) -> Result<(), Stop> {
        let all = profiles();
        let prof = &all[profile];
        let (iterations, repeats, cooldown) = (prof["iterations"].as_u64().unwrap_or(300), prof["repeats"].as_u64().unwrap_or(1), prof["cooldown_s"].as_f64().unwrap_or(8.0));

        self.emit("phase", json!({"name": "inspect", "text": "Reading device information"}));
        let mut probe = parse_probe(&adb.shell(dev, PROBE, Duration::from_secs(30)).stdout);
        if hide {
            hide_model(&mut probe); // from here on the phone's name exists nowhere in this run
        }
        let abi = probe["device"]["abi"].as_str().unwrap_or("").to_string();
        let name = binary_for(&abi).ok_or_else(|| Stop::Failed(format!("This phone reports the processor type '{abi}', which PocketLattice has no benchmark for yet.")))?;
        let binary = Bins::get(name).ok_or_else(|| Stop::Failed(format!("The benchmark for {abi} is missing from this build of PocketLattice.")))?;
        let sha = util::sha256_hex(&binary.data);
        let extended = prof["extended"].as_bool().unwrap_or(false);
        let modes = plan_modes(probe["device"]["cores"].as_array().map(|v| v.as_slice()).unwrap_or(&[]), probe["has_taskset"].as_bool().unwrap_or(false), extended);
        let total = modes.len() as u64 * repeats;
        // a 64-bit phone that still runs 32-bit programs is measured once more with the 32-bit build
        let bins32 = if extended && abi == "arm64-v8a" && probe["device"]["abi32"].as_str().unwrap_or("").starts_with("armeabi-v7a") { Bins::get("pqbench-arm") } else { None };
        self.emit("plan", json!({"device": probe["device"], "modes": modes, "repeats": repeats, "iterations": iterations, "total_runs": total,
            "extended": extended, "extended_steps": if extended { EXT_OPS + SUSTAIN_WINDOWS + if bins32.is_some() { CORE_OPS } else { 0 } } else { 0 }}));

        self.emit("phase", json!({"name": "push", "text": "Copying the benchmark to the phone's temporary folder"}));
        let local = std::env::temp_dir().join(format!("pocketlattice-{}", util::hex(&util::random_bytes(6))));
        std::fs::write(&local, &binary.data).map_err(|e| Stop::Failed(format!("Could not prepare the benchmark on this computer: {e}")))?;
        adb.shell(dev, &format!("rm -rf {REMOTE_DIR}; mkdir -p {REMOTE_DIR}"), Duration::from_secs(20));
        let pushed = adb.push(dev, &local, &format!("{REMOTE_DIR}/pqbench"));
        let _ = std::fs::remove_file(&local);
        if !pushed.ok {
            let why = if pushed.stderr.trim().is_empty() { pushed.stdout } else { pushed.stderr };
            return Err(Stop::Failed(format!("Could not copy the benchmark to the phone: {}", why.trim().chars().take(200).collect::<String>())));
        }
        adb.shell(dev, &format!("chmod 755 {REMOTE_DIR}/pqbench"), Duration::from_secs(15));

        let mut runs: Vec<Value> = Vec::new();
        let mut meta = Map::new();
        let mut sizes = Map::new();
        let mut done = 0u64;
        for rep in 1..=repeats {
            for m in &modes {
                self.stopped()?;
                let mode = m["mode"].as_str().unwrap_or("unpinned");
                let before = self.battery(adb, dev);
                let cond = self.conditions(adb, dev);
                self.emit("run_start", json!({"mode": mode, "cpu": m["cpu"], "rep": rep, "index": done, "total": total, "battery_temp_c": before}));
                let prefix = m["cpu"].as_u64().map(|c| format!("taskset {:x} ", 1u64 << c)).unwrap_or_default();
                let script = format!("# pocketlattice:run\ncd {REMOTE_DIR} && {prefix}./pqbench {iterations} {mode}-{rep}");
                let out = self.stream(adb, dev, &script, "op", mode, rep, &mut meta)?;
                let after = self.battery(adb, dev);
                for (alg, size) in out.sizes { sizes.insert(alg, size); }
                let (ops, err) = (out.ops, out.err);
                if ops.is_empty() {
                    self.emit("run_end", json!({"mode": mode, "rep": rep, "ok": false, "reason": if err.is_empty() { "no output".to_string() } else { err }}));
                } else {
                    let mut run = json!({"mode": mode, "cpu": m["cpu"], "rep": rep, "battery_temp_c_before": before, "battery_temp_c_after": after, "ops": ops});
                    for (k, v) in cond {
                        run[format!("{k}_before")] = v;
                    }
                    runs.push(run);
                    self.emit("run_end", json!({"mode": mode, "rep": rep, "ok": true, "battery_temp_c": after}));
                }
                done += 1;
                if done < total {
                    self.emit("cooldown", json!({"seconds": cooldown}));
                    self.pause(cooldown)?;
                }
            }
        }
        if runs.is_empty() {
            return Err(Stop::Failed("The benchmark produced no measurements on this phone.".into()));
        }

        // ---- the extended part of a study run: on the fastest core where the phone lets us choose
        let mut extended_part = None;
        if extended {
            let m = &modes[0];
            let mode = m["mode"].as_str().unwrap_or("unpinned");
            let prefix = m["cpu"].as_u64().map(|c| format!("taskset {:x} ", 1u64 << c)).unwrap_or_default();
            let ext_iterations = iterations.min(300);
            let mut ignored = Map::new();
            self.emit("cooldown", json!({"seconds": cooldown}));
            self.pause(cooldown)?;
            let before = self.battery(adb, dev);
            self.emit("ext_start", json!({"part": "algorithms", "mode": mode, "cpu": m["cpu"], "text": "Every parameter set, hybrids and hash-based signatures", "battery_temp_c": before}));
            let script = format!("# pocketlattice:run\ncd {REMOTE_DIR} && {prefix}./pqbench {ext_iterations} extended {EXT_SETS}");
            let algos = self.stream(adb, dev, &script, "ext_op", mode, 1, &mut ignored)?;
            for (alg, size) in &algos.sizes { sizes.insert(alg.clone(), size.clone()); }
            self.emit("cooldown", json!({"seconds": cooldown}));
            self.pause(cooldown)?;
            let before_load = self.battery(adb, dev);
            self.emit("ext_start", json!({"part": "sustained", "mode": mode, "cpu": m["cpu"], "text": "A minute of sustained load", "battery_temp_c": before_load}));
            let script = format!("# pocketlattice:run\ncd {REMOTE_DIR} && {prefix}./pqbench 10 sustained sustain:{SUSTAIN_SECONDS}");
            let load = self.stream(adb, dev, &script, "ext_op", mode, 1, &mut ignored)?;
            let after_load = self.battery(adb, dev);
            let mut build32 = None;
            if let Some(bin) = bins32 {
                self.emit("cooldown", json!({"seconds": cooldown}));
                self.pause(cooldown)?;
                let local = std::env::temp_dir().join(format!("pocketlattice-{}", util::hex(&util::random_bytes(6))));
                let pushed = std::fs::write(&local, &bin.data).is_ok() && adb.push(dev, &local, &format!("{REMOTE_DIR}/pqbench32")).ok;
                let _ = std::fs::remove_file(&local);
                if pushed {
                    adb.shell(dev, &format!("chmod 755 {REMOTE_DIR}/pqbench32"), Duration::from_secs(15));
                    self.emit("ext_start", json!({"part": "build32", "mode": mode, "cpu": m["cpu"], "text": "The same measurements built as 32-bit code", "battery_temp_c": self.battery(adb, dev)}));
                    let script = format!("# pocketlattice:run\ncd {REMOTE_DIR} && {prefix}./pqbench32 {ext_iterations} build32 core");
                    let out = self.stream(adb, dev, &script, "ext_op", mode, 1, &mut ignored)?;
                    if !out.ops.is_empty() {
                        build32 = Some(json!({"abi": "armeabi-v7a", "binary_sha256": util::sha256_hex(&bin.data), "iterations": ext_iterations, "ops": out.ops}));
                    }
                }
            }
            if algos.ops.is_empty() && load.windows.is_empty() {
                self.emit("run_end", json!({"mode": "extended", "rep": 1, "ok": false, "reason": if algos.err.is_empty() { "no output".to_string() } else { algos.err.clone() }}));
            } else {
                let mut part = json!({"mode": mode, "cpu": m["cpu"], "iterations": ext_iterations, "sets": EXT_SETS,
                    "battery_temp_c_before": before, "ops": algos.ops, "skipped": algos.skipped});
                if let Some(mut head) = load.sustain {
                    head["windows"] = json!(load.windows);
                    head["battery_temp_c_before"] = before_load;
                    head["battery_temp_c_after"] = after_load;
                    part["sustained"] = head;
                }
                if let Some(b) = build32 {
                    part["build32"] = b;
                }
                extended_part = Some(part);
            }
        }

        let mut benchmark = Map::new();
        benchmark.insert("binary_sha256".into(), json!(sha));
        benchmark.extend(meta);
        if !sizes.is_empty() {
            benchmark.insert("sizes".into(), Value::Object(sizes));
        }
        if let Some(on) = probe["battery_saver"].as_bool() {
            benchmark.insert("battery_saver".into(), json!(on));
        }
        for key in ["battery_level", "battery_health", "battery_status", "battery_cycles"] {
            if let Some(v) = probe[key].as_i64() {
                benchmark.insert(key.into(), json!(v));
            }
        }
        let mut result = json!({
            "schema": SCHEMA, "tool_version": VERSION, "run_id": util::uuid4(), "created_utc": util::utc_iso(), "demo": false,
            "profile": profile, "host_os": host_os(), "device": probe["device"], "benchmark": benchmark, "modes": modes,
            "summary": summarise(&runs), "runs": runs,
        });
        if let Some(part) = extended_part {
            result["extended"] = part;
        }
        if hide {
            result["anonymised"] = json!(true);
        }
        if !credit.is_empty() {
            result["credit"] = json!(credit.chars().take(80).collect::<String>());
        }
        let slug: String = format!("{}-{}", probe["device"]["manufacturer"].as_str().unwrap_or(""), probe["device"]["model"].as_str().unwrap_or(""))
            .chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let slug = slug.trim_matches('-');
        let file = format!("pocketlattice-{}-{}.json", if slug.is_empty() { "device" } else { slug }, util::utc_compact());
        std::fs::create_dir_all("results").and_then(|_| std::fs::write(std::path::Path::new("results").join(&file), result.to_string()))
            .map_err(|e| Stop::Failed(format!("The measurement finished but the results file could not be saved: {e}")))?;
        *self.result.lock().unwrap() = Some(result);
        *self.file.lock().unwrap() = Some(file);
        Ok(())
    }

    /// Run the benchmark and follow its output: one JSON object per line.
    fn stream(&self, adb: &Adb, dev: &str, script: &str, event: &str, mode: &str, rep: u64, meta: &mut Map<String, Value>) -> Result<Output, Stop> {
        let mut child = adb.spawn_shell(dev, script).map_err(Stop::Failed)?;
        let stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        *self.child.lock().unwrap() = Some(child);
        let mut got = Output::default();
        if let Some(out) = stdout {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                let line = line.trim();
                if !line.starts_with('{') {
                    if !line.is_empty() { got.err = line.chars().take(200).collect(); }
                    continue;
                }
                let Ok(Value::Object(mut msg)) = serde_json::from_str::<Value>(line) else { continue };
                match msg.remove("type").as_ref().and_then(|t| t.as_str()) {
                    Some("start") => {
                        for key in ["openssl", "body_bytes", "iterations", "cpu_settings", "clock_res_ns", "timer_overhead_ns"] {
                            if let Some(v) = msg.get(key) { meta.insert(key.into(), v.clone()); }
                        }
                    }
                    Some("end") => {
                        // the most memory the benchmark ever held, over all its runs
                        let seen = meta.get("max_rss_kb").and_then(|v| v.as_u64()).unwrap_or(0);
                        if let Some(kb) = msg.get("max_rss_kb").and_then(|v| v.as_u64()) { meta.insert("max_rss_kb".into(), json!(kb.max(seen))); }
                    }
                    Some("op") => {
                        let Some(Value::String(name)) = msg.remove("name") else { continue };
                        let mut fields = Map::new();
                        fields.insert("mode".into(), json!(mode));
                        fields.insert("rep".into(), json!(rep));
                        fields.insert("name".into(), json!(name));
                        fields.extend(msg.clone());
                        if event == "op" {
                            self.emit("op", Value::Object(fields));
                        } else {
                            fields.remove("samples_ns"); // the extended operations are listed, not drawn dot by dot
                            self.emit(event, Value::Object(fields));
                        }
                        got.ops.insert(name, Value::Object(msg));
                    }
                    Some("size") => {
                        if let Some(Value::String(alg)) = msg.remove("alg") { got.sizes.insert(alg, Value::Object(msg)); }
                    }
                    Some("skip") => got.skipped.push(Value::Object(msg)),
                    Some("sustain_start") => got.sustain = Some(Value::Object(msg)),
                    Some("sustain") => {
                        // every fifth window (ten seconds) also ask Android for the processor's temperature
                        if got.windows.len() % 5 == 0 {
                            for (k, v) in self.conditions(adb, dev) {
                                if k.ends_with("_temp_c") || k == "thermal_status" { msg.insert(k, v); }
                            }
                        }
                        self.emit("sustain", Value::Object(msg.clone()));
                        got.windows.push(Value::Object(msg));
                    }
                    _ => {}
                }
            }
        }
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.wait();
        }
        if got.ops.is_empty() && got.windows.is_empty() && got.err.is_empty() {
            if let Some(e) = stderr.as_mut() {
                let mut s = String::new();
                let _ = e.take(2000).read_to_string(&mut s);
                got.err = s.trim().chars().take(200).collect();
            }
        }
        self.stopped()?;
        Ok(got)
    }

    // ---------------------------------------------------------------- the recorded run
    fn replay(&self) -> Result<(), Stop> {
        let file = Sample::get("demo-run.json").ok_or_else(|| Stop::Failed("The demo recording is missing from this build.".into()))?;
        let mut rec: Value = serde_json::from_slice(&file.data).map_err(|e| Stop::Failed(format!("The demo recording could not be read: {e}")))?;
        let runs = rec["runs"].as_array().cloned().unwrap_or_default();
        let total = runs.len();
        let repeats = runs.iter().filter_map(|r| r["rep"].as_u64()).max().unwrap_or(1);
        self.emit("phase", json!({"name": "inspect", "text": "Reading device information"}));
        self.pause(0.7)?;
        self.emit("plan", json!({"device": rec["device"], "modes": rec["modes"], "repeats": repeats, "iterations": rec["benchmark"]["iterations"], "total_runs": total}));
        self.emit("phase", json!({"name": "push", "text": "Copying the benchmark to the phone's temporary folder"}));
        self.pause(0.9)?;
        for (index, run) in runs.iter().enumerate() {
            self.emit("run_start", json!({"mode": run["mode"], "cpu": run["cpu"], "rep": run["rep"], "index": index, "total": total, "battery_temp_c": run["battery_temp_c_before"]}));
            if let Some(ops) = run["ops"].as_object() {
                for (name, op) in ops {
                    self.pause(0.16)?;
                    let mut event = Map::new();
                    event.insert("mode".into(), run["mode"].clone());
                    event.insert("rep".into(), run["rep"].clone());
                    event.insert("name".into(), json!(name));
                    if let Value::Object(fields) = op { event.extend(fields.clone()); }
                    self.emit("op", Value::Object(event));
                }
            }
            self.emit("run_end", json!({"mode": run["mode"], "rep": run["rep"], "ok": true, "battery_temp_c": run["battery_temp_c_after"]}));
            if index + 1 < total {
                self.emit("cooldown", json!({"seconds": 1.2}));
                self.pause(1.2)?;
            }
        }
        rec["demo"] = json!(true);
        *self.result.lock().unwrap() = Some(rec);
        *self.file.lock().unwrap() = Some("pocketlattice-demo.json".into());
        *self.status.lock().unwrap() = "done";
        self.emit("cleanup", json!({"text": "Benchmark removed from the phone"}));
        self.emit("done", json!({"file": "pocketlattice-demo.json"}));
        Ok(())
    }
}

fn host_os() -> &'static str {
    if cfg!(windows) { "Windows" } else if cfg!(target_os = "macos") { "Darwin" } else { "Linux" }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n == 0 { 0.0 } else if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// Per mode and operation: the median of the runs' medians, their range, and the worst 99th percentile.
pub fn summarise(runs: &[Value]) -> Value {
    let mut out = Map::new();
    let mut modes: Vec<&str> = Vec::new();
    for r in runs {
        if let Some(m) = r["mode"].as_str() { if !modes.contains(&m) { modes.push(m); } }
    }
    for mode in modes {
        let sel: Vec<&Value> = runs.iter().filter(|r| r["mode"] == mode).collect();
        let mut per_op = Map::new();
        if let Some(first) = sel.first().and_then(|r| r["ops"].as_object()) {
            for op in first.keys() {
                let meds: Vec<f64> = sel.iter().filter_map(|r| r["ops"][op]["median_us"].as_f64()).collect();
                let p99 = sel.iter().filter_map(|r| r["ops"][op]["p99_us"].as_f64()).fold(f64::MIN, f64::max);
                let (lo, hi) = (meds.iter().cloned().fold(f64::MAX, f64::min), meds.iter().cloned().fold(f64::MIN, f64::max));
                per_op.insert(op.clone(), json!({"median_us": median(meds.clone()), "min_run_median_us": lo, "max_run_median_us": hi, "p99_us": p99, "runs": meds.len()}));
            }
        }
        out.insert(mode.to_string(), Value::Object(per_op));
    }
    Value::Object(out)
}

/// Check that a results file has the shape PocketLattice writes. Returns a short description or the first problem.
pub fn validate(result: &Value) -> Result<String, String> {
    if result["schema"] != SCHEMA { return Err(format!("schema is {} and not \"{SCHEMA}\"", result["schema"])); }
    for key in ["run_id", "created_utc", "device", "benchmark", "runs", "summary"] {
        if result.get(key).is_none() { return Err(format!("the field \"{key}\" is missing")); }
    }
    let device = &result["device"];
    if device["model"].as_str().unwrap_or("").is_empty() { return Err("device.model is empty".into()); }
    let runs = result["runs"].as_array().ok_or("runs is not a list")?;
    if runs.is_empty() { return Err("there are no runs".into()); }
    let mut calls = 0u64;
    for (i, run) in runs.iter().enumerate() {
        let ops = run["ops"].as_object().ok_or(format!("run {i} has no operations"))?;
        for needed in ["pq-768-65|attest", "classical|attest", "ML-DSA-65|sign", "ML-KEM-768|encaps"] {
            if !ops.contains_key(needed) { return Err(format!("run {i} lacks the operation {needed}")); }
        }
        for (name, op) in ops {
            calls += check_op(&format!("run {i}"), name, op)?;
        }
    }
    if let Some(ext) = result.get("extended") {
        let ops = ext["ops"].as_object().ok_or("the extended part has no operations")?;
        for (name, op) in ops {
            calls += check_op("extended part", name, op)?;
        }
        if let Some(ops) = ext["build32"]["ops"].as_object() {
            for (name, op) in ops {
                calls += check_op("32-bit build", name, op)?;
            }
        }
        if let Some(load) = ext.get("sustained") {
            let windows = load["windows"].as_array().ok_or("the sustained-load part has no windows")?;
            if windows.iter().any(|w| w["calls"].as_u64().is_none() || w["phase"].as_str().is_none()) {
                return Err("a sustained-load window lacks its phase or its number of calls".into());
            }
        }
    }
    let text = result.to_string().to_lowercase();
    for forbidden in ["serialno", "imei", "\"serial\""] {
        if text.contains(forbidden) { return Err(format!("the file contains \"{forbidden}\", which PocketLattice never writes")); }
    }
    Ok(format!("{} {} · Android {} · {} runs · {} timed calls", device["manufacturer"].as_str().unwrap_or(""), device["model"].as_str().unwrap_or(""), device["android_release"].as_str().unwrap_or("?"), runs.len(), calls))
}

/// One timed operation: the samples are all there, positive, and give the stated median. Returns the number of calls.
/// Reads the output of the `conditions` command. Temperatures are taken from the live section
/// ("Current temperatures from HAL"), not from the cached one above it.
fn parse_conditions(out: &str) -> Map<String, Value> {
    let mut got = Map::new();
    let mut live = false;
    for line in out.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("load:") {
            if let Some(v) = rest.split_whitespace().next().and_then(|w| w.parse::<f64>().ok()) { got.insert("load".into(), json!(v)); }
        } else if line.starts_with("Thermal Status") {
            if let Some(v) = line.rsplit(':').next().and_then(|w| w.trim().parse::<u64>().ok()) { got.insert("thermal_status".into(), json!(v)); }
        } else if line.starts_with("Current temperatures from HAL") {
            live = true;
        } else if live && line.starts_with("Temperature{") {
            let value = line.split("mValue=").nth(1).and_then(|r| r.split(',').next()).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| *v > -40.0 && *v < 150.0);
            let key = if line.contains("mName=CPU,") { "cpu_temp_c" } else if line.contains("mName=SKIN,") { "skin_temp_c" } else { continue };
            if let Some(v) = value { got.entry(key).or_insert(json!((v * 10.0).round() / 10.0)); }
        }
    }
    got
}

fn check_op(place: &str, name: &str, op: &Value) -> Result<u64, String> {
    let n = op["n"].as_u64().ok_or(format!("{place}, {name}: n is missing"))?;
    let samples = op["samples_ns"].as_array().ok_or(format!("{place}, {name}: samples are missing"))?;
    if n == 0 || samples.len() as u64 != n { return Err(format!("{place}, {name}: {} samples for n = {n}", samples.len())); }
    let med = op["median_us"].as_f64().ok_or(format!("{place}, {name}: median is missing"))?;
    let mut s: Vec<f64> = samples.iter().filter_map(|v| v.as_f64()).map(|v| v / 1000.0).collect();
    if s.len() as u64 != n || s.iter().any(|v| *v <= 0.0) { return Err(format!("{place}, {name}: a sample is not a positive number")); }
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let recomputed = s[((n - 1) as f64 * 0.5) as usize];
    if (recomputed - med).abs() > 0.02 + med * 1e-3 { return Err(format!("{place}, {name}: stated median {med} does not match the samples ({recomputed:.2})")); }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_load_and_live_temperatures() {
        let out = "load:1.25 0.80 0.60 2/900 1234\nThermal Status: 1\nCached temperatures:\n\tTemperature{mValue=46.6, mType=0, mName=CPU, mStatus=0}\nCurrent temperatures from HAL:\n\tTemperature{mValue=34.84, mType=0, mName=CPU, mStatus=0}\n\tTemperature{mValue=34.0, mType=3, mName=SKIN, mStatus=0}\n";
        let c = parse_conditions(out);
        assert_eq!((c["load"].as_f64(), c["thermal_status"].as_u64(), c["cpu_temp_c"].as_f64(), c["skin_temp_c"].as_f64()), (Some(1.25), Some(1), Some(34.8), Some(34.0)));
        assert!(parse_conditions("load:\n").is_empty());
    }

    #[test]
    fn the_extended_part_is_checked_too() {
        let mut rec: Value = serde_json::from_slice(&Sample::get("demo-run.json").unwrap().data).unwrap();
        rec["extended"] = json!({"mode": "fast", "ops": {"ML-KEM-512|encaps": {"n": 3, "median_us": 2.0, "samples_ns": [1000, 2000, 3000]}},
            "sustained": {"windows": [{"phase": "load", "calls": 10}]}});
        validate(&rec).unwrap();
        rec["extended"]["ops"]["ML-KEM-512|encaps"]["median_us"] = json!(9.0);
        assert!(validate(&rec).is_err());
    }

    #[test]
    fn summary_is_the_median_of_runs() {
        let runs: Vec<Value> = [(10.0, 50.0), (12.0, 40.0), (11.0, 90.0)].iter().map(|(m, p)| json!({"mode": "fast", "ops": {"a": {"median_us": m, "p99_us": p}}})).collect();
        let s = &summarise(&runs)["fast"]["a"];
        assert_eq!((s["median_us"].as_f64(), s["min_run_median_us"].as_f64(), s["max_run_median_us"].as_f64(), s["p99_us"].as_f64(), s["runs"].as_u64()), (Some(11.0), Some(10.0), Some(12.0), Some(90.0), Some(3)));
    }

    #[test]
    fn the_demo_recording_is_valid() {
        let rec: Value = serde_json::from_slice(&Sample::get("demo-run.json").unwrap().data).unwrap();
        validate(&rec).unwrap();
    }

    #[test]
    fn a_tampered_file_is_rejected() {
        let mut rec: Value = serde_json::from_slice(&Sample::get("demo-run.json").unwrap().data).unwrap();
        rec["runs"][0]["ops"]["pq-768-65|attest"]["median_us"] = json!(1.0);
        assert!(validate(&rec).is_err());
    }
}
