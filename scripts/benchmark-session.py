#!/usr/bin/env python3
"""Collect existing compositor diagnostics and Linux process counters; never starts or stops a session."""
import argparse
import json
import math
import os
from pathlib import Path
import statistics
import time

PREFIX = "Atelier frame metrics "
COUNTS = "submitted observed_flips full_repaints partial_repaints repaint_pixels output_pixels".split()
PHASES = "prepare render submit total flip".split()
FLOATS = ["interval_s", "submit_hz", "repaint_percent"] + [
    f"{phase}_{kind}_ms" for phase in PHASES for kind in ("mean", "max")
]

def parse_metrics(line):
    if not line.startswith(PREFIX):
        return None
    fields = {}
    for token in line[len(PREFIX):].split():
        key, value = token.split("=", 1)
        if key in fields:
            raise ValueError("duplicate metric")
        fields[key] = value
    if set(fields) != {"backend", *COUNTS, *FLOATS}:
        raise ValueError("unknown metric schema")
    out = {"backend": fields["backend"]}
    out.update({k: int(fields[k]) for k in COUNTS})
    out.update({k: float(fields[k]) for k in FLOATS})
    if any(not math.isfinite(out[k]) or out[k] < 0 for k in COUNTS + FLOATS):
        raise ValueError("invalid metric")
    if out["interval_s"] <= 0 or out["repaint_pixels"] > out["output_pixels"] or out["repaint_percent"] > 100:
        raise ValueError("invalid interval or coverage")
    return out

def read_process(pid):
    raw = Path(f"/proc/{pid}/stat").read_text()
    # comm can contain spaces and parentheses; fields after its final ')' start at field 3.
    fields = raw.rsplit(")", 1)[1].split()
    if fields[0] in ("Z", "X"):
        raise ValueError(f"process {pid} is no longer running")
    return (int(fields[19]), int(fields[11]) + int(fields[12]),
            int(fields[21]) * os.sysconf("SC_PAGE_SIZE"))

def summarize(windows, samples):
    seconds = sum(w["interval_s"] for w in windows)
    submitted = sum(w["submitted"] for w in windows)
    flips = sum(w["observed_flips"] for w in windows)
    pixels = sum(w["repaint_pixels"] for w in windows)
    output = sum(w["output_pixels"] for w in windows)
    result = {"intervals": len(windows), "metric_seconds": seconds,
              "submitted": submitted, "submit_hz": submitted / seconds,
              "observed_flips": flips,
              "full_repaints": sum(w["full_repaints"] for w in windows),
              "partial_repaints": sum(w["partial_repaints"] for w in windows),
              "repaint_pixels": pixels, "output_pixels": output,
              "repaint_percent": 100 * pixels / output if output else None,
              "processes": {}}
    for phase in PHASES:
        key, count = ("observed_flips", flips) if phase == "flip" else ("submitted", submitted)
        result[f"{phase}_mean_ms"] = (
            sum(w[f"{phase}_mean_ms"] * w[key] for w in windows) / count if count else None)
        result[f"{phase}_max_ms"] = (
            max(w[f"{phase}_max_ms"] for w in windows if w[key]) if count else None)
    for role, rows in samples.items():
        first, last = rows[0], rows[-1]
        result["processes"][role] = {
            "cpu_percent": 100 * (last["ticks"] - first["ticks"]) /
                os.sysconf("SC_CLK_TCK") / (last["elapsed_s"] - first["elapsed_s"]),
            "rss_mean_mib": statistics.mean(r["rss_bytes"] for r in rows) / 2**20,
            "rss_peak_mib": max(r["rss_bytes"] for r in rows) / 2**20,
            "sample_count": len(rows)}
    return result

