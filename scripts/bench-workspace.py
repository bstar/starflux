"""Opt-in host-side development measurements. See docs/development/workspace-performance.md."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
PHASES = {"fresh": ("build", "test"), "incremental": ("edit", "build", "test"),
          "unit": ("unit",), "instrument": ("instrument",)}



def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def measure(steps, cwd, env):
    times = {}
    cpu = peak = 0
    start = time.monotonic_ns()
    ok = False
    for name, command in steps:
        tick = time.monotonic_ns()
        try:
            if callable(command):
                command()
                ok = True
            else:
                with subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as proc:
                    _, status, usage = os.wait4(proc.pid, 0)
                    proc.returncode = os.waitstatus_to_exitcode(status)
                    ok = proc.returncode == 0
                    cpu += usage.ru_utime + usage.ru_stime
                    peak = max(peak, usage.ru_maxrss)
        except OSError:
            ok = False
        times[name] = (time.monotonic_ns() - tick) / 1e6
        if not ok:
            break
    wall = (time.monotonic_ns() - start) / 1e6
    return dict(ok=ok, phases=times, wall_ms=wall, child_cpu_ms=cpu * 1000,
                max_child_kib=peak)


def fixture(count):
    rows = {"fresh": [], "incremental": []}
    for _ in range(count):
        with tempfile.TemporaryDirectory(prefix="flux-bench-", dir="/tmp") as tmp:
            cwd = Path(tmp)
            env = {k: v for k, v in os.environ.items()
                   if not k.startswith(("CARGO", "RUST", "SCCACHE"))}
            env.update(HOME=tmp, CARGO_HOME=str(cwd / "cargo"), CARGO_INCREMENTAL="1")
            (cwd / "Cargo.toml").write_text(
                '[package]\nname="fixture"\nversion="0.1.0"\nedition="2021"\n[lib]\npath="lib.rs"\n')
            (cwd / "Cargo.lock").write_text(
                'version = 4\n[[package]]\nname = "fixture"\nversion = "0.1.0"\n')

            def edit(value):
                (cwd / "lib.rs").write_text(
                    f"pub fn add(x:u32)->u32 {{ x + {value} }}\n"
                    f"#[test] fn check() {{ assert_eq!(add(10), {10 + value}); }}\n")

            edit(1)
            commands = [(step, ["cargo", step, "--frozen", "--lib", "-j1"])
                        for step in ("build", "test")]
            first = measure(commands, cwd, env)
            rows["fresh"].append(first)
            if first["ok"]:
                rows["incremental"].append(measure(
                    [("edit", lambda: edit(2)), *commands], cwd, env))
    return rows


def android(action, count):
    require(action in ("unit", "instrument"))
    tools = json.loads(os.environ["STARFLUX_REMOTE_TOOLS"])
    require(type(tools) is dict)
    wrapper = tools["starflux-android"]
    require(isinstance(wrapper, str) and wrapper.startswith("/nix/store/") and wrapper.endswith("/bin/starflux-android"))
    steps = [(action, [wrapper, action])]
    return {action: [measure(steps, ROOT, os.environ) for _ in range(count)]}


def require(condition):
    if not condition:
        raise ValueError


def number(value):
    return type(value) in (int, float) and math.isfinite(value) and value >= 0


def distribution(values):
    values = sorted(values)
    require(all(number(x) for x in values))
    median = statistics.median(values)
    require(number(median))
    return dict(n=len(values), median=median,
                p95=values[math.ceil(.95 * len(values)) - 1])


def summary(report):
    require(type(report) is dict)
    require(set(report) == {"conditions", "samples"})
    c = report["conditions"]
    require(type(c) is dict)
    require(set(c) == {"version", "lock", "runner", "workload", "count", "pair", "state", "target", "load"})
    require(c["lock"] == digest(ROOT / "flake.lock") and c["runner"] == digest(Path(__file__)))
    require(type(c["version"]) is int and c["version"] == 1)
    require(type(c["pair"]) is int and 1 <= c["pair"] <= 999999)
    count = c["count"]
    require(type(count) is int and 1 <= count <= 1000)
    work = c["workload"]
    require(work in ("fixture", "unit", "instrument"))
    require(c["load"] in ("idle", "paired"))
    target = c["target"]
    if work == "fixture":
        require(target == "fixture")
    else:
        require(isinstance(target, str) and len(target) == 40
                and all(x in "0123456789abcdef" for x in target))
    groups = report["samples"]
    require(type(groups) is dict)
    require(set(groups) == ({"fresh", "incremental"} if work == "fixture" else {work}))
    require(c["state"] == ("fresh-then-incremental" if work == "fixture" else "uncontrolled"))
    result = {}
    for group in (("fresh", "incremental") if work == "fixture" else (work,)):
        rows = groups[group]
        require(type(rows) is list and len(rows) == count)
        good = []
        for row in rows:
            require(type(row) is dict)
            require(set(row) == {"ok", "phases", "wall_ms", "child_cpu_ms", "max_child_kib"})
            require(type(row["ok"]) is bool and number(row["wall_ms"]) and row["wall_ms"] > 0)
            require(number(row["child_cpu_ms"]))
            require(type(row["max_child_kib"]) is int and row["max_child_kib"] >= 0)
            phases = row["phases"]
            names = PHASES[group]
            require(isinstance(phases, dict) and phases and set(phases) == set(names[:len(phases)]))
            require(all(number(v) for v in phases.values()) and sum(phases.values()) <= row["wall_ms"])
            if row["ok"]:
                require(len(phases) == len(names) and row["max_child_kib"] > 0
                        and all(v > 0 for v in phases.values()))
                good.append(row)
        elapsed = sum(r["wall_ms"] for r in rows)
        require(number(elapsed))
        stats = dict(attempts=count, failures=count-len(good),
                     completed_per_second=1000 * len(good) / elapsed if elapsed else None)
        require(not rows or number(stats['completed_per_second']))
        if good:
            for key in ("wall_ms", "child_cpu_ms", "max_child_kib"):
                stats[key] = distribution(r[key] for r in good)
            for phase in PHASES[group]:
                stats[phase + "_ms"] = distribution(r["phases"][phase] for r in good)
        result[group] = stats
        if group == "fresh":
            count = len(good)
    return result


def compare(left, right):
    a, b = summary(left), summary(right)
    require(left["conditions"] == right["conditions"])
    for stats in (a, b):
        require(all(v["attempts"] and not v["failures"] for v in stats.values()))
    return {"baseline": a, "candidate": b}


def unique(items):
    require(len(dict(items)) == len(items))
    return dict(items)


class Parser(argparse.ArgumentParser):
    def error(self, message):
        raise ValueError


def main():
    parser = Parser(allow_abbrev=False)
    sub = parser.add_subparsers(dest="mode", required=True)
    run = sub.add_parser("run", allow_abbrev=False)
    run.add_argument("--pair", required=True, type=int)
    run.add_argument("--count", type=int, default=10)
    run.add_argument("--authorized-android", choices=["unit", "instrument"])
    run.add_argument("--target-revision")
    run.add_argument("--load", required=True, choices=["idle", "paired"])
    run.add_argument("output", type=Path)
    diff = sub.add_parser("compare")
    diff.add_argument("files", nargs=2, type=Path)
    args = parser.parse_args()
    if args.mode == "compare":
        require(not args.files[0].samefile(args.files[1]))
        print(json.dumps(compare(*(json.loads(p.read_bytes(), object_pairs_hook=unique)
                                   for p in args.files)), indent=2))
        return 0
    require(1 <= args.count <= 1000 and 1 <= args.pair <= 999999)
    action = args.authorized_android
    if action:
        require(args.target_revision and len(args.target_revision) == 40
                and all(x in "0123456789abcdef" for x in args.target_revision))
    else:
        require(args.target_revision is None)
    conditions = dict(load=args.load, target=args.target_revision or "fixture",
                      version=1, lock=digest(ROOT / "flake.lock"), runner=digest(Path(__file__)),
                      workload=action or "fixture", pair=args.pair, count=args.count,
                      state="uncontrolled" if action else "fresh-then-incremental")
    require(not os.path.lexists(args.output) and args.output.parent.is_dir())
    samples = android(action, args.count) if action else fixture(args.count)
    report = dict(conditions=conditions, samples=samples)
    stats = summary(report)
    with os.fdopen(os.open(args.output, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "w") as out:
        json.dump(report, out, allow_nan=False)
    print(json.dumps(stats, indent=2))
    return int(any(not row["ok"] for rows in samples.values() for row in rows))


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, TypeError, KeyError, OSError, OverflowError, RecursionError):
        raise SystemExit("Invalid, incomplete or incompatible measurement, environment or output.")
