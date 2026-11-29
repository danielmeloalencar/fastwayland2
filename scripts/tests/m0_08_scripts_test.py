"""Checagens seguras dos scripts separados do ensaio M0-08."""

import os
import pathlib
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
TTY_SCRIPT = ROOT / "scripts" / "m0-08-full-tty.sh"
MONITOR_SCRIPT = ROOT / "scripts" / "m0-08-host-monitor.sh"


def run(script, *args):
    return subprocess.run(
        ["bash", str(script), *args],
        cwd=ROOT,
        env=os.environ.copy(),
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        timeout=30,
        check=False,
    )


class M08ScriptsTest(unittest.TestCase):
    def test_full_tty_help(self):
        result = run(TTY_SCRIPT, "--help")
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn("TTY3 física", result.stdout)

    def test_full_launcher_accepts_target_as_positional_argument(self):
        env = os.environ.copy()
        env.pop("FW_DRM_SSH_TARGET", None)
        env["FW_DRM_TTY_FULL"] = "1"
        result = subprocess.run(
            ["bash", str(ROOT / "scripts" / "test-m0-08-tty.sh"),
             "--full", "simulacao@host", "2"],
            cwd=ROOT,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=30,
            check=False,
        )
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("TTY física", result.stdout)
        self.assertNotIn("destino SSH", result.stdout)

    def test_full_tty_refuses_non_tty_before_anything(self):
        result = run(TTY_SCRIPT)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("TTY física", result.stdout)

    def test_host_monitor_help(self):
        result = run(MONITOR_SCRIPT, "--help")
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn("journal.log", result.stdout)

    def test_host_monitor_validation_accepts_real_samples(self):
        with tempfile.TemporaryDirectory(dir="/tmp/opencode") as directory:
            target = pathlib.Path(directory)
            (target / "journal.log").write_text(
                "systemd-logind[1]: Seat seat0 changed\n", encoding="utf-8"
            )
            (target / "sampler.log").write_text(
                "1730000000.123456\nfgconsole=3\n--- dri/0/clients ---\n"
                "   PID  USER  DEVICE\n",
                encoding="utf-8",
            )
            result = run(MONITOR_SCRIPT, "validate", str(target))
            self.assertEqual(result.returncode, 0, result.stdout)
            self.assertIn("monitor_validation=ok", result.stdout)

    def test_host_monitor_validation_rejects_sudo_error(self):
        with tempfile.TemporaryDirectory(dir="/tmp/opencode") as directory:
            target = pathlib.Path(directory)
            (target / "journal.log").write_text(
                "sudo: uma senha é necessária\n", encoding="utf-8"
            )
            (target / "sampler.log").write_text(
                "sudo: uma senha é necessária\n", encoding="utf-8"
            )
            result = run(MONITOR_SCRIPT, "validate", str(target))
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("validate=FAIL", result.stdout)

    def test_host_monitor_rejects_unknown_action(self):
        result = run(MONITOR_SCRIPT, "explodir")
        self.assertEqual(result.returncode, 2, result.stdout)
        self.assertIn("Uso:", result.stdout)


if __name__ == "__main__":
    unittest.main()
