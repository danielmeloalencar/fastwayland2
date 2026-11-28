import contextlib
import importlib.util
import io
import pathlib
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
SPEC = importlib.util.spec_from_file_location("fw_status", ROOT / "scripts/status.py")
assert SPEC is not None and SPEC.loader is not None
STATUS_MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(STATUS_MODULE)


class StatusTest(unittest.TestCase):
    def test_comparable_status_ignores_generation_date(self):
        self.assertEqual(
            STATUS_MODULE.comparable_status("Atualizado: ontem\nconteúdo\n"),
            ["conteúdo"],
        )

    def test_check_accepts_current_status_and_rejects_stale_status(self):
        tasks, errors = STATUS_MODULE.read_tasks()
        self.assertEqual(errors, [])
        original_path = STATUS_MODULE.STATUS
        try:
            with tempfile.TemporaryDirectory(dir="/tmp/opencode") as directory:
                STATUS_MODULE.STATUS = pathlib.Path(directory) / "STATUS.md"
                STATUS_MODULE.STATUS.write_text(STATUS_MODULE.render_status(tasks), encoding="utf-8")
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                    self.assertEqual(STATUS_MODULE.main(["--check"]), 0)
                    STATUS_MODULE.STATUS.write_text("desatualizado\n", encoding="utf-8")
                    self.assertEqual(STATUS_MODULE.main(["--check"]), 1)
        finally:
            STATUS_MODULE.STATUS = original_path


if __name__ == "__main__":
    unittest.main()
