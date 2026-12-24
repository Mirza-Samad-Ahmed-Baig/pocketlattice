#!/usr/bin/env python3
"""Drive a running PocketLattice server through one full run and save the result.

    python tests/drive.py http://127.0.0.1:8765/ quick out.json [--demo]
"""
import json
import re
import sys
import time
import urllib.request

base, profile, out = sys.argv[1].rstrip("/"), sys.argv[2], sys.argv[3]
demo = "--demo" in sys.argv
token = re.search(r'name="pocketlattice-token" content="([^"]+)"', urllib.request.urlopen(base + "/").read().decode()).group(1)


def call(path, body=None):
    req = urllib.request.Request(base + path, data=json.dumps(body).encode() if body is not None else None,
                                 headers={"X-PocketLattice-Token": token, "Content-Type": "application/json"})
    return json.loads(urllib.request.urlopen(req).read())


state = call("/api/state")
print("adb:", state["adb"], "| devices:", state["devices"])
dev = None
if not demo:
    dev = state["devices"][0]["id"]
    info = call("/api/device?id=" + dev)
    print("device:", info["device"]["manufacturer"], info["device"]["model"], "| supported:", info["supported"], "| modes:", [(m["mode"], m["cpu"]) for m in info["modes"]])
print(call("/api/run", {"id": dev, "profile": profile, "demo": demo}))
since, kinds, t0 = 0, {}, time.time()
while True:
    r = call(f"/api/run?since={since}")
    for e in r["events"]:
        kinds[e["kind"]] = kinds.get(e["kind"], 0) + 1
        if e["kind"] in ("error", "run_end", "done", "cleanup", "cancelled"):
            print("  ", {k: v for k, v in e.items() if k != "samples_ns"})
    since += len(r["events"])
    if r["status"] != "running" and not r["events"]:
        break
    time.sleep(0.3)
print("status:", r["status"], "| events:", kinds, "| seconds:", round(time.time() - t0, 1))
if r["status"] == "done":
    res = call("/api/result")
    json.dump(res["result"], open(out, "w"), separators=(",", ":"))
    s = res["result"]["summary"]
    for mode, ops in s.items():
        print(mode, {k: round(v["median_us"], 1) for k, v in ops.items() if "attest" in k or "open_reply" in k})
