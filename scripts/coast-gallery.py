"""Plot coast descriptors and shores. See docs/COAST-PROFILES-PLAN.md.

python scripts/coast-gallery.py descriptors .artifacts/coast-teachers/region-descriptors.jsonl region
python scripts/coast-gallery.py shores region .artifacts/coast-teachers/*-region.json

Pictures go in .artifacts/coast-gallery/.
"""
import json
import sys
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

OUT = Path(__file__).resolve().parents[1] / ".artifacts" / "coast-gallery"


def style(name):
    generated = name.startswith("v2:") or name.startswith("gen:")
    return {"ls": "--" if generated else "-", "lw": 2.4 if generated else 1.6,
            "marker": "o" if not generated else "s", "ms": 3}


def descriptors(path, label):
    rows, seen = [], set()
    for line in Path(path).read_text().splitlines():
        d = json.loads(line)
        if d["profile"] in seen:
            continue
        seen.add(d["profile"])
        rows.append(d)
    panels = [
        ("dimension", "Richardson dimension (r vs 2r)", lambda b: b["dimension"]),
        ("persistence", "persistence (mean cos of turn)", lambda b: b["persistence"]),
        ("inlets/km", "inlets per km (mouth in (r/2, r])", lambda b: b["inlets"]["perKm"]),
        ("inlet aspect", "inlet depth / mouth (median)", lambda b: b["inlets"]["aspect"]),
        ("capes/km", "capes per km (mouth in (r/2, r])", lambda b: b["capes"]["perKm"]),
        ("nesting", "finer inlets per inlet", lambda b: b["nesting"]),
        ("alignment k=2", "axial alignment |⟨e^{2iθ}⟩|", lambda b: b["alignment"][0]),
        ("alignment k=4", "four-fold alignment |⟨e^{4iθ}⟩|", lambda b: b["alignment"][1]),
    ]
    fig, axes = plt.subplots(2, 4, figsize=(22, 10))
    for ax, (key, title, get) in zip(axes.flat, panels):
        for d in rows:
            r = [b["ruler"] / 1000 for b in d["bands"]]
            v = [get(b) if get(b) is not None else np.nan for b in d["bands"]]
            ax.plot(r, v, label=d["profile"], **style(d["profile"]))
        ax.set_xscale("log")
        ax.set_title(title, fontsize=10)
        ax.set_xlabel("ruler (km)")
        ax.grid(alpha=0.3)
    axes.flat[0].legend(fontsize=8, ncol=2)
    fig.suptitle(f"Coast descriptors, {label} extent: real teachers (solid) vs current V2 (dashed)")
    fig.tight_layout()
    OUT.mkdir(parents=True, exist_ok=True)
    target = OUT / f"descriptors-{label}.png"
    fig.savefig(target, dpi=90)
    print(target)
    table = OUT / f"bodies-{label}.txt"
    with table.open("w") as f:
        f.write(f"{'profile':>22} {'count':>6} {'per km':>7} {'ln area':>8} {'sd':>5} {'elong':>6} {'parallel':>8} {'offset':>7} {'cluster':>7}\n")
        for d in rows:
            b = d["bodies"]
            f.write(f"{d['profile']:>22} {b['count']:>6} {b['perKm'] or 0:7.3f} {b['logArea'][0]:8.2f} {b['logArea'][1]:5.2f} "
                    f"{b['elongation'] or 0:6.2f} {b['parallel'] or 0:8.2f} {b['offset'] or 0:7.2f} {b['clustering'] or 0:7.2f}\n")
    print(table)


def shores(label, paths):
    n = len(paths)
    cols = 4
    rows = (n + cols - 1) // cols
    fig, axes = plt.subplots(rows, cols, figsize=(6 * cols, 6 * rows))
    for ax, path in zip(np.atleast_1d(axes).flat, paths):
        s = json.loads(Path(path).read_text())
        for c in s["courses"]:
            a = np.asarray(c)
            ax.plot(a[:, 0] / 1000, a[:, 1] / 1000, color="#2b4c7e", lw=0.6)
        for r in s["rings"] + s.get("reefs", []):
            a = np.asarray(r)
            ax.fill(a[:, 0] / 1000, a[:, 1] / 1000, color="#c9b27c", lw=0.3, ec="#2b4c7e")
        ax.set_aspect("equal")
        ax.set_title(f"{s['profile']} — {s['about']}", fontsize=10)
        ax.set_xlabel("km")
    for ax in list(np.atleast_1d(axes).flat)[n:]:
        ax.axis("off")
    fig.tight_layout()
    OUT.mkdir(parents=True, exist_ok=True)
    target = OUT / f"shores-{label}.png"
    fig.savefig(target, dpi=80)
    print(target)


if __name__ == "__main__":
    if sys.argv[1] == "descriptors":
        descriptors(sys.argv[2], sys.argv[3])
    else:
        shores(sys.argv[2], sys.argv[3:])
