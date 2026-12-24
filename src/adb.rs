//! A thin wrapper around adb, Android's debugging tool. Serial numbers stay inside this module.
use crate::util;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

pub struct Adb {
    path: Mutex<Option<PathBuf>>,
    serials: Mutex<HashMap<String, String>>, // opaque id -> serial
}

fn exe_name() -> &'static str {
    if cfg!(windows) { "adb.exe" } else { "adb" }
}

fn quiet(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let _ = cmd;
}

/// Run a program to completion, giving up after `timeout`.
pub fn exec(program: &Path, args: &[&str], timeout: Duration) -> Output {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    quiet(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Output { ok: false, stdout: String::new(), stderr: e.to_string() },
    };
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let t_out = std::thread::spawn(move || { let mut b = Vec::new(); let _ = so.read_to_end(&mut b); b });
    let t_err = std::thread::spawn(move || { let mut b = Vec::new(); let _ = se.read_to_end(&mut b); b });
    let deadline = Instant::now() + timeout;
    let mut ok = false;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => { ok = status.success(); break; }
            Ok(None) if Instant::now() > deadline => { let _ = child.kill(); let _ = child.wait(); break; }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => break,
        }
    }
    Output {
        ok,
        stdout: String::from_utf8_lossy(&t_out.join().unwrap_or_default()).into_owned(),
        stderr: String::from_utf8_lossy(&t_err.join().unwrap_or_default()).into_owned(),
    }
}

impl Adb {
    pub fn new() -> Self {
        let adb = Adb { path: Mutex::new(None), serials: Mutex::new(HashMap::new()) };
        adb.locate();
        adb
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.path.lock().unwrap().clone()
    }

    /// Look for adb: an explicit override, the PATH, this folder's tools, then the usual SDK locations.
    pub fn locate(&self) -> bool {
        let exe = exe_name();
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(p) = std::env::var("POCKETLATTICE_ADB") { candidates.push(p.into()); }
        if let Some(paths) = std::env::var_os("PATH") {
            candidates.extend(std::env::split_paths(&paths).map(|d| d.join(exe)));
        }
        candidates.push(Path::new("tools").join("platform-tools").join(exe));
        for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
            if let Ok(p) = std::env::var(var) { candidates.push(Path::new(&p).join("platform-tools").join(exe)); }
        }
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            let home = PathBuf::from(home);
            for rel in ["AppData/Local/Android/Sdk/platform-tools", "Library/Android/sdk/platform-tools", "Android/Sdk/platform-tools"] {
                candidates.push(home.join(rel).join(exe));
            }
        }
        let found = candidates.into_iter().find(|c| c.is_file());
        let ok = found.is_some();
        *self.path.lock().unwrap() = found;
        ok
    }

    pub fn run(&self, args: &[&str], timeout: Duration) -> Output {
        match self.path() {
            Some(p) => exec(&p, args, timeout),
            None => Output { ok: false, stdout: String::new(), stderr: "adb was not found".into() },
        }
    }

    pub fn version(&self) -> String {
        self.run(&["version"], Duration::from_secs(10)).stdout.lines().next().unwrap_or("").trim().to_string()
    }

    pub fn devices(&self) -> Vec<Value> {
        let out = self.run(&["devices", "-l"], Duration::from_secs(15));
        let mut list = Vec::new();
        let mut serials = self.serials.lock().unwrap();
        for line in out.stdout.lines().skip(1) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 2 { continue; }
            let id = util::sha256_hex(format!("pocketlattice{}", parts[0]).as_bytes())[..12].to_string();
            serials.insert(id.clone(), parts[0].to_string());
            let model = parts[2..].iter().find_map(|p| p.strip_prefix("model:")).unwrap_or("").replace('_', " ");
            list.push(json!({"id": id, "state": parts[1], "model": model}));
        }
        list
    }

    fn serial(&self, id: &str) -> Option<String> {
        if let Some(s) = self.serials.lock().unwrap().get(id) { return Some(s.clone()); }
        self.devices();
        self.serials.lock().unwrap().get(id).cloned()
    }

    pub fn shell(&self, id: &str, script: &str, timeout: Duration) -> Output {
        match self.serial(id) {
            Some(serial) => self.run(&["-s", &serial, "shell", script], timeout),
            None => Output { ok: false, stdout: String::new(), stderr: "that phone is no longer connected".into() },
        }
    }

    /// Start a shell command and hand back the running process, so its output can be followed line by line.
    pub fn spawn_shell(&self, id: &str, script: &str) -> Result<Child, String> {
        let path = self.path().ok_or("adb was not found")?;
        let serial = self.serial(id).ok_or("that phone is no longer connected")?;
        let mut cmd = Command::new(path);
        cmd.args(["-s", &serial, "shell", script]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        quiet(&mut cmd);
        cmd.spawn().map_err(|e| e.to_string())
    }

    pub fn push(&self, id: &str, local: &Path, remote: &str) -> Output {
        match self.serial(id) {
            Some(serial) => self.run(&["-s", &serial, "push", &local.to_string_lossy(), remote], Duration::from_secs(120)),
            None => Output { ok: false, stdout: String::new(), stderr: "that phone is no longer connected".into() },
        }
    }

    pub fn can_download() -> bool {
        cfg!(any(windows, target_os = "macos", target_os = "linux"))
    }

    /// Download Google's platform-tools into ./tools. Only called when the user asks for it.
    pub fn install_platform_tools(&self) -> Result<(), String> {
        let os = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "darwin" } else { "linux" };
        let url = format!("https://dl.google.com/android/repository/platform-tools-latest-{os}.zip");
        let resp = ureq::get(&url).timeout(Duration::from_secs(180)).call().map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        resp.into_reader().take(200 * 1024 * 1024).read_to_end(&mut data).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| e.to_string())?;
        std::fs::create_dir_all("tools").map_err(|e| e.to_string())?;
        archive.extract("tools").map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(entries) = std::fs::read_dir("tools/platform-tools") {
                for e in entries.flatten() {
                    if e.path().is_file() { let _ = std::fs::set_permissions(e.path(), std::fs::Permissions::from_mode(0o755)); }
                }
            }
        }
        if self.locate() { Ok(()) } else { Err("adb was downloaded but could not be found".into()) }
    }
}
