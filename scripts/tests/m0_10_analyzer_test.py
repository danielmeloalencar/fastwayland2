"""Testes do comparador M0-10 (sem WebKit, sem compositor)."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

from m0_10_analyze import (  # type: ignore[import-not-found]
    frames_from_history,
    fps_from_history,
    intervals,
    percentile,
    render,
    rss_stats,
    sample_gaps,
    summarize,
)


class M10AnalyzerTest(unittest.TestCase):
    def test_percentiles_and_intervals(self) -> None:
        self.assertEqual(intervals([0, 10, 30]), [10, 20])
        self.assertEqual(percentile([10, 20, 30, 40], 50), 20)
        self.assertEqual(percentile([], 95), 0)

    def test_rss_stats(self) -> None:
        self.assertEqual(rss_stats([100, 200, 300]), {"min": 100, "avg": 200, "max": 300, "delta": 200})
        self.assertEqual(rss_stats([])["avg"], 0)
        self.assertEqual(rss_stats([0, 100, 300])["min"], 100)

    def test_reads_both_variants(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            evidence = Path(directory)
            (evidence / "a").mkdir()
            (evidence / "b").mkdir()
            (evidence / "a" / "result.txt").write_text(
                "variant=A\nduration_s=10\nframes=600\nfps=60\n", encoding="utf-8"
            )
            (evidence / "a" / "frames.txt").write_text("0\n16\n33\n", encoding="utf-8")
            (evidence / "a" / "rss.txt").write_text("100\n120\n140\n", encoding="utf-8")
            (evidence / "b" / "rss.txt").write_text("0 600\n1000 620\n", encoding="utf-8")
            (evidence / "b" / "history.txt").write_text(
                "100 fps=59.00 frames=60 ui_rss_kb=250\n", encoding="utf-8"
            )
            (evidence / "b" / "metrics.txt").write_text(
                "pid=42\nfps=59.00\nframes=60\nrss_kb=600\nui_rss_kb=250\n", encoding="utf-8"
            )
            rows, result = summarize(evidence)
            self.assertEqual(rows[0]["variant"], "A · WPE embutido")
            self.assertEqual(rows[1]["variant"], "B · host WebKitGTK")
            self.assertEqual(result["a_frames"], "3")
            self.assertEqual(result["b_frames"], "60")
            self.assertEqual(
                frames_from_history(evidence / "b" / "history.txt"), 60
            )
            self.assertEqual(result["a_rss_avg_kb"], "120")
            self.assertEqual(result["b_rss_avg_kb"], "610")
            self.assertIn("WPE", render(rows))

    def test_falls_back_to_saved_summary_when_raw_trace_is_absent(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            evidence = Path(directory)
            (evidence / "a").mkdir()
            (evidence / "b").mkdir()
            (evidence / "a" / "result.txt").write_text(
                "duration_s=1800\nframes=111983\nfps=62\np50_ms=16\np95_ms=17\n"
                "rss_min_kb=62324\nrss_avg_kb=517725\nrss_max_kb=531436\nrss_delta_kb=469112\n",
                encoding="utf-8",
            )
            rows, result = summarize(evidence)
            self.assertEqual(result["a_frames"], "111983")
            self.assertEqual(result["a_rss_avg_kb"], "517725")
            self.assertEqual(result["a_p95_ms"], "17")

    def test_gaps_and_history(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "rss.txt"
            path.write_text("0 100\n1000 110\n9000 120\n", encoding="utf-8")
            self.assertEqual(sample_gaps(path), 1)
            history = Path(directory) / "history.txt"
            history.write_text("100 fps=60.00 frames=60\n200 fps=59.00 frames=119\n", encoding="utf-8")
            self.assertEqual(fps_from_history(history), [60.0, 59.0])


if __name__ == "__main__":
    unittest.main()
