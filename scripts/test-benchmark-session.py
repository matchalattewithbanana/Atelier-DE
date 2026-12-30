import importlib.util
import os
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("bench", Path(__file__).with_name("benchmark-session.py"))
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)

def window(submitted=2, mean=3.0, pixels=100, output=200, flips=0):
    fields = dict.fromkeys(bench.COUNTS, 0)
    fields.update(submitted=submitted, observed_flips=flips, repaint_pixels=pixels, output_pixels=output)
    fields.update(dict.fromkeys(bench.FLOATS, 0.0))
    fields.update(interval_s=5.0, total_mean_ms=mean, total_max_ms=mean+1,
                  repaint_percent=100*pixels/output if output else 0)
    return bench.parse_metrics(bench.PREFIX + "backend=nested " + " ".join(f"{k}={v}" for k,v in fields.items()))

class BenchmarkTests(unittest.TestCase):
    def test_ignore_unrelated_logs_and_reject_bad_metrics(self):
        self.assertIsNone(bench.parse_metrics("other log"))
        with self.assertRaises(ValueError):
            bench.parse_metrics(bench.PREFIX + "backend=nested")
        with self.assertRaises(ValueError):
            window(mean=float("nan"))
        with self.assertRaises(ValueError):
            window(pixels=201)

    def test_weighted_means_and_coverage(self):
        s = bench.summarize([window(2, 3, 100, 200), window(8, 8, 100, 800)], {})
        self.assertEqual(s["total_mean_ms"], 7)
        self.assertEqual(s["submit_hz"], 1)
        self.assertEqual(s["repaint_percent"], 20)
        self.assertIsNone(s["flip_mean_ms"])

    def test_idle_is_not_zero_cost_frame(self):
        s = bench.summarize([window(0, 0, 0, 0)], {})
        self.assertEqual(s["submit_hz"], 0)
        self.assertIsNone(s["total_mean_ms"])
        self.assertIsNone(s["repaint_percent"])

    def test_process_stat_and_cpu(self):
        identity, ticks, rss = bench.read_process(os.getpid())
        self.assertGreater(identity, 0)
        self.assertGreaterEqual(ticks, 0)
        self.assertGreater(rss, 0)
        rows = {"compositor": [{"ticks": 0, "elapsed_s": 0, "rss_bytes": 2**20},
                              {"ticks": os.sysconf("SC_CLK_TCK"), "elapsed_s": 2, "rss_bytes": 3*2**20}]}
        s = bench.summarize([window()], rows)["processes"]["compositor"]
        self.assertEqual(s["cpu_percent"], 50)
        self.assertEqual(s["rss_mean_mib"], 2)
        self.assertEqual(s["rss_peak_mib"], 3)

    def test_compare_compatible_only(self):
        metadata = {k: "same" for k in ("commit", "backend", "host", "display", "workload", "profile", "seconds")}
        a = {"schema": 1, "metadata": dict(metadata, effects="off"), "summary": bench.summarize([window()], {})}
        b = {"schema": 1, "metadata": dict(metadata, effects="on"), "summary": bench.summarize([window(mean=6)], {})}
        self.assertEqual(bench.compare(a,b)["comparison"]["total_mean_ms"]["relative_percent"], 100)
        self.assertIsNone(bench.compare(a,b)["comparison"]["flip_mean_ms"]["delta"])
        b["metadata"]["workload"] = "different"
        with self.assertRaises(ValueError):
            bench.compare(a,b)

if __name__ == "__main__":
    unittest.main()
