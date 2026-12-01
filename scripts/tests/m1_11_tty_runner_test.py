"""Testes do runner TTY/DRM do Gate G1 (M1-11).

Tudo é mock: nenhum DRM/VT/socket é aberto. Cobre a leitura de outputs reais,
os marcadores de scanout/host/hotplug e a latência do restart do shell-host.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

from m1_11_level1 import Driver  # type: ignore[import-not-found]
from m1_11_tty import (  # type: ignore[import-not-found]
    elapsed_ms,
    hotplug_status,
    markers,
    output_report,
)


def snapshot(names: list[str]) -> dict:
    return {"outputs": [{"id": name, "x": 0, "y": 0} for name in names]}


class OutputReportTest(unittest.TestCase):
    def test_real_connectors(self) -> None:
        report = output_report(snapshot(["DP-3", "HDMI-A-1"]))
        self.assertEqual(report["count"], 2)
        self.assertEqual(report["names"], "DP-3,HDMI-A-1")
        self.assertTrue(report["real"])

    def test_winit_is_not_real_hardware(self) -> None:
        self.assertFalse(output_report(snapshot(["winit"]))["real"])

    def test_sdk_placeholder_is_not_real(self) -> None:
        self.assertFalse(output_report(snapshot(["output-0"]))["real"])

    def test_empty_layout_is_not_real(self) -> None:
        self.assertEqual(output_report({})["count"], 0)
        self.assertFalse(output_report({})["real"])

    def test_mixed_layout_is_not_real(self) -> None:
        self.assertFalse(output_report(snapshot(["DP-3", "winit"]))["real"])


class MarkersTest(unittest.TestCase):
    LOG = "\n".join(
        [
            "2026-12-01T00:00:00Z INFO fw_compositor::drm: scanout ativo neste CRTC crtc=Handle(0) frame=1",
            "2026-12-01T00:00:01Z INFO fw_compositor::drm: scanout ativo neste CRTC crtc=Handle(1) frame=1",
            "2026-12-01T00:00:01Z INFO fw_compositor::drm: scanout ativo neste CRTC crtc=Handle(1) frame=2",
            '2026-12-01T00:00:02Z INFO fw_compositor::shell: fw-shell-host iniciado pelo compositor output=DP-3',
            '2026-12-01T00:00:02Z INFO fw_compositor::shell: fw-shell-host iniciado pelo compositor output=HDMI-A-1',
            '2026-12-01T00:00:03Z INFO fw_compositor::drm: output removido no hotplug output=HDMI-A-1',
            '2026-12-01T00:00:04Z INFO fw_compositor::drm: output adicionado no hotplug output=HDMI-A-1',
        ]
    )

    def test_counts_distinct_crtcs(self) -> None:
        self.assertEqual(markers(self.LOG)["scanouts"], 2)

    def test_hosts_per_output(self) -> None:
        report = markers(self.LOG)
        self.assertEqual(report["hosts"], 2)
        self.assertEqual(report["host_outputs"], "DP-3,HDMI-A-1")
        self.assertEqual(report["host_output_count"], 2)

    def test_restart_does_not_count_as_an_extra_output(self) -> None:
        report = markers("\n".join([self.LOG, self.LOG.splitlines()[3]]))
        self.assertEqual(report["hosts"], 3)
        self.assertEqual(report["host_output_count"], 2)

    def test_hotplug_cycle(self) -> None:
        report = markers(self.LOG)
        self.assertEqual(report["hotplug_removed"], 1)
        self.assertEqual(report["hotplug_added"], 1)
        self.assertEqual(hotplug_status(report), "ok")

    def test_hotplug_partial_and_absent(self) -> None:
        self.assertEqual(hotplug_status(markers("output removido no hotplug")), "partial")
        self.assertEqual(hotplug_status(markers("nada aqui")), "not_tested")


class Level1MultiOutputTest(unittest.TestCase):
    def test_window_output_id_and_pointer_origin(self) -> None:
        driver = Driver("", "", "")
        driver.snapshot = lambda: {
            "outputs": [
                {"id": "DP-3", "x": 0, "y": 0, "width": 1920, "height": 1080},
                {"id": "HDMI-A-1", "x": 1920, "y": 120, "width": 1280, "height": 1024},
            ]
        }
        window = {"outputId": "HDMI-A-1"}
        self.assertEqual(driver.output_of(window)["width"], 1280)
        self.assertEqual(driver.point(window, (40, 50)), (1960, 170))


class LatencyTest(unittest.TestCase):
    def test_milliseconds(self) -> None:
        self.assertEqual(elapsed_ms(1_000_000_000, 1_450_000_000), 450)

    def test_zero(self) -> None:
        self.assertEqual(elapsed_ms(5, 5), 0)


if __name__ == "__main__":
    unittest.main()
