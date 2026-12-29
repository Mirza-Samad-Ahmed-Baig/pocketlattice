//! A stand-in for adb, for testing PocketLattice without a phone.
//!
//!     cargo build --example fake_adb
//!     POCKETLATTICE_ADB=target/debug/examples/fake_adb pocketlattice --no-open
//!
//! It answers the few adb commands PocketLattice uses and runs the x86-64 build of the
//! benchmark on this computer (through WSL on Windows), so probe, push, the streamed
//! run and the clean-up are all exercised with real measurements.
//! FAKE_STATE=unauthorized|offline|none and FAKE_ABI=... select other paths;
//! FAKE_CLUSTERS=1 pretends the last four processors form a slower cluster.
use std::process::{exit, Command};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let state = std::env::var("FAKE_STATE").unwrap_or_else(|_| "device".into());
    match a.as_slice() {
        ["version"] => println!("Android Debug Bridge version 1.0.41 (stand-in, for tests)"),
        ["devices", ..] => {
            println!("List of devices attached");
            if state != "none" {
                println!("FAKESERIAL0001         {state} product:demo model:Test_phone device:demo transport_id:1");
            }
        }
        ["-s", _, "push", ..] => println!("1 file pushed, 0 skipped."),
        ["-s", _, "shell", script] => shell(script),
        _ => exit(1),
    }
}

fn shell(script: &str) {
    if script.contains("pocketlattice:probe") {
        let abi = std::env::var("FAKE_ABI").unwrap_or_else(|_| "x86_64".into());
        // FAKE_LOOK=phone describes an imaginary eight-core phone, for screenshots of the interface
        let phone = std::env::var("FAKE_LOOK").map(|v| v == "phone").unwrap_or(false);
        let (maker, model, soc_maker, soc, release) = if phone { ("Acme", "Acme X1", "Example", "Octa 8100", "14") } else { ("Stand-in", "Test phone", "Generic", "x86-64", "0") };
        for (k, v) in [("ro.product.manufacturer", maker), ("ro.product.model", model), ("ro.product.device", "demo"), ("ro.soc.manufacturer", soc_maker),
                       ("ro.soc.model", soc), ("ro.board.platform", "demo"), ("ro.build.version.release", release), ("ro.build.version.sdk", "0"), ("ro.product.cpu.abi", abi.as_str())] {
            println!("prop:{k}={v}");
        }
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        if phone && n >= 8 {
            for i in 0..8 {
                println!("cpu:{i}:{}:{}", if i >= 6 { 1024 } else { 516 }, if i >= 6 { 2200000 } else { 1800000 });
            }
            for i in 0..8 {
                println!("part:{}", if i >= 6 { "0xd41" } else { "0xd05" });
            }
        } else {
            let clusters = std::env::var("FAKE_CLUSTERS").is_ok() && n >= 8;
            for i in 0..n {
                println!("cpu:{i}:{}:", if clusters && i >= n - 4 { 512 } else { 1024 });
            }
        }
        if phone {
            println!("feat: fp asimd aes pmull sha1 sha2 crc32 atomics asimdrdm sha3 sha512");
        }
        println!("has:taskset\nbattery:temperature:300\nbattery:level:80");
    } else if script.contains("pocketlattice:run") {
        let command = script.split_once("&&").map(|(_, c)| c.trim()).unwrap_or("");
        let mut words: Vec<&str> = command.split_whitespace().collect();
        let mask = if words.first() == Some(&"taskset") { let m = words[1]; words.drain(..2); Some(m) } else { None };
        let bench_args = &words[1..];
        let bin_dir = std::env::current_dir().unwrap().join("bin");
        let status = if cfg!(windows) {
            let d = bin_dir.to_string_lossy().replace('\\', "/");
            let wsl_dir = format!("/mnt/{}{}", d[..1].to_lowercase(), &d[2..]);
            let inner = format!("cd '{wsl_dir}' && {}./pqbench-x86_64 {}", mask.map(|m| format!("taskset {m} ")).unwrap_or_default(), bench_args.join(" "));
            Command::new("wsl").args(["-e", "bash", "-lc", &inner]).status()
        } else {
            let bench = bin_dir.join("pqbench-x86_64");
            match mask {
                Some(m) => Command::new("taskset").arg(m).arg(bench).args(bench_args).status(),
                None => Command::new(bench).args(bench_args).status(),
            }
        };
        exit(status.ok().and_then(|s| s.code()).unwrap_or(1));
    } else if script.contains("dumpsys battery") {
        println!("  temperature: 300");
    }
}
