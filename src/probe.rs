//! What the phone tells us about itself, and which cores to measure on.
use serde_json::{json, Value};

/// Shell script run on the phone. It only reads system properties and CPU information.
pub const PROBE: &str = r#"# pocketlattice:probe
for p in ro.product.manufacturer ro.product.model ro.product.device ro.soc.manufacturer ro.soc.model ro.board.platform ro.hardware ro.build.version.release ro.build.version.sdk ro.product.cpu.abi; do echo "prop:$p=$(getprop $p)"; done
for d in /sys/devices/system/cpu/cpu[0-9]*; do n=${d##*cpu}; echo "cpu:$n:$(cat $d/cpu_capacity 2>/dev/null):$(cat $d/cpufreq/cpuinfo_max_freq 2>/dev/null)"; done
grep "CPU part" /proc/cpuinfo | while read a b c part; do echo "part:$part"; done
command -v taskset >/dev/null 2>&1 && echo "has:taskset"
dumpsys battery 2>/dev/null | grep -E "temperature|level" | while read k v; do echo "battery:$k$v"; done
"#;

/// Android ABI -> name of the embedded benchmark binary.
pub fn binary_for(abi: &str) -> Option<&'static str> {
    match abi {
        "arm64-v8a" => Some("pqbench-arm64"),
        "armeabi-v7a" => Some("pqbench-arm"),
        "x86_64" => Some("pqbench-x86_64"),
        _ => None,
    }
}

fn arm_core(part: &str) -> &'static str {
    match part {
        "0xd03" => "Cortex-A53", "0xd04" => "Cortex-A35", "0xd05" => "Cortex-A55", "0xd07" => "Cortex-A57", "0xd08" => "Cortex-A72",
        "0xd09" => "Cortex-A73", "0xd0a" => "Cortex-A75", "0xd0b" => "Cortex-A76", "0xd0d" => "Cortex-A77", "0xd41" => "Cortex-A78",
        "0xd44" => "Cortex-X1", "0xd46" => "Cortex-A510", "0xd47" => "Cortex-A710", "0xd48" => "Cortex-X2", "0xd4d" => "Cortex-A715",
        "0xd4e" => "Cortex-X3", "0xd80" => "Cortex-A520", "0xd81" => "Cortex-A720", "0xd82" => "Cortex-X4", "0xd85" => "Cortex-X925",
        "0xd87" => "Cortex-A725",
        _ => "",
    }
}

pub fn parse_probe(text: &str) -> Value {
    let mut props = std::collections::HashMap::new();
    let mut cpus: Vec<(u64, Option<u64>, Option<u64>)> = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    let (mut taskset, mut temp, mut level) = (false, None::<f64>, None::<i64>);
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("prop:") {
            if let Some((k, v)) = rest.split_once('=') {
                props.insert(k.to_string(), v.trim().to_string());
            }
        } else if let Some(rest) = line.strip_prefix("cpu:") {
            let f: Vec<&str> = rest.split(':').collect();
            if f.len() >= 3 {
                if let Ok(n) = f[0].parse::<u64>() {
                    cpus.push((n, f[1].parse().ok(), f[2].parse().ok()));
                }
            }
        } else if let Some(rest) = line.strip_prefix("part:") {
            parts.push(rest.trim().to_lowercase());
        } else if line == "has:taskset" {
            taskset = true;
        } else if let Some(rest) = line.strip_prefix("battery:") {
            if let Some((k, v)) = rest.split_once(':') {
                match k.trim() {
                    "temperature" => temp = v.trim().parse::<f64>().ok().map(|t| t / 10.0),
                    "level" => level = v.trim().parse().ok(),
                    _ => {}
                }
            }
        }
    }
    cpus.sort_by_key(|c| c.0);
    let cores: Vec<Value> = cpus
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let part = parts.get(i).cloned();
            json!({"cpu": c.0, "capacity": c.1, "max_freq_khz": c.2, "part": part, "core": part.as_deref().map(arm_core).unwrap_or("")})
        })
        .collect();
    let get = |k: &str| props.get(k).cloned().unwrap_or_default();
    let abi = get("ro.product.cpu.abi");
    let platform = if get("ro.board.platform").is_empty() { get("ro.hardware") } else { get("ro.board.platform") };
    json!({
        "device": {
            "manufacturer": get("ro.product.manufacturer"), "model": get("ro.product.model"), "device": get("ro.product.device"),
            "soc_manufacturer": get("ro.soc.manufacturer"), "soc_model": get("ro.soc.model"), "platform": platform,
            "android_release": get("ro.build.version.release"), "sdk": get("ro.build.version.sdk"), "abi": abi, "cores": cores,
        },
        "supported": binary_for(&abi).is_some(),
        "has_taskset": taskset,
        "battery_temp_c": temp,
        "battery_level": level,
    })
}

