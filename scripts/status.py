#!/usr/bin/env python3
"""Valida o ROADMAP, o frontmatter das tasks e gera o STATUS; `--check` também detecta STATUS desatualizado."""

import collections
import datetime
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
ROADMAP = ROOT / "docs/ROADMAP.md"
STATUS = ROOT / "docs/STATUS.md"
TASKS = ROOT / "tasks"
PATTERN = re.compile(r"^- \[([^\]]*)\] (\S+) · (.+?) · deps: (.+?) · aceite: (.+)$")
STATE_TO_STATUS = {"done": "done", "blocked": "blocked", "doing": "doing", "todo": "todo"}


def read_task_status(path):
    """Lê `status:` do frontmatter de tasks/<ID>.md; None se ausente."""
    in_frontmatter = False
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.strip() == "---":
            if in_frontmatter:
                break
            in_frontmatter = True
            continue
        if in_frontmatter:
            match = re.match(r"^status:\s*(\w+)", line)
            if match:
                return match.group(1)
    return None


def check_task_statuses(tasks, root=TASKS):
    """Falha quando o frontmatter de uma task diverge do box correspondente do ROADMAP."""
    errors = []
    for task in tasks:
        path = root / f"{task['id']}.md"
        if not path.is_file():
            continue
        expected = STATE_TO_STATUS.get(task["st"])
        if expected is None:
            continue
        actual = read_task_status(path)
        if actual is None:
            errors.append(f"tasks/{task['id']}.md: campo status ausente no frontmatter")
        elif actual != expected:
            errors.append(
                f"tasks/{task['id']}.md: status={actual} diverge do ROADMAP "
                f"[{task['box'].strip()}] (esperado {expected})"
            )
    return errors


def read_tasks():
    tasks, errors = [], []
    for line_number, line in enumerate(ROADMAP.read_text(encoding="utf-8").splitlines(), 1):
        if not line.startswith("- ["):
            continue
        match = PATTERN.match(line)
        if not match:
            errors.append(f"ROADMAP.md:{line_number}: formato inválido: {line[:80]}")
            continue
        box, task_id, title, deps, acceptance = match.groups()
        state = (
            "done" if box.strip() == "x" else
            "blocked" if box.strip() == "!" else
            "doing" if box.startswith("~") else
            "todo" if box.strip() == "" else "?"
        )
        if state == "?":
            errors.append(f"ROADMAP.md:{line_number}: estado inválido [{box}]")
        dependencies = [] if deps.strip() in ("—", "-") else [item.strip() for item in deps.split(",")]
        tasks.append(dict(id=task_id, title=title, deps=dependencies, st=state, box=box))

    ids = [task["id"] for task in tasks]
    for task in tasks:
        if ids.count(task["id"]) > 1:
            errors.append(f"ID duplicado: {task['id']}")
        for dependency in task["deps"]:
            if dependency not in ids:
                errors.append(f"{task['id']}: dependência inexistente {dependency}")
    errors.extend(check_task_statuses(tasks))
    return tasks, sorted(set(errors))


def render_status(tasks):
    done = {task["id"] for task in tasks if task["st"] == "done"}
    next_tasks = [
        task for task in tasks
        if task["st"] == "todo" and all(dependency in done for dependency in task["deps"])
    ]
    milestones = collections.OrderedDict()
    for task in tasks:
        milestones.setdefault(task["id"].split("-")[0], []).append(task)

    lines = [
        "# STATUS (gerado por `python3 scripts/status.py` — não editar à mão)", "",
        f"Atualizado: {datetime.date.today()}  ·  Feito: {len(done)}/{len(tasks)}", "",
        "## Próximas tarefas disponíveis (deps satisfeitas)",
    ]
    lines += [f"- **{task['id']}** · {task['title']}" for task in next_tasks[:8]] or ["- (nenhuma)"]
    lines += ["", "## Em andamento"]
    lines += [
        f"- {task['id']} · {task['title']} `{task['box']}`"
        for task in tasks if task["st"] == "doing"
    ] or ["- nada"]
    lines += ["", "## Bloqueadas"]
    lines += [
        f"- {task['id']} · {task['title']}"
        for task in tasks if task["st"] == "blocked"
    ] or ["- nada"]
    lines += ["", "## Progresso por marco"]
    for milestone, milestone_tasks in milestones.items():
        completed = sum(1 for task in milestone_tasks if task["st"] == "done")
        lines.append(f"- {milestone}: {completed}/{len(milestone_tasks)}")
    return "\n".join(lines) + "\n"


def comparable_status(text):
    """A data de geração não torna o STATUS semanticamente desatualizado."""
    return [line for line in text.splitlines() if not line.startswith("Atualizado:")]


def main(argv):
    if len(argv) > 1 or (argv and argv[0] != "--check"):
        print(f"uso: {pathlib.Path(__file__).name} [--check]", file=sys.stderr)
        return 2

    tasks, errors = read_tasks()
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1

    expected = render_status(tasks)
    if argv == ["--check"]:
        if not STATUS.exists():
            print("docs/STATUS.md ausente; rode `python3 scripts/status.py`", file=sys.stderr)
            return 1
        actual = STATUS.read_text(encoding="utf-8")
        if comparable_status(actual) != comparable_status(expected):
            print("docs/STATUS.md desatualizado; rode `python3 scripts/status.py`", file=sys.stderr)
            return 1
        print(f"roadmap ok ({len(tasks)} tarefas); STATUS sincronizado")
        return 0

    STATUS.write_text(expected, encoding="utf-8")
    print("docs/STATUS.md atualizado")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
