"""Simulações locais do runner M0-08; nunca tocam DRM, VT ou dispositivos."""

import os
import pathlib
import subprocess
import tempfile
import textwrap
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
RUNNER = ROOT / "tests" / "hardware" / "m0-08-drm-tty.sh"
LAUNCHER = ROOT / "scripts" / "test-m0-08-tty.sh"


class RunnerTest(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(dir="/tmp/opencode")
        self.addCleanup(self.directory.cleanup)
        base = pathlib.Path(self.directory.name)
        self.bin = base / "bin"
        self.bin.mkdir()
        self.evidence = base / "evidence"
        self.evidence.mkdir()
        self.vt_state = base / "vt"
        self.vt_state.write_text("3\n", encoding="utf-8")
        self.control_dir = base / "ctl"
        self.control_dir.mkdir()
        self.loginctl_calls = base / "loginctl-calls"
        self.loginctl_calls.write_text("0\n", encoding="utf-8")

        self.write_stub("fgconsole", 'cat "$FW_FAKE_VT_STATE"\n')
        self.write_stub("chvt", 'printf "%s\\n" "$1" > "$FW_FAKE_VT_STATE"\n')
        self.write_stub(
            "ssh",
            textwrap.dedent(
                """
                #!/usr/bin/env bash
                set -euo pipefail
                for argument in "$@"; do
                  case "$argument" in
                    *UNIX-SENDTO:*)
                      path="${argument#*UNIX-SENDTO:}"
                      path="${path#\\'}"
                      path="${path%\\'}"
                      printf 'stop\\n' > "${path}.stop"
                      ;;
                  esac
                done
                """
            ),
        )
        self.write_stub(
            "socat",
            textwrap.dedent(
                """
                #!/usr/bin/env bash
                set -euo pipefail
                for argument in "$@"; do
                  case "$argument" in
                    UNIX-SENDTO:*) printf 'stop\\n' > "${argument#UNIX-SENDTO:}.stop" ;;
                  esac
                done
                """
            ),
        )
        self.write_stub(
            "loginctl",
            textwrap.dedent(
                """
                #!/usr/bin/env bash
                if [[ "${1:-}" == "list-sessions" ]]; then
                  echo "12 1000 daniel seat0 1 user tty3 yes 1min ago"
                  calls=0
                  [[ -f "$FW_FAKE_LOGINCTL_CALLS" ]] && calls="$(cat "$FW_FAKE_LOGINCTL_CALLS")"
                  calls=$((calls + 1))
                  echo "$calls" > "$FW_FAKE_LOGINCTL_CALLS"
                  if [[ "${FW_FAKE_GDM:-0}" == "1" && "$calls" -gt 1 ]]; then
                    echo "c2 112 Debian-gdm seat0 173000 greeter tty1 no -"
                  fi
                else
                  printf 'Active=yes\\nState=active\\nTTY=tty3\\nVTNr=3\\nType=user\\n'
                fi
                """
            ),
        )
        self.write_stub(
            "journalctl",
            textwrap.dedent(
                """
                #!/usr/bin/env bash
                echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) fake systemd-logind: seat0 ativo"
                """
            ),
        )
        self.write_stub("fuser", 'echo "fake: gnome-shell retém /dev/dri/card0"\n')
        self.write_stub("lsof", 'echo "fake 1 daniel 3u CHR 226,0 card0"\n')
        self.write_stub("true-client", "exit 0\n")
        self.write_stub("compositor", self.COMPOSITOR)

    COMPOSITOR = textwrap.dedent(
        """
        #!/usr/bin/env bash
        set -euo pipefail
        control=''
        while (($#)); do
          case "$1" in
            --control-socket) control="$2"; shift 2 ;;
            --command) shift 2 ;;
            *) shift ;;
          esac
        done
        name="$(basename "$control" .sock)"
        echo "cliente dev.fast_wayland.TestSolid iniciado"
        if [[ -n "${LIBSEAT_BACKEND:-}" ]]; then
          echo "Seat opened with backend '$LIBSEAT_BACKEND'"
        fi
        echo "primeiro quadro DRM submetido ao KMS"
        echo "VBlank DRM concluiu quadro submetido frame=1 vblanks=1 submitted_frames=1"
        echo "callbacks do quadro DRM enviados após VBlank frame=1 windows=1"
        echo "primeiro quadro do cliente confirmado pelo compositor"
        if [[ "$name" == "local-shortcut" ]]; then
          sleep 2
          echo "atalho de emergência Ctrl+Alt+Shift+Esc recebido"
        elif [[ "$name" == "emergency" ]]; then
          sleep 1
          echo "atalho de emergência Ctrl+Alt+Shift+Esc recebido"
        else
          for _ in $(seq 1 300); do
            [[ -f "${control}.stop" ]] && break
            sleep 0.05
          done
          echo "encerramento remoto solicitado pelo socket de controle"
        fi
        echo "estado KMS anterior capturado antes do modeset"
        echo "estado KMS anterior restaurado explicitamente via CRTC/framebuffer"
        echo "recursos DRM/GBM/EGL e sessão libseat liberados após o Drop do dispositivo"
        echo "compositor encerrado backend=Drm"
        """
    )

    def write_stub(self, name, body):
        target = self.bin / name
        target.write_text("#!/usr/bin/env bash\n" + body, encoding="utf-8")
        target.chmod(0o700)

    def environment(self, **overrides):
        env = os.environ.copy()
        env.update(
            {
                "PATH": f"{self.bin}:{env.get('PATH', '')}",
                "FW_FAKE_VT_STATE": str(self.vt_state),
                "FW_FAKE_LOGINCTL_CALLS": str(self.loginctl_calls),
                "FW_DRM_TTY_TEST": "1",
                "FW_DRM_TTY_SIMULATION": "1",
                "FW_DRM_FAKE_TTY_DEVICE": "/dev/tty3",
                "FW_DRM_SSH_TARGET": "simulacao@host",
                "FW_DRM_RESTORE_VT": "2",
                "FW_COMPOSITOR_BIN": str(self.bin / "compositor"),
                "FW_TESTCLIENT_BIN": str(self.bin / "true-client"),
                "FW_SUITE_LOG_DIR": str(self.evidence),
                "FW_SUITE_TEST_NAME": "m0-08-drm-tty.sh",
                "FW_DRM_WATCHDOG_SECONDS": "5",
                "FW_DRM_PROBE_VISIBLE_SECONDS": "1",
                "FW_DRM_CONTROL_DIR": str(self.control_dir),
                "FW_DRM_POST_OBSERVE_SECONDS": "1",
            }
        )
        env.update(overrides)
        return env

    def run_runner(self, env):
        return subprocess.run(
            ["bash", str(RUNNER)],
            cwd=ROOT,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=120,
            check=False,
        )

    def test_probe_simulation_collects_diagnostics_without_watchdog(self):
        result = self.run_runner(self.environment(FW_DRM_RESTORE_PROBE_ONLY="1"))
        self.assertEqual(result.returncode, 0, result.stdout)
        evidence = self.evidence / "m0-08-drm-tty"
        summary = (evidence / "result.txt").read_text(encoding="utf-8")
        self.assertIn("restore_probe=ok", summary)
        self.assertIn("diagnostics=coletados_em_paralelo", summary)
        log = (evidence / "restore-probe.log").read_text(encoding="utf-8")
        self.assertNotIn("watchdog disparado", log)
        self.assertIn("watchdog_armed_after_client_frame=1", log)
        diagnostics = (evidence / "restore-probe.diagnostics.log").read_text(
            encoding="utf-8"
        )
        self.assertIn("fgconsole=", diagnostics)
        self.assertIn("logind", diagnostics.lower())

    def test_full_simulation_exercises_three_exits(self):
        result = self.run_runner(self.environment())
        self.assertEqual(result.returncode, 0, result.stdout)
        summary = (self.evidence / "m0-08-drm-tty" / "result.txt").read_text(
            encoding="utf-8"
        )
        for marker in (
            "drm_tty=ok",
            "emergency_shortcut=ok",
            "ssh_remote_stop=ok_sem_watchdog",
            "watchdog=disparo_e_restauração_comprovados",
            "vt_restore=ok",
            "vt_handoff=final_only",
        ):
            self.assertIn(marker, summary)
        vt_log = (self.evidence / "m0-08-drm-tty" / "vt-restore.txt").read_text(
            encoding="utf-8"
        )
        self.assertNotIn("origin=between_", vt_log)

    def test_local_shortcut_probe_needs_no_ssh(self):
        result = self.run_runner(
            self.environment(
                FW_DRM_LOCAL_SHORTCUT_ONLY="1",
                FW_DRM_SSH_TARGET="",
                FW_DRM_RESTORE_PROBE_ONLY="0",
            )
        )
        self.assertEqual(result.returncode, 0, result.stdout)
        evidence = self.evidence / "m0-08-drm-tty"
        summary = (evidence / "result.txt").read_text(encoding="utf-8")
        self.assertIn("local_shortcut_probe=ok", summary)
        self.assertIn("emergency_shortcut=ok", summary)
        self.assertIn("ssh_remote_stop=nao_executado_modo_local", summary)
        log = (evidence / "local-shortcut.log").read_text(encoding="utf-8")
        self.assertNotIn("watchdog disparado", log)
        self.assertTrue((evidence / "local-shortcut.diagnostics.log").exists())
        environment = (evidence / "environment.txt").read_text(encoding="utf-8")
        self.assertIn("control_dir=", environment)

    def test_forced_libseat_backend_is_required_in_the_log(self):
        result = self.run_runner(
            self.environment(
                FW_DRM_LIBSEAT_BACKEND="logind",
                LIBSEAT_BACKEND="logind",
                FW_DRM_RESTORE_PROBE_ONLY="1",
            )
        )
        self.assertEqual(result.returncode, 0, result.stdout)
        progress = (self.evidence / "m0-08-drm-tty" / "progress.txt").read_text(
            encoding="utf-8"
        )
        self.assertIn("restore-probe_libseat_backend=ok desired=logind", progress)

    def test_new_gdm_session_after_exit_fails_the_probe(self):
        result = self.run_runner(
            self.environment(
                FW_DRM_LOCAL_SHORTCUT_ONLY="1",
                FW_DRM_SSH_TARGET="",
                FW_DRM_RESTORE_PROBE_ONLY="0",
                FW_FAKE_GDM="1",
            )
        )
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("session_stability=FAIL", result.stdout)
        self.assertFalse(
            (self.evidence / "m0-08-drm-tty" / "result.txt").exists()
        )

    def test_watchdog_overlapping_visible_window_is_rejected(self):
        result = self.run_runner(
            self.environment(
                FW_DRM_RESTORE_PROBE_ONLY="1",
                FW_DRM_PROBE_VISIBLE_SECONDS="4",
                FW_DRM_WATCHDOG_SECONDS="5",
            )
        )
        self.assertEqual(result.returncode, 2, result.stdout)
        self.assertIn("não deixa margem", result.stdout)
        self.assertFalse((self.evidence / "m0-08-drm-tty" / "result.txt").exists())

    def test_local_launcher_refuses_to_run_without_physical_tty(self):
        result = subprocess.run(
            ["bash", str(LAUNCHER), "--local-shortcut", "2"],
            cwd=ROOT,
            env=os.environ.copy(),
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=30,
            check=False,
        )
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("TTY física livre", result.stdout)

    def test_full_launcher_requires_env_opt_in(self):
        result = subprocess.run(
            ["bash", str(LAUNCHER), "--full", "simulacao@host", "2"],
            cwd=ROOT,
            env=os.environ.copy(),
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=30,
            check=False,
        )
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("dupla confirmação", result.stdout)

    def test_full_runner_runs_only_with_explicit_opt_in(self):
        result = self.run_runner(
            self.environment(
                FW_DRM_TTY_FULL="1",
                FW_DRM_TTY_SIMULATION="1",
                FW_DRM_RESTORE_PROBE_ONLY="0",
                FW_DRM_LOCAL_SHORTCUT_ONLY="0",
            )
        )
        self.assertEqual(result.returncode, 0, result.stdout)
        summary = (self.evidence / "m0-08-drm-tty" / "result.txt").read_text(
            encoding="utf-8"
        )
        self.assertIn("drm_tty=ok", summary)

    def test_full_mode_still_requires_explicit_opt_in(self):
        result = self.run_runner(
            self.environment(
                FW_DRM_TTY_TEST="1",
                FW_DRM_TTY_SIMULATION="0",
                FW_DRM_RESTORE_PROBE_ONLY="0",
            )
        )
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("Modo não selecionado", result.stdout)


if __name__ == "__main__":
    unittest.main()
