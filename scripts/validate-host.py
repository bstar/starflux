"""Read-only prerequisite evidence for a fresh Omarchy pair."""
import argparse
import contextlib
import fcntl
import io
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import stat
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
launcher = runpy.run_path(str(ROOT / "scripts/remote-preflight.py"), run_name="launcher")
TOOLS = "starflux starflux-desktop-start starflux-android bash git codex kitty nvim nix python3 ssh tmux env".split()
# Only use trusted builds with non-launching help.
HELP = {
    "starport": (["desktop"], ["--ssh", "--remote-executable", "--session", "--starflux"]),
    "starscreen": ([], ["--port", "--ssh", "--remote-executable", "--starflux"]),
    "starwm": (["wayland"], ["--port"]),
}


def port_flags(output):
    """Read declarations, never incidental flag mentions in descriptions."""
    usage = [line.strip() for line in output.splitlines() if line.strip().startswith("Usage:")]
    if usage == ["Usage: starport desktop [OPTIONS]"]:
        _, _, options = output.partition("\nOptions:\n")
        flags = set()
        for line in options.splitlines():
            if not line.strip():
                break
            match = re.fullmatch(r"[ \t]+(--[\w-]+)(?:[ \t]+(.*))?", line)
            if match:
                flag, tail = match.groups()
                if flag in ("--session", "--ssh", "--remote-executable"):
                    if not re.match(r"<[^>\s]+>(?:\s|$)", tail or ""):
                        continue
                elif (tail or "").startswith(("<", "[")):
                    continue
                flags.add(flag)
        return flags
    # Older explicit one-line synopses must also prove SSH is optional locally.
    line = output.strip().removeprefix("Usage: ").removeprefix("starport ")
    if not re.fullmatch(
            r"desktop(?: \[--ssh[ =]\w+\])?(?: \[--remote-executable[ =]\w+\])?"
            r" --session[ =]\w+ --starflux(?: \[--attach-only\])?", line):
        return set()
    return set(re.findall(r"--[\w-]+", line))


def store_binary(value, name):
    path = Path(value)
    if (path.name != name or not re.fullmatch(
            r"/nix/store/[a-z0-9]{32}-[A-Za-z0-9+_.?=-]+/bin/[a-z0-9-]+", value)
            or ".." in path.parts or not path.resolve(strict=True).is_relative_to("/nix/store")
            or not path.is_file() or not os.access(path, os.X_OK)):
        raise ValueError
    return str(path)


def probe(argv, search=""):
    return subprocess.run(argv, env={"PATH": search, "HOME": "/dev/null", "LC_ALL": "C"},
                          cwd="/", stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, timeout=10, check=True).stdout


def kvm_version():
    path = Path("/dev/kvm")
    if not stat.S_ISCHR(path.lstat().st_mode):
        return False
    fd = os.open(path, os.O_RDWR | os.O_NOFOLLOW)
    try:
        return fcntl.ioctl(fd, 0xAE00) == 12  # KVM_GET_API_VERSION, no VM creation
    finally:
        os.close(fd)


def owned_display():
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    display = runtime / os.environ["WAYLAND_DISPLAY"]
    return (runtime.is_absolute() and launcher["private"](runtime)
            and display.is_socket() and display.stat().st_uid == os.getuid())


def workspace(tree):
    root = Path(tree) / "workspace"
    if root.is_symlink():
        return False
    for name in ("flake.nix", "flake.lock"):
        file = root / name
        if not file.is_file() or file.is_symlink() or not file.stat().st_size:
            return False
    lock = json.loads(file.read_bytes())
    return lock["root"] in lock["nodes"]


def render_access():
    return any(stat.S_ISCHR(p.lstat().st_mode) and os.access(p, os.R_OK | os.W_OK)
               for p in Path("/dev/dri").glob("renderD*"))


