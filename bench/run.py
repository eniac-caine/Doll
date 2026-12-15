"""Times the same work in Doll, Python and Rust, and checks the answers agree.

    python bench/run.py [--doll path/to/doll] [--runs 5]

Each benchmark folder holds one program per language. Every program prints its answer,
and the table says whether that answer is exactly Doll's. Times are the best of several
runs of the whole program, start-up included, on this computer. Rust is compiled with
`rustc -O` first, which isn't timed. Results go to standard output as Markdown.
"""

from __future__ import annotations

import argparse
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))

BENCHMARKS = [
    (
        "loans",
        "2,000 loans paid off monthly for 30 years in exact money (720,000 roundings to the cent)",
    ),
    ("sum", "The sum of 1/i² for 20 million i, in binary floating point"),
]


def version(cmd: list[str]) -> str:
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, check=True).stdout
        return out.strip().splitlines()[0]
    except (OSError, subprocess.CalledProcessError):
        return "not found"


def timed(cmd: list[str], runs: int) -> tuple[float, str]:
    best = float("inf")
    answer = ""
    for _ in range(runs):
        start = time.perf_counter()
        done = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")
        took = time.perf_counter() - start
        if done.returncode != 0:
            raise SystemExit(f"{' '.join(cmd)} failed:\n{done.stderr}")
        best = min(best, took)
        answer = done.stdout.strip()
    return best, answer


def main() -> None:
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser()
    parser.add_argument("--doll", default=os.environ.get("DOLL_PATH") or shutil.which("doll"))
    parser.add_argument("--runs", type=int, default=5)
    args = parser.parse_args()
    if not args.doll:
        raise SystemExit("Can't find doll: put it on PATH, set DOLL_PATH, or pass --doll.")
    rustc = shutil.which("rustc")

    print("| Benchmark | Program | Time | Answer | Same as Doll |")
    print("|---|---|---:|---|---|")
    with tempfile.TemporaryDirectory() as build:
        for name, what in BENCHMARKS:
            folder = os.path.join(HERE, name)
            doll_file = os.path.join(folder, f"{name}.doll")
            programs = [
                ("Doll", [args.doll, "run", doll_file]),
                ("Doll, interpreter only", [args.doll, "run", "--interpret", doll_file]),
                ("Python", [sys.executable, os.path.join(folder, f"{name}.py")]),
            ]
            float_py = os.path.join(folder, f"{name}_float.py")
            if os.path.exists(float_py):
                programs.append(("Python, float and round()", [sys.executable, float_py]))
            if rustc:
                exe = os.path.join(build, name + (".exe" if os.name == "nt" else ""))
                subprocess.run(
                    [rustc, "-O", "--edition", "2021", os.path.join(folder, f"{name}.rs"), "-o", exe],
                    check=True,
                )
                programs.append(("Rust (`rustc -O`)", [exe]))
            reference = None
            for i, (label, cmd) in enumerate(programs):
                took, answer = timed(cmd, args.runs)
                if reference is None:
                    reference = answer
                same = "—" if i == 0 else ("yes" if answer == reference else "**no**")
                title = f"**{name}**: {what}" if i == 0 else ""
                print(f"| {title} | {label} | {took:.2f} s | `{answer}` | {same} |")

    print()
    print(f"- Doll: {version([args.doll, 'version'])}")
    print(f"- Python: {platform.python_version()}")
    print(f"- Rust: {version(['rustc', '--version'])}")
    print(f"- Computer: {platform.system()} {platform.release()}, {platform.machine()}, {os.cpu_count()} logical processors")


if __name__ == "__main__":
    main()
