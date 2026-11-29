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

    def test_frontmatter_status_matches_roadmap_in_this_repository(self):
        tasks, errors = STATUS_MODULE.read_tasks()
        self.assertEqual(errors, [])
        self.assertEqual(STATUS_MODULE.check_task_statuses(tasks), [])

    def test_frontmatter_status_detects_divergence_and_ignores_missing_files(self):
        tasks = [
            dict(id="X-01", st="done", box="x"),
            dict(id="X-02", st="done", box="x"),
            dict(id="X-03", st="blocked", box="!"),
            dict(id="X-04", st="todo", box=""),
            dict(id="X-05", st="doing", box="~ @teste 2026-11-29"),
        ]
        with tempfile.TemporaryDirectory(dir="/tmp/opencode") as directory:
            root = pathlib.Path(directory)

            def write(task_id, status=None):
                field = "" if status is None else f"status: {status}\n"
                (root / f"{task_id}.md").write_text(
                    f"---\nid: {task_id}\n{field}---\n", encoding="utf-8"
                )

            write("X-01", "doing")   # diverge de [x]
            write("X-02", "done")    # consistente
            write("X-03", "done")    # diverge de [!]
            write("X-05")            # campo status ausente
            # X-04 não tem arquivo: sem erro.
            errors = STATUS_MODULE.check_task_statuses(tasks, root)

        self.assertEqual(errors, [
            "tasks/X-01.md: status=doing diverge do ROADMAP [x] (esperado done)",
            "tasks/X-03.md: status=done diverge do ROADMAP [!] (esperado blocked)",
            "tasks/X-05.md: campo status ausente no frontmatter",
        ])


if __name__ == "__main__":
    unittest.main()