/// Replace everything that names the phone by a generic description. The processor cores, which
/// are what the timings depend on, and the Android version are kept.
pub fn hide_model(info: &mut Value) {
    let cores = info["device"]["cores"].as_array().map(|c| c.len()).unwrap_or(0);
    let arm = info["device"]["abi"].as_str().map(|a| a.starts_with("arm")).unwrap_or(true);
    let chipset = if cores > 0 { format!("{cores}-core {} chipset", if arm { "Arm" } else { "x86" }) } else { "Chipset not shown".to_string() };
    if let Some(d) = info["device"].as_object_mut() {
        for key in ["manufacturer", "device", "soc_manufacturer", "platform"] {
            d.insert(key.into(), json!(""));
        }
        d.insert("model".into(), json!("Android phone"));
        d.insert("soc_model".into(), json!(chipset));
        d.insert("model_hidden".into(), json!(true));
    }
}

/// The fastest core, the slowest one if it differs, and no pinning at all.
pub fn plan_modes(cores: &[Value], has_taskset: bool) -> Vec<Value> {
    let mut modes = Vec::new();
    let by_capacity = !cores.is_empty() && cores.iter().all(|c| c["capacity"].as_u64().unwrap_or(0) > 0);
    let key = |c: &Value| if by_capacity { c["capacity"].as_u64().unwrap_or(0) } else { c["max_freq_khz"].as_u64().unwrap_or(0) };
    if has_taskset && !cores.is_empty() {
        let fast = cores.iter().max_by_key(|c| (key(c), c["cpu"].as_u64().unwrap_or(0))).unwrap();
        let slow = cores.iter().min_by_key(|c| (key(c), c["cpu"].as_u64().unwrap_or(0))).unwrap();
        modes.push(json!({"mode": "fast", "cpu": fast["cpu"], "core": fast["core"], "max_freq_khz": fast["max_freq_khz"]}));
        if key(slow) != key(fast) {
            modes.push(json!({"mode": "efficient", "cpu": slow["cpu"], "core": slow["core"], "max_freq_khz": slow["max_freq_khz"]}));
        }
    }
    modes.push(json!({"mode": "unpinned", "cpu": null, "core": "", "max_freq_khz": null}));
    modes
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = "prop:ro.product.manufacturer=Acme\nprop:ro.product.model=Acme X1\nprop:ro.product.cpu.abi=arm64-v8a\ncpu:0:516:1800000\ncpu:1:516:1800000\ncpu:6:1024:2000000\ncpu:7:1024:2000000\npart:0xd05\npart:0xd05\npart:0xd0a\npart:0xd0a\nhas:taskset\nbattery:temperature:304\nbattery:level:62\n";

    #[test]
    fn parses_a_phone() {
        let info = parse_probe(SAMPLE);
        assert_eq!(info["device"]["model"], "Acme X1");
        assert_eq!(info["supported"], true);
        assert_eq!(info["battery_temp_c"], 30.4);
        assert_eq!(info["device"]["cores"][3]["core"], "Cortex-A75");
    }

    #[test]
    fn plans_two_clusters() {
        let info = parse_probe(SAMPLE);
        let modes = plan_modes(info["device"]["cores"].as_array().unwrap(), true);
        let got: Vec<(String, Option<u64>)> = modes.iter().map(|m| (m["mode"].as_str().unwrap().to_string(), m["cpu"].as_u64())).collect();
        assert_eq!(got, vec![("fast".into(), Some(7)), ("efficient".into(), Some(0)), ("unpinned".into(), None)]);
    }

    #[test]
    fn hiding_the_model_removes_every_name() {
        let mut info = parse_probe(SAMPLE);
        hide_model(&mut info);
        let text = info.to_string();
        assert!(!text.contains("Acme") && !text.contains("X1"));
        assert_eq!(info["device"]["model"], "Android phone");
        assert_eq!(info["device"]["soc_model"], "4-core Arm chipset");
        assert_eq!(info["device"]["cores"][3]["core"], "Cortex-A75"); // the cores are kept
    }

    #[test]
    fn ignores_garbage_and_unknown_abis() {
        let info = parse_probe("hello\ncpu:x:y\nprop:broken\nprop:ro.product.cpu.abi=mips\n");
        assert_eq!(info["supported"], false);
        assert_eq!(plan_modes(&[], true).len(), 1);
    }
}