def validate(args, *, local=False):
    checks = {}
    paths = {}
    issues = {}

    def check(name, test):
        try:
            checks[name] = bool(test())
            if not checks[name]:
                issues[name] = "requirement unmet"
        except (OSError, ValueError, TypeError, KeyError, RuntimeError,
                subprocess.SubprocessError, SystemExit) as exc:
            issues[name] = type(exc).__name__
            checks[name] = False
        return checks[name]

    search = os.environ.get("STARFLUX_REMOTE_PATH", "")
    check("remote_shell_manifest", lambda: search and os.environ.get("STARFLUX_REMOTE_SOURCE")
          and os.environ.get("STARFLUX_REMOTE_TOOLS"))

    def tool(name):
        expected = json.loads(os.environ["STARFLUX_REMOTE_TOOLS"])[name]
        if not search or any(not Path(d).is_relative_to("/nix/store") or ".." in Path(d).parts
                             for d in search.split(":")):
            return False
        if shutil.which(name, path=search) != expected:
            return False
        if name == "python3" and not Path(expected).samefile(sys.executable):
            return False
        paths[name] = store_binary(expected, name)
        return True

    for name in TOOLS:
        check(name, lambda: tool(name))

    def approved_bins():
        manifest = json.loads(os.environ["STARFLUX_REMOTE_TOOLS"])
        if "claude" in manifest and not tool("claude"):
            return False
        # Reject extra directories even when they follow every expected tool.
        # Android readiness is independent of the desktop checks.
        bins = {str(Path(path).parent) for path in paths.values()}
        return set(search.split(os.pathsep)) == bins

    check("approved_remote_bins", approved_bins)

    def matching_source():
        source = Path(os.environ["STARFLUX_REMOTE_SOURCE"]).resolve(strict=True)
        return source.is_relative_to("/nix/store") and all(
            (source / f).read_bytes() == (ROOT / f).read_bytes()
            for f in ("flake.lock", "flake.nix", "scripts/remote-preflight.py",
                      "scripts/validate-host.py", "scripts/preview-workspace.py",
                      "docs/agent-skill.md"))

    check("remote_source", matching_source)
    check("embedded_skill", lambda: checks["starflux"]
          and checks["remote_source"] and probe([paths["starflux"], "agent", "skill"], search)
          == (ROOT / "docs/agent-skill.md").read_bytes())

    def companion(name, subcommand, flags):
        if not getattr(args, name):
            return False
        binary = store_binary(getattr(args, name), name)
        paths[name] = binary
        output = probe([binary, *subcommand, "--help"]).decode()
        if local:
            flags = [flag for flag in flags if flag not in ("--ssh", "--remote-executable")]
        declared = port_flags(output) if name == "starport" else None
        for flag in flags:
            checks[name + " " + flag] = flag in declared if declared is not None else bool(re.search(
                r"(?:^|[\s\[(,|])" + re.escape(flag) + r"(?=[\s,=\])|]|$)", output))
        return all(checks[name + " " + flag] for flag in flags)

    for name, (subcommand, flags) in HELP.items():
        check(name, lambda: companion(name, subcommand, flags))

        if not getattr(args, name):
            issues[name] = "no pinned executable supplied"

    def mapping():
        base, host, fields = launcher["read_mapping"]()
        return (host == args.host and fields == args.pair and base == args.state
                and stat.S_IMODE(base.stat().st_mode) == 0o700)

    check("private_mapping_matches_order", mapping)

    def isolation():
        base = args.state.resolve(strict=True)
        if (not args.state.is_absolute() or base != args.state or not launcher["private"](base)
                or base.is_relative_to("/nix/store") or not os.access(base, os.W_OK | os.X_OK)
                or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.-]*", args.host)):
            return False
        with contextlib.redirect_stderr(io.StringIO()):
            selected = args.session if local and getattr(args, "attach", False) else None
            plans = launcher["make_plans"](args, base, selected, {}, "")
        a, b = plans
        return (not Path(a["cwd"]).samefile(b["cwd"])
                and all(Path(p["cwd"]).is_absolute() and not base.is_relative_to(p["cwd"])
                        and not Path(p["cwd"]).is_relative_to(base)
                        and os.access(p["cwd"], os.X_OK) for p in plans)
                and all(a["env"][key] != b["env"][key] for key in a["env"]))

    check("existing_disjoint_plans" if local and getattr(args, "attach", False)
          else "fresh_disjoint_plans", isolation)
    for slot, tree in zip("AB", args.pair[2::3]):
        check("workspace_lock_" + slot, lambda: Path(tree).is_absolute() and workspace(tree))
    check("wayland_environment", lambda: os.environ.get("XDG_RUNTIME_DIR")
          and os.environ.get("WAYLAND_DISPLAY"))
    check("owned_wayland_socket", owned_display)
    check("render_node_access", render_access)
    check("kvm_character_device", lambda: stat.S_ISCHR(Path("/dev/kvm").lstat().st_mode))
    check("kvm_read_write", lambda: os.access("/dev/kvm", os.R_OK | os.W_OK))
    check("kvm_api_12", kvm_version)
    android = {key for key in checks if key.startswith(("workspace_lock_", "kvm_"))
               or key == "starflux-android"}
    return dict(desktop_preflight_passed=all(checks[k] for k in checks.keys() - android),
                android_prerequisites_passed=all(checks[k] for k in android),
                android_sdk="untested", preflight_passed=all(checks.values()), checks=checks, paths=paths, issues=issues,
                live_acceptance="untested", emulator_acceleration="untested")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--desktop-only", action="store_true",
                        help="use desktop prerequisites alone for exit status")
    parser.add_argument("--host", required=True)
    parser.add_argument("--state", required=True, type=Path)
    for name in HELP:
        parser.add_argument("--" + name, metavar="PINNED_BINARY")
    parser.add_argument("pair", nargs=6, metavar="FIELD")
    args = parser.parse_args()
    result = validate(args)
    print(json.dumps(result, indent=2))
    sys.exit(0 if result["desktop_preflight_passed" if args.desktop_only else "preflight_passed"] else 1)