def collect(args):
    roles = {"compositor": args.pid}
    if args.shell_pid is not None:
        roles["shell"] = args.shell_pid
    if min(roles.values()) <= 0 or len(set(roles.values())) != len(roles):
        raise ValueError("positive, distinct process IDs required")
    if not 15 <= args.seconds <= 3600:
        raise ValueError("duration must be 15–3600 seconds")
    samples = {role: [] for role in roles}
    identities = {}
    windows = []
    start = time.monotonic()
    with open(args.log, "rb") as log:
        log.seek(0, os.SEEK_END)
        offset = log.tell()
        inode = os.fstat(log.fileno()).st_ino
        pending = b""
        first_window = True
        while True:
            now = time.monotonic()
            elapsed = now - start
            for role, pid in roles.items():
                identity, ticks, rss = read_process(pid)
                if identities.setdefault(role, identity) != identity:
                    raise ValueError("PID reused during capture")
                if samples[role] and ticks < samples[role][-1]["ticks"]:
                    raise ValueError("process counter regressed")
                samples[role].append({"elapsed_s": elapsed, "ticks": ticks, "rss_bytes": rss})
            stat = os.stat(args.log)
            if stat.st_ino != inode or stat.st_size < offset:
                raise ValueError("log replaced or truncated during capture")
            chunk = log.read(1024 * 1024 + 1)
            if len(chunk) > 1024 * 1024:
                raise ValueError("log grew too quickly")
            offset += len(chunk)
            lines = (pending + chunk).split(b"\n")
            pending = lines.pop()
            if len(pending) > 65536:
                raise ValueError("overlong log line")
            for raw in lines:
                if not raw.startswith(PREFIX.encode()):
                    continue
                window = parse_metrics(raw.decode("ascii"))
                if window["backend"] != args.backend:
                    raise ValueError("unexpected metrics backend")
                # First emitted interval may have begun before collection.
                if first_window:
                    first_window = False
                    continue
                windows.append(window)
            if elapsed >= args.seconds:
                break
            time.sleep(min(1.0, args.seconds - elapsed))
    if len(windows) < 2:
        raise ValueError("need at least two complete metrics intervals; enable diagnostics and retry")
    metadata = {k: getattr(args, k) for k in
                ("commit", "backend", "host", "display", "workload", "profile", "effects", "seconds")}
    return {"schema": 1, "metadata": metadata, "windows": windows,
            "samples": samples, "summary": summarize(windows, samples)}

def compare(baseline, candidate):
    if baseline.get("schema") != 1 or candidate.get("schema") != 1:
        raise ValueError("unsupported report schema")
    for k in ("commit", "backend", "host", "display", "workload", "profile", "seconds"):
        if baseline["metadata"][k] != candidate["metadata"][k]:
            raise ValueError(f"noncomparable reports: {k}")
    if baseline["metadata"]["effects"] != "off" or candidate["metadata"]["effects"] != "on":
        raise ValueError("compare effects-off baseline with effects-on candidate")
    a, b = baseline["summary"], candidate["summary"]
    if set(a["processes"]) != set(b["processes"]):
        raise ValueError("noncomparable process roles")
    def delta(x, y):
        return {"baseline": x, "candidate": y, "delta": y-x if x is not None and y is not None else None,
                "relative_percent": 100*(y-x)/x if x not in (0, None) and y is not None else None}
    metrics = {k: delta(a[k], b[k]) for k in
               ("submit_hz", "total_mean_ms", "total_max_ms", "render_mean_ms",
                "flip_mean_ms", "repaint_percent")}
    for role in a["processes"]:
        for k in ("cpu_percent", "rss_mean_mib", "rss_peak_mib"):
            metrics[f"{role}.{k}"] = delta(a["processes"][role][k], b["processes"][role][k])
    return {"schema": 1, "metadata": baseline["metadata"], "comparison": metrics,
            "note": "Observations only; no automatic performance pass or failure."}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("collect")
    p.add_argument("--pid", type=int, required=True)
    p.add_argument("--shell-pid", type=int)
    p.add_argument("--log", type=Path, required=True)
    p.add_argument("--seconds", type=int, default=30)
    for key in ("commit", "backend", "host", "display", "workload", "profile"):
        p.add_argument("--" + key, required=True)
    p.add_argument("--effects", choices=["off", "on"], required=True)
    p.add_argument("--output", type=Path, required=True)
    p = sub.add_parser("compare")
    p.add_argument("baseline", type=Path)
    p.add_argument("candidate", type=Path)
    p.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        result = collect(args) if args.command == "collect" else compare(
            json.loads(args.baseline.read_text()), json.loads(args.candidate.read_text()))
        with args.output.open("x") as f:
            json.dump(result, f, indent=2, allow_nan=False)
            f.write("\n")
    except (OSError, ValueError, KeyError, TypeError) as exc:
        parser.exit(1, f"benchmark: {exc}\n")

if __name__ == "__main__":
    main()
