# Session performance measurement

The collector measures an **already-running** Atelier compositor on Linux. It never starts, stops or changes a session, never needs sudo, and does not automate native hardware access. See [hardware acceptance](hardware-acceptance.md) before any native test.

## Capture

Start a disposable nested compositor with `ATELIER_FRAME_METRICS=1` and redirect its stdout to a new private log. Use the actual compositor PID (not a cargo wrapper or supervisor); optionally identify the shell PID too. Confirm the metrics line contains the expected backend. Use the same release build, workload, effects settings and display mode per comparison. Record a redacted host label covering GPU, driver, distro and kernel in the accompanying test notes.

From another terminal, run (replace PID, commit and host label):

```sh
python3 scripts/benchmark-session.py collect \
  --pid 1234 --log ./compositor.log --seconds 30 \
  --commit "$(git rev-parse HEAD)" --backend nested --host test-host-a \
  --display 1920x1080@60-scale1 --profile release --workload idle \
  --effects off --output idle-off.json
```

Repeat with effects enabled using a separate log and output file. Effects are **operator labels**; the collector does not change or verify the configuration. Use `--shell-pid` consistently if measuring shell resource use. Run the same sequence for active workloads (window movement, scrolling, dock interaction) at least three times per configuration. Do not mix nested and native results.

```sh
python3 scripts/benchmark-session.py compare idle-off.json idle-on.json --output idle-comparison.json
python3 scripts/test-benchmark-session.py
```

The collector reports aggregate CPU percent (100% = one logical CPU), sampled RSS, submission rate, weighted phase means/maxima, observed flip timing and geometric repaint coverage. It skips the first emitted metric interval because it may overlap capture start, requires two subsequent intervals, and detects PID reuse/log replacement or truncation. CPU/RSS sampling spans the collection period, not exactly the retained frame windows. RSS includes shared mappings and is not proportional set size. Reports contain numeric samples and operator metadata, not arbitrary log text, PID paths or environment dumps. Existing outputs are not overwritten.

## Limits

- Renderer statistics are five-second aggregates, not individual frame durations: p50/p95/p99 frame time and dropped-frame counts cannot be reconstructed. No GPU utilization/timestamps are measured; use separate tools and document them.
- Nested submission is not physical scanout. Native flip latency is CPU-observed, not GPU execution time. Idle intervals with no frames report null timing/coverage, not zero-cost frames.
- Comparison checks labels and process roles, not actual hardware identity or appearance settings. A single comparison is observational; publish three repeated runs before setting regression thresholds.
- No performance or physical acceptance result exists merely because this tool is present.

Keep reports redacted and attach results to [#97](https://github.com/matchalattewithbanana/Atelier-DE/issues/97).
