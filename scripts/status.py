#!/usr/bin/env python3
"""Lê docs/ROADMAP.md e (re)gera docs/STATUS.md. `--check` só valida o formato."""
import re, sys, pathlib, datetime, collections
root = pathlib.Path(__file__).resolve().parent.parent
pat = re.compile(r"^- \[([^\]]*)\] (\S+) · (.+?) · deps: (.+?) · aceite: (.+)$")
tasks, errors = [], []
for n, ln in enumerate((root / "docs/ROADMAP.md").read_text(encoding="utf-8").splitlines(), 1):
    if not ln.startswith("- ["):
        continue
    m = pat.match(ln)
    if not m:
        errors.append(f"ROADMAP.md:{n}: formato inválido: {ln[:80]}")
        continue
    box, tid, title, deps, aceite = m.groups()
    st = "done" if box.strip() == "x" else "blocked" if box.strip() == "!" else "doing" if box.startswith("~") else "todo" if box.strip() == "" else "?"
    if st == "?":
        errors.append(f"ROADMAP.md:{n}: estado inválido [{box}]")
    d = [] if deps.strip() in ("—", "-") else [x.strip() for x in deps.split(",")]
    tasks.append(dict(id=tid, title=title, deps=d, st=st, box=box))
ids = [t["id"] for t in tasks]
for t in tasks:
    if ids.count(t["id"]) > 1: errors.append(f"ID duplicado: {t['id']}")
    for d in t["deps"]:
        if d not in ids: errors.append(f"{t['id']}: dependência inexistente {d}")
if errors:
    print("\n".join(sorted(set(errors)))); sys.exit(1)
if "--check" in sys.argv:
    print(f"roadmap ok ({len(tasks)} tarefas)"); sys.exit(0)
done = {t["id"] for t in tasks if t["st"] == "done"}
nxt = [t for t in tasks if t["st"] == "todo" and all(d in done for d in t["deps"])]
by = collections.OrderedDict()
for t in tasks:
    by.setdefault(t["id"].split("-")[0], []).append(t)
out = ["# STATUS (gerado por `python3 scripts/status.py` — não editar à mão)", "",
       f"Atualizado: {datetime.date.today()}  ·  Feito: {len(done)}/{len(tasks)}", "",
       "## Próximas tarefas disponíveis (deps satisfeitas)"]
out += [f"- **{t['id']}** · {t['title']}" for t in nxt[:8]] or ["- (nenhuma)"]
out += ["", "## Em andamento"]
out += [f"- {t['id']} · {t['title']} `{t['box']}`" for t in tasks if t["st"] == "doing"] or ["- nada"]
out += ["", "## Bloqueadas"]
out += [f"- {t['id']} · {t['title']}" for t in tasks if t["st"] == "blocked"] or ["- nada"]
out += ["", "## Progresso por marco"]
for k, v in by.items():
    out.append(f"- {k}: {sum(1 for t in v if t['st']=='done')}/{len(v)}")
(root / "docs/STATUS.md").write_text("\n".join(out) + "\n", encoding="utf-8")
print("docs/STATUS.md atualizado")
