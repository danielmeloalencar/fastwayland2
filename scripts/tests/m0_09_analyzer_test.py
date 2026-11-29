"""Testes do analisador do spike M0-09 (sem Wayland e sem hardware)."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

from m0_09_analyze import (  # type: ignore[import-not-found]
    build_rows,
    evaluate,
    parse_client_log,
    parse_compositor_log,
    render_markdown,
    strip_ansi,
)


class M09AnalyzerTest(unittest.TestCase):
    def test_strip_ansi(self) -> None:
        self.assertEqual(strip_ansi("\x1b[32mok\x1b[0m"), "ok")

    def test_parse_compositor_log_groups_by_app(self) -> None:
        log = "\n".join(
            [
                'toplevel mapeado app_id="org.gnome.TextEditor"',
                "app_id=org.gnome.TextEditor spike: zxdg_toplevel_decoration criado",
                'app_id=Some("org.kde.kate") spike: cliente pediu modo de decoração mode=ServerSide',
                'app_id=Some("org.kde.kate") spike: estado enviado no configure state=TiledLeft',
            ]
        )
        rows = parse_compositor_log(log)
        self.assertIn("decoration_xdg", rows["org.gnome.TextEditor"]["markers"])
        self.assertIn("decoration_request", rows["org.kde.kate"]["markers"])
        self.assertEqual(rows["org.kde.kate"]["modes"], {"ServerSide"})
        self.assertEqual(rows["org.kde.kate"]["states"], {"TiledLeft"})

    def test_parse_client_log_extracts_geometry_states_and_errors(self) -> None:
        log = "\n".join(
            [
                "[1.0]  -> xdg_surface#12.set_window_geometry(0, 37, 800, 600)",
                "[1.1] <- xdg_toplevel#13.configure(flags, 800, 600, [activated, tiled_left])",
                "[1.2]  -> xdg_toplevel#13.move(seat#3, 42)",
                "[1.3] <- xdg_toplevel#13.configure(flags, 800, 600, [maximized])",
                "[1.4] <- wl_display#1.error(xdg_wm_base#2, 1, bad)",
            ]
        )
        result = parse_client_log(log)
        self.assertEqual(result["geometry"], ["0, 37, 800, 600"])
        self.assertEqual(result["configure_states"], {"activated", "tiled_left", "maximized"})
        self.assertIn("xdg_toplevel.move", result["calls"])
        self.assertEqual(result["protocol_errors"], 1)

    def test_build_rows_evaluate_and_render(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            evidence = Path(directory)
            (evidence / "compositor.log").write_text(
                "\n".join(
                    [
                        'toplevel mapeado app_id="org.gnome.TextEditor"',
                        "app_id=org.gnome.TextEditor spike: zxdg_toplevel_decoration criado",
                        "app_id=org.gnome.TextEditor spike: xdg_toplevel.move",
                    ]
                ),
                encoding="utf-8",
            )
            (evidence / "gnome-text-editor.log").write_text(
                "[1.0]  -> xdg_surface#4.set_window_geometry(0, 37, 800, 600)\n"
                "[1.1] <- xdg_toplevel#5.configure(flags, 800, 600, [tiled_left, maximized])",
                encoding="utf-8",
            )
            rows = build_rows(evidence)
            result = evaluate(rows)
            self.assertEqual(result["apps"], "1")
            self.assertEqual(result["decoration_xdg"], "1")
            self.assertEqual(result["geometry"], "1")
            self.assertEqual(result["states"], "maximized,tiled_left")
            self.assertEqual(result["requests"], "move")
            self.assertEqual(result["protocol_errors"], "0")
            markdown = render_markdown(rows)
            self.assertIn("GTK4/libadwaita", markdown)
            self.assertIn("set_window_geometry", markdown)


if __name__ == "__main__":
    unittest.main()
