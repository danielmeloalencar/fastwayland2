"""Testes do runner TTY/DRM do Gate G1 (M1-11).

Tudo é mock: nenhum DRM/VT/socket é aberto. Cobre a leitura de outputs reais,
os marcadores de scanout/host/hotplug, a localização do host por /proc, a
contagem de janelas (preservação após crash) e o agregado da matriz nível 1.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

from m1_11_level1 import Driver  # type: ignore[import-not-found]
from m1_11_tty import (  # type: ignore[import-not-found]
    cursor_status,
    elapsed_ms,
    host_pids,
    hotplug_status,
    ipc_health,
    ipc_report,
    markers,
    output_report,
    parse_matrix,
    window_count,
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
            '2026-12-01T00:00:05Z INFO fw_compositor::cursor: cursor do tema carregado theme=Adwaita cursor="default" frames=1',
        ]
    )

    def test_counts_distinct_crtcs(self) -> None:
        self.assertEqual(markers(self.LOG)["scanouts"], 2)

    def test_cursor_do_compositor_e_prova_de_ponteiro_visivel(self) -> None:
        report = markers(self.LOG)
        self.assertEqual(report["cursor_loads"], 1)
        self.assertEqual(report["cursor_missing"], 0)
        self.assertEqual(cursor_status(report), "ok")

    def test_sem_cursor_e_o_defeito_reportado_no_g1(self) -> None:
        sem_cursor = "\n".join(self.LOG.splitlines()[:-1])
        self.assertEqual(markers(sem_cursor)["cursor_loads"], 0)
        self.assertEqual(cursor_status(markers(sem_cursor)), "fail")

    def test_icone_sem_correspondencia_e_partial(self) -> None:
        text = self.LOG + '\n2026-12-01T00:00:06Z WARN fw_compositor::cursor: tema XCursor sem este cursor cursor="wait"'
        report = markers(text)
        self.assertEqual(report["cursor_missing"], 1)
        self.assertEqual(cursor_status(report), "partial")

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
        self.assertEqual(
            hotplug_status(markers("fw_compositor::drm: output removido no hotplug output=HDMI-A-1")),
            "partial",
        )
        self.assertEqual(hotplug_status(markers("nada aqui")), "not_tested")

    def test_host_kill_line_is_not_a_second_removal(self) -> None:
        # O encerramento do host no hotplug imprime a mesma frase do backend;
        # contar as duas vezes falsely duplicava a remoção (execução real 2026-12-01).
        text = self.LOG + (
            "\n2026-12-01T00:00:05Z INFO fw_compositor::shell: "
            "fw-shell-host encerrado: output removido no hotplug output=HDMI-A-1"
        )
        report = markers(text)
        self.assertEqual(report["hotplug_removed"], 1)
        self.assertEqual(hotplug_status(report), "ok")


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


class HostPidTest(unittest.TestCase):
    """O runner de TTY localiza o host por /proc. Em 2026-12-01 o `pgrep -f`
    não encontrou nenhum host vivo e o gate marcou o crash como `not_tested`."""

    def test_matches_absolute_argv0(self) -> None:
        entries = [
            (10, ["/home/u/proj/target/debug/fw-compositor", "--config", "c.json"]),
            (11, ["/home/u/proj/target/debug/fw-shell-host"]),
            (12, ["/usr/lib/x86_64-linux-gnu/webkitgtk-6.0/WebKitWebProcess", "12"]),
        ]
        self.assertEqual(host_pids(entries, "/home/u/proj/target/debug/fw-shell-host"), [11])

    def test_matches_basename_when_env_is_relative(self) -> None:
        entries = [(7, ["target/debug/fw-shell-host"]), (8, ["fw-shell-host"])]
        self.assertEqual(host_pids(entries, "/home/u/proj/target/debug/fw-shell-host"), [7, 8])

    def test_no_host_is_an_empty_list(self) -> None:
        self.assertEqual(host_pids([(1, ["bash"])], "/x/fw-shell-host"), [])

    def test_launcher_and_helper_are_not_hosts(self) -> None:
        entries = [
            # O compositor nasce de `setsid env ...`: argv[0] é o lançador.
            (20, ["setsid", "env", "FW_SHELL_HOST_BIN=/x/fw-shell-host", "/x/fw-compositor"]),
            # A própria consulta contém o caminho no cmdline: nunca um host.
            (21, ["python3", "scripts/lib/m1_11_tty.py", "host-pids", "/x/fw-shell-host"]),
            (22, ["/x/fw-shell-host"]),
        ]
        self.assertEqual(host_pids(entries, "/x/fw-shell-host"), [22])

    def test_exclude_removes_the_querying_process(self) -> None:
        entries = [(99, ["/x/fw-shell-host"]), (100, ["/x/fw-shell-host"])]
        self.assertEqual(host_pids(entries, "/x/fw-shell-host", {99}), [100])

    def test_empty_cmdline_is_ignored(self) -> None:
        self.assertEqual(host_pids([(2, [])], "/x/fw-shell-host"), [])


class WindowCountTest(unittest.TestCase):
    def test_counts_windows(self) -> None:
        snapshot = {"windows": [{"id": "w1"}, {"id": "w2"}], "outputs": []}
        self.assertEqual(window_count(snapshot), 2)

    def test_missing_snapshot_is_zero(self) -> None:
        self.assertEqual(window_count({}), 0)
        self.assertEqual(window_count(None), 0)


class MatrixReportTest(unittest.TestCase):
    def test_all_classes_ok(self) -> None:
        report = parse_matrix(
            [
                "csd-gtk4 open=ok move=ok resize=ok close=ok",
                "ssd-qt open=ok move=ok resize=ok close=ok",
            ]
        )
        self.assertEqual(report, {"classes": 2, "matriz": "ok", "kill_fallback_classes": 0})

    def test_one_failed_operation_fails_the_matrix(self) -> None:
        report = parse_matrix(["csd-gtk3 open=ok move=ok resize=fail close=ok"])
        self.assertEqual(report["classes"], 1)
        self.assertEqual(report["matriz"], "fail")

    def test_kill_fallback_is_not_a_failure(self) -> None:
        report = parse_matrix(["csd-chrome open=ok move=ok resize=ok close=kill_fallback"])
        self.assertEqual(report["matriz"], "ok")
        self.assertEqual(report["kill_fallback_classes"], 1)

    def test_driver_without_output_is_error(self) -> None:
        # Linha `<classe>` sem nenhuma operação: o driver morreu (compositor
        # encerrado). Não pode virar `ok`.
        report = parse_matrix(["csd-gtk4 ", "ssd-qt open=ok move=ok resize=ok close=ok"])
        self.assertEqual(report["classes"], 2)
        self.assertEqual(report["matriz"], "error")

    def test_no_lines_is_error(self) -> None:
        self.assertEqual(parse_matrix([])["matriz"], "error")
        self.assertEqual(parse_matrix(["", "  "])["matriz"], "error")


class LatencyTest(unittest.TestCase):
    def test_milliseconds(self) -> None:
        self.assertEqual(elapsed_ms(1_000_000_000, 1_450_000_000), 450)

    def test_zero(self) -> None:
        self.assertEqual(elapsed_ms(5, 5), 0)


class IpcHealthTest(unittest.TestCase):
    """O destino IPC morto que vazava (execução real de 2026-12-01, 19:42)
    produzia um aviso por quadro por host morto. A medição tem de distinguir
    isso das conexões curtas do shell, que fecham sozinhas."""

    CONNECT = "2026-01-01T00:00:00Z  INFO fw_compositor::geometry: shell conectado ao IPC de geometria"
    REMOVED = "2026-01-01T00:00:00Z  INFO fw_compositor::geometry: destino IPC removido clients=2"
    FAIL = "2026-01-01T00:00:00Z  WARN fw_compositor::geometry: falha ao enviar snapshot ao host error=Broken pipe"

    def test_session_with_short_lived_connections_is_ok(self) -> None:
        # 199 conexões aceitas, 197 removidas, 2 hosts vivos, 23 avisos
        # transitórios: é o perfil real da execução verde das 20:23.
        text = "\n".join(
            [self.CONNECT] * 199 + [self.REMOVED] * 197 + [self.FAIL] * 23
        )
        report = ipc_report(text)
        self.assertEqual(report["ipc_pendentes"], 2)
        self.assertEqual(report["ipc_send_falhas"], 23)
        self.assertEqual(ipc_health(report, 2), "ok")

    def test_dead_destination_still_listed_fails(self) -> None:
        # O defeito: 203 aceitas, nenhuma removida — 201 destinos mortos no Vec.
        report = ipc_report("\n".join([self.CONNECT] * 203))
        self.assertEqual(report["ipc_pendentes"], 203)
        self.assertEqual(ipc_health(report, 2), "fail")

    def test_flood_of_send_failures_fails_even_when_removed(self) -> None:
        text = "\n".join([self.CONNECT] * 20 + [self.REMOVED] * 20 + [self.FAIL] * 1_001)
        self.assertEqual(ipc_health(ipc_report(text), 2), "fail")

    def test_session_without_ipc_is_not_tested(self) -> None:
        self.assertEqual(ipc_health(ipc_report("nada aqui"), 2), "not_tested")


if __name__ == "__main__":
    unittest.main()
