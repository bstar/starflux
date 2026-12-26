"""Offline checks for portfolio scope, exclusivity and cleanup."""
from concurrent.futures import ThreadPoolExecutor
import fcntl
import importlib.util
import json
import os
import select
import sys
import time
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('planner', Path(__file__).with_name('portfolio-planner.py'))
planner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(planner)


class Handoff(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.portfolio = dict(projects=str(root), order=str(root / 'order.json'),
                              session='default', id='star')
        self.members = {}
        for key in ['wm', 'amp']:
            member = dict(id=key, directory=str(root / key), host=None, ssh_config=None)
            self.members[key] = member
            (root / (key + '.json')).write_text(json.dumps(dict(member, workspace=key)))
        self.order = root / 'order.json'
        self.order.write_text(json.dumps(dict(categories=dict(
            groups=[dict(id='star')], assignments=dict(wm='star', amp='star')))))

    def run_task(self, key):
        return planner.dispatch(self.portfolio, self.members[key], 'verify', 'codex')

    @patch.object(planner, 'invoke')
    def test_only_current_members_can_receive_tasks(self, invoke):
        def call(name, **kwargs):
            return planner.call(self.portfolio, 'codex', name, kwargs)
        self.assertEqual(set(json.loads(call('list_projects'))), {'wm', 'amp'})
        with self.assertRaises(ValueError):
            call('delegate', project='outside', task='verify')
        self.order.write_text('{}')
        with self.assertRaises(ValueError):
            call('delegate', project='wm', task='verify')
        invoke.assert_not_called()

    @patch.object(planner, 'invoke')
    def test_moved_project_is_refused(self, invoke):
        self.order.write_text('{}')
        with self.assertRaises(ValueError):
            self.run_task('wm')
        invoke.assert_not_called()

    @patch.object(planner, 'invoke')
    def test_only_active_project_is_locked_and_failure_releases_it(self, invoke):
        def worker(cli, prompt, cwd, **kwargs):
            if cwd.name == 'amp':
                return 'independent'
            with self.assertRaises(BlockingIOError):
                self.run_task('wm')
            self.assertEqual(self.run_task('amp'), 'independent')
            raise subprocess.CalledProcessError(1, cli)
        invoke.side_effect = worker
        with self.assertRaises(subprocess.CalledProcessError):
            self.run_task('wm')
        invoke.side_effect = None
        invoke.return_value = 'retried'
        self.assertEqual(self.run_task('wm'), 'retried')


    def test_spawn_failure(self):
        def fail(*args, **kwargs):
            job = planner.activity(self.portfolio)['jobs'][0]
            self.assertEqual(job['status'], 'submitted')
            self.assertIsNone(job['worker_pid'])
            raise FileNotFoundError()
        with patch.object(planner.subprocess, 'Popen', side_effect=fail):
            with self.assertRaises(FileNotFoundError):
                self.run_task('wm')
        job = planner.activity(self.portfolio)['jobs'][0]
        self.assertEqual(job['status'], 'failed')
        self.assertIsNone(job['started_at'])
        self.assertIsNotNone(job['finished_at'])

    def test_get_status_includes_safe_workspace_counts(self):
        root = self.order.parent
        member = dict(self.members["wm"], workspace="wm", directory="~/projects/EVE/eve-convex")
        (root / "wm.json").write_text(json.dumps(member))
        folder = root / ".starflux-preview"
        folder.mkdir(mode=0o700)
        path = folder / "latest"
        path.write_text(f"{time.time_ns() // 1000000} 2 preflight failed wm:pinned:8:0:8:7:H\n")
        path.chmod(0o600)
        with patch.dict(os.environ, HOME=str(root)):
            launch = json.loads(planner.call(self.portfolio, "codex", "get_status", {}))["launch"]
        self.assertEqual([launch[k] for k in ("backend", "reason_code", "windows", "target",
                                             "pinned", "panels", "slot")],
                         ["wm", "pinned", 8, 0, 8, 7, "H"])

    def test_launch_membership_and_approval_are_independent(self):
        root = self.order.parent
        cfg = root / 'wm.json'
        member = json.loads(cfg.read_text())
        status = lambda: json.loads(planner.call(self.portfolio, 'codex', 'get_status', {}))
        with patch.object(planner, 'launch_status', return_value={'freshness': 'unknown'}) as read:
            self.assertNotIn('launch', status())
            member.update(directory='~/projects/EVE/eve-convex', host='remote')
            cfg.write_text(json.dumps(member))
            self.assertNotIn('launch', status())
            member.update(host=None, ssh_config='alternate')
            cfg.write_text(json.dumps(member))
            self.assertNotIn('launch', status())
            read.assert_not_called()
            member.update(ssh_config=None)
            cfg.write_text(json.dumps(member))
            self.assertEqual(status()['launch'], {'freshness': 'unknown'})
            planner.call(self.portfolio, 'codex', 'request_preview', {'project': 'wm'})
            self.assertEqual(status()['launch'], {'freshness': 'unknown'})
            self.assertNotIn('launch', planner.activity(self.portfolio))
            member.update(collection='other')
            cfg.write_text(json.dumps(member))
            self.assertNotIn('launch', status())
            self.assertEqual(read.call_count, 2)

    @patch.object(planner, 'invoke', return_value=planner.PREVIEW_REPLY)
    def test_worker_review(self, invoke):
        def register(key, directory):
            path = self.order.parent / (key + '.json')
            path.write_text(json.dumps(dict(workspace=key, directory=directory)))

        def submit(task=planner.WORKER_PREVIEW):
            return planner.call(self.portfolio, 'codex', 'delegate', dict(project='amp', task=task))

        register('wm', '~/projects/EVE/eve-convex')
        with self.assertRaises(ValueError):
            submit()
        register('amp', '~/projects/star/starflux')
        self.assertEqual(submit('ordinary assignment'), planner.PREVIEW_REPLY)
        invoke.return_value = planner.PREVIEW_REPLY + ' --workspace 3'
        with self.assertRaises(ValueError):
            submit()
        invoke.return_value = planner.PREVIEW_REPLY
        self.assertFalse(planner.activity(self.portfolio)['previews'])
        first = json.loads(submit())['preview']
        self.assertEqual(first['workspace'], 2)
        self.assertEqual(json.loads(submit())['preview'], first)
        self.assertEqual(planner.activity(self.portfolio)['previews'], [first])

        def moved(*args, **kwargs):
            register('amp', '/other')
            return planner.PREVIEW_REPLY
        invoke.side_effect = moved
        with self.assertRaises(ValueError):
            submit()

    def test_preview(self):
        root = self.order.parent
        cfg = root / 'wm.json'
        project = json.loads(cfg.read_text())
        def request(**args):
            return json.loads(planner.call(self.portfolio, 'codex', 'request_preview', args))
        with self.assertRaises(ValueError):
            request(project='wm')
        project.update(directory='~/projects/EVE/eve-convex')
        cfg.write_text(json.dumps(project))
        for bad in [True, None, 0, 100, 2.0, '2', [], {}, '2;exit']:
            with self.assertRaises(ValueError):
                request(project='wm', workspace=bad)
        for name in ['shell', 'executable', 'env', 'path', 'target']:
            with self.assertRaises(ValueError):
                request(project='wm', **{name: '/tmp/evil'})
        for bad in ['../wm', 'outside', 'amp', None]:
            with self.assertRaises(ValueError):
                request(project=bad)
        with ThreadPoolExecutor(max_workers=4) as pool:
            results = list(pool.map(lambda _: request(project='wm', workspace=99), range(4)))
        first = results[0]
        self.assertEqual(results, [first] * 4)
        self.assertEqual(len(planner.activity(self.portfolio)['previews']), 1)
        self.assertEqual(request(project='wm'), first)
        with patch.object(planner.time, 'time', return_value=first['expires_at'] / 1000 + 1):
            self.assertNotEqual(first['id'], request(project='wm')['id'])
            self.assertEqual(planner.activity(self.portfolio)['previews'][0]['status'], 'expired')
        def acknowledge(data, now):
            data['previews'][-1].update(status='accepted', updated_at=now)
        planner.activity(self.portfolio, acknowledge)
        self.assertEqual(request(project='wm')['status'], 'accepted')
        project.update(host='remote')
        cfg.write_text(json.dumps(project))
        with self.assertRaises(ValueError):
            request(project='wm')
        self.order.write_text('{}')
        with self.assertRaises(ValueError):
            request(project='wm')

    def test_recovery_and_retention(self):
        def seed(data, now):
            data['jobs'] = [dict(project='wm', id=str(i), status='completed') for i in range(128)]
            data['jobs'].append(dict(project='wm', id='lost', status='running',
                                     owner_pid=os.getpid(), owner_birth='previous'))
        planner.activity(self.portfolio, seed)
        jobs = planner.activity(self.portfolio)['jobs']
        self.assertEqual(len(jobs), 128)
        self.assertEqual(jobs[-1]['status'], 'abandoned')
        self.assertTrue(jobs[-1]['finished_at'])
        root = self.order.parent / 'portfolio-agents/default/star/activity'
        self.assertEqual(root.stat().st_mode & 0o777, 0o700)
        self.assertEqual((root / 'state.json').stat().st_mode & 0o777, 0o600)
        with (root / 'state.lock').open('rb') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            with self.assertRaises(BlockingIOError):
                planner.activity(self.portfolio)
            self.assertIn('wm', planner.call(self.portfolio, 'codex', 'list_projects', {}))
        (root / 'state.json').unlink()
        (root / 'state.json').symlink_to(self.order)
        with self.assertRaises(OSError):
            planner.activity(self.portfolio)

    def test_unpinned_package_executable(self):
        for value in ("nix", "/usr/bin/nix", "/tmp/bin/nix", None):
            with self.assertRaises(ValueError):
                planner.package_nix(value)

    def test_package_review(self):
        root = self.order.parent
        cwd = root / "wm"
        cwd.mkdir()
        project = Path(planner.__file__).resolve().parents[1]
        for name in ("flake.nix", "flake.lock"):
            (cwd / name).write_bytes((project / name).read_bytes())
        identity = planner.nix_identity("wm", cwd)
        for name in ("Cargo.toml", "Cargo.lock", "LICENSE", "LICENSES", "README.md", "src",
                     "native", "terminal-client", "vendor", "scripts", "docs", "examples",
                     "themes", "testdata", "packaging"):
            (cwd / name).mkdir()
        module = cwd / "src/portfolio_activity.rs"
        module.write_text("unindexed")
        nix = "/nix/store/c6xj53zsvvgcr232kkfcg6v8q0j6acwl-nix-2.34.8/bin/nix"

        def desktop(mode, token=None):
            return planner.prepare_nix(root, identity, mode, nix, token)

        def delegate(task, **kwargs):
            return json.loads(planner.call(self.portfolio, "codex", "delegate",
                                           dict(project="wm", task=task, **kwargs)))

        with (patch.object(planner, "PACKAGE_ROOT", str(cwd)),
              patch.object(planner.subprocess, "run") as run,
              patch.object(planner, "invoke") as invoke,
              patch.object(planner, "package_nix", side_effect=lambda value:
                           self.assertEqual(value, nix))):
            with self.assertRaises(ValueError):
                desktop("review")
            run.return_value.stdout = json.dumps(dict(variables={
                "PATH": dict(type="exported", value=str(Path(sys.executable).parent))}))
            desktop("prepare")
            run.reset_mock()
            direct = desktop("review")
            self.assertEqual(direct[2], "none")
            for field in ("args", "env", "path", "command"):
                with self.assertRaises(ValueError):
                    delegate(planner.PACKAGE_REQUEST, **{field: "bad"})
            self.assertEqual(delegate(planner.PACKAGE_REQUEST)["status"], "pending")
            with self.assertRaises(ValueError):
                desktop("build", direct[0])
            review = desktop("review")
            self.assertEqual(review[2], "pending")
            saved = (root / "wm.json").read_bytes()
            (root / "wm.json").write_text(json.dumps(dict(json.loads(saved), host="remote")))
            with self.assertRaises(ValueError):
                desktop("build", review[0])
            (root / "wm.json").write_bytes(saved)
            module.write_text("changed")
            with self.assertRaises(ValueError):
                desktop("build", review[0])
            module.unlink()
            module.symlink_to(root / "wm.json")
            with self.assertRaises(OSError):
                desktop("review")
            module.unlink()
            module.write_text("unindexed")
            with self.assertRaises(ValueError):
                delegate(planner.PACKAGE_REQUEST + " --impure")
            with patch.object(planner.time, "monotonic_ns", return_value=time.monotonic_ns() + 301_000_000_000):
                with self.assertRaises(ValueError):
                    desktop("build", review[0])
            with patch.object(planner.time, "time", return_value=time.time() + 601):
                self.assertEqual(delegate(planner.PACKAGE_STATUS)["status"], "expired")
                with self.assertRaises(ValueError):
                    desktop("build", review[0])
            with self.assertRaises(ValueError):
                planner.call(self.portfolio, "codex", "delegate",
                             dict(project="amp", task=planner.PACKAGE_REQUEST))
            run.assert_not_called()
            invoke.assert_not_called()

            def build(cmd, **kwargs):
                self.assertEqual(cmd, [nix, "build", "--offline", "--no-update-lock-file",
                                       "--no-accept-flake-config", "--no-link", ".#starflux"])
                self.assertEqual(set(kwargs["env"]), {"HOME", "PATH", "NIX_CONFIG", "XDG_CACHE_HOME"})
                self.assertEqual(kwargs["env"]["XDG_CACHE_HOME"],
                                 os.getenv("XDG_CACHE_HOME") or str(Path.home() / ".cache"))
                self.assertEqual((kwargs["cwd"] / "src/portfolio_activity.rs").read_text(), "unindexed")
                self.assertNotEqual(kwargs["cwd"], cwd)

            run.side_effect = build
            desktop("build", review[0])
            self.assertEqual(delegate(planner.PACKAGE_STATUS),
                             dict(target=".#starflux", source=review[1], status="succeeded"))
            with self.assertRaises(ValueError):
                desktop("build", review[0])
            run.assert_called_once()
            run.side_effect = subprocess.CalledProcessError(1, "sensitive")
            token = desktop("review")[0]
            with self.assertRaises(subprocess.CalledProcessError):
                desktop("build", token)
            self.assertEqual(delegate(planner.PACKAGE_STATUS)["status"], "failed")
            desktop("disable")
            with self.assertRaises(ValueError):
                desktop("build", token)

    @patch.object(planner.subprocess, "check_output", return_value='[{"name":"other","enabled":true}]')
    def test_planner_resume_stays_restricted(self, _):
        for tail in ([], ["resume", "saved-thread"]):
            args = planner.planner_command(["--sandbox", "read-only", *tail])
            self.assertEqual(args[:3], ["codex", "--sandbox", "read-only"])
            self.assertEqual(args[3:], ["-c", 'approval_policy="never"',
                "-c", 'mcp_servers.portfolio.tools.list_projects.approval_mode="approve"',
                "-c", 'mcp_servers.portfolio.tools.delegate.approval_mode="approve"',
                "-c", 'mcp_servers.portfolio.tools.get_status.approval_mode="approve"',
                "-c", 'mcp_servers.portfolio.tools.request_preview.approval_mode="approve"',
                "-c", "mcp_servers.other.enabled=false", *tail])

    @patch.object(planner.subprocess, "Popen")
    def test_network_launch_and_revocation(self, popen):
        root = self.order.parent
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        cwd = Path(temp.name)
        member = self.members["wm"]
        member["directory"] = str(cwd)
        config = root / "wm.json"
        config.write_text(json.dumps(dict(member, workspace="wm", network_access=True)))
        self.portfolio["nix"] = sys.executable
        setting = root / "wm.worker-network"
        forged = cwd / setting.name
        forged.write_text(json.dumps(["wm", str(cwd)]))
        forged.chmod(0o600)
        worker = popen.return_value.__enter__.return_value
        worker.pid = os.getpid()
        worker.returncode = 0
        worker.poll.return_value = 0
        worker.communicate.return_value = ("trust", None)
        def launch(enabled):
            planner.dispatch(self.portfolio, member, "resume -c sandbox_workspace_write.network_access=true", "codex")
            args = popen.call_args.args[0]
            self.assertEqual(args[:4], ["codex", "exec", "--skip-git-repo-check", "--ephemeral"])
            self.assertEqual(args[6:8], ["--sandbox", "workspace-write"])
            self.assertEqual(args[-3:], ["-c", "sandbox_workspace_write.network_access=" + json.dumps(enabled), "-"])
            self.assertEqual(sum("network_access" in a for a in args), 1)
            self.assertNotIn("resume", args)
            self.assertFalse(any("approval" in a for a in args))
            return args
        launch(False)
        setting.symlink_to(forged)
        launch(False)
        setting.unlink()
        planner.publish_receipt(setting, ["amp", str(cwd)])
        launch(False)
        planner.publish_receipt(setting, ["wm", str(root)])
        launch(False)
        planner.publish_receipt(setting, ["wm", str(cwd)])
        setting.chmod(0o644)
        launch(False)
        setting.chmod(0o600)
        with self.assertRaises(ValueError):
            planner.call(self.portfolio, "codex", "delegate",
                         dict(project="wm", task="verify", network=True))

        def inspect(args, **kwargs):
            settings = dict(a.split("=", 1) for a in args if a.startswith("shell_environment_policy.set."))
            cache = Path(json.loads(settings["shell_environment_policy.set.XDG_CACHE_HOME"]))
            self.assertEqual(cache.stat().st_mode & 0o777, 0o700)
            (cache / "probe").touch()
            self.assertEqual(json.loads(settings["shell_environment_policy.set.PATH"]).split(":")[0],
                             str(Path(sys.executable).parent))
            return popen.return_value
        popen.side_effect = inspect
        args = launch(True)
        popen.side_effect = None
        self.assertFalse(Path(json.loads(next(a.split("=", 1)[1] for a in args if ".XDG_CACHE_HOME=" in a))).exists())
        self.assertFalse(planner.trusted_network(root, member, "claude"))
        remote = dict(member, host="remote")
        self.assertFalse(planner.trusted_network(root, remote, "codex"))
        planner.invoke("codex", "trust", cwd, remote=remote, started=lambda pid: None)
        self.assertIn("network_access=false", popen.call_args.args[0][-1])
        planner.invoke("claude", "trust", cwd, started=lambda pid: None)
        self.assertNotIn("network_access", str(popen.call_args.args[0]))
        # A prepared shell cannot grant network access. Trust bypasses it,
        # and revocation restores the previous prepared command.
        for name in ("flake.nix", "flake.lock"):
            (cwd / name).write_text("{}")
        receipt = planner.nix_receipt(root, "wm")
        receipt.parent.mkdir(mode=0o700)
        planner.publish_receipt(receipt, dict(identity=planner.nix_identity("wm", cwd),
                                              tools={"PATH": str(Path(sys.executable).parent)}))
        self.assertNotIn("STARFLUX_NIX_WORKER", str(launch(True)))
        setting.unlink()
        with patch.object(planner.shutil, "which", return_value=sys.executable):
            prepared = launch(False)
        self.assertIn('shell_environment_policy.set.STARFLUX_NIX_WORKER="1"', prepared)
        receipt.unlink()
        launch(False)

    def test_nix_review_and_receipts(self):
        root = self.order.parent
        member = self.members["wm"]
        cwd = Path(member["directory"])
        cwd.mkdir()
        for name in ("flake.nix", "flake.lock"):
            (cwd / name).write_text("{}")
        identity = planner.nix_identity("wm", cwd)
        tools = {"PATH": str(Path(sys.executable).parent)}
        export = dict(variables={"PATH": dict(type="exported", value=tools["PATH"]),
                                 "BASH_ENV": dict(type="exported", value="/tmp/bad")})
        with patch.object(planner.subprocess, "run") as run:
            with self.assertRaises(ValueError):
                planner.prepare_nix(root, identity, "deny")
            self.assertIsNone(planner.worker_tools(root, member, "codex"))
            run.assert_not_called()
            run.side_effect = subprocess.CalledProcessError(1, "nix")
            with self.assertRaises(subprocess.CalledProcessError):
                planner.prepare_nix(root, identity, "prepare")
            with self.assertRaisesRegex(ValueError, "incomplete"):
                self.run_task("wm")
            run.side_effect = None
            run.return_value.stdout = json.dumps(export)
            planner.prepare_nix(root, identity, "prepare")
            self.assertEqual(run.call_args.args[0], ["nix", "print-dev-env", "--json",
                             "--no-update-lock-file", "--no-accept-flake-config", ".#default"])
            self.assertEqual(run.call_args.kwargs["cwd"], str(cwd))
            self.assertEqual(planner.worker_tools(root, member, "codex"), tools)
            self.assertIsNone(planner.worker_tools(root, self.members["amp"], "codex"))
            for altered, cli in [(dict(member, host="remote"), "codex"), (member, "claude")]:
                with self.assertRaises(ValueError):
                    planner.worker_tools(root, altered, cli)
            (cwd / "flake.lock").write_text("changed")
            run.reset_mock()
            with self.assertRaisesRegex(ValueError, "changed"):
                planner.prepare_nix(root, identity, "prepare")
            with self.assertRaisesRegex(ValueError, "Stale"):
                self.run_task("wm")
            run.assert_not_called()
            receipt = planner.nix_receipt(root, "wm")
            receipt.write_text("[]")
            with self.assertRaises(ValueError):
                self.run_task("wm")
            receipt.unlink()
            receipt.symlink_to(cwd / "flake.lock")
            with self.assertRaises(ValueError):
                self.run_task("wm")
            planner.prepare_nix(root, identity, "disable")
            self.assertIsNone(planner.worker_tools(root, member, "codex"))
        for bad in [None, {}, {"PATH": "/usr/bin"}, {"PATH": tools["PATH"] + ":"},
                    dict(tools, HOME="/tmp"), dict(tools, PATH=tools["PATH"] + "/..")]:
            with self.assertRaises(ValueError):
                planner.pinned_tools(bad)

    @unittest.skipUnless(os.getenv("STARFLUX_TEST_DESKTOP_NIX"),
                         "requires the packaged desktop Nix executable")
    def test_unprepared_nix_environment(self):
        nix = os.environ["STARFLUX_TEST_DESKTOP_NIX"]
        cwd = self.order.parent / "wm"
        cwd.mkdir()
        with tempfile.TemporaryDirectory(prefix="flux-nix-", dir="/tmp") as cache:
            options = planner.network_overrides(nix, cache)
            prefix = "shell_environment_policy.set."
            settings = dict(arg[len(prefix):].split("=", 1) for arg in options
                            if arg.startswith(prefix))
            env = dict(HOME=str(self.order.parent), CODEX_HOME=str(self.order.parent),
                       TMPDIR=str(self.order.parent), XDG_RUNTIME_DIR=str(self.order.parent))
            probe = """
set -eu
test "$(command -v nix)" = "$1"
test "$XDG_CACHE_HOME" = "$2"
test -z "${STARFLUX_NIX_WORKER+x}"
test "$(stat -c %a "$2")" = 700
printf 42 > "$2/probe"
nix --offline --store 'local?read-only=true' \\
    --extra-experimental-features 'nix-command read-only-local-store' \\
    eval --impure --raw --expr 'builtins.readFile (builtins.getEnv "XDG_CACHE_HOME" + "/probe")'
"""
            cmd = ["bash", "--noprofile", "--norc", "-c", probe, "probe", nix, cache]
            # Exercise the generated settings under the caller's filesystem policy.
            direct = dict(env, **{k: json.loads(v) for k, v in settings.items()})
            self.assertEqual(subprocess.check_output(cmd, cwd=cwd, env=direct), b"42")
            codex = os.getenv("STARFLUX_TEST_CODEX")
            if codex:
                Path(cache, "probe").unlink()
                self.assertEqual(subprocess.check_output(
                    [codex, "sandbox", "-c", "sandbox_mode=workspace-write",
                     *options, "-c", "sandbox_workspace_write.network_access=false",
                     "--", *cmd], cwd=cwd, env=dict(env, PATH=os.environ["PATH"])), b"42")

    @unittest.skipUnless(os.getenv("STARFLUX_TEST_NIX_JSON") and os.getenv("STARFLUX_TEST_CODEX"),
                         "requires cached print-dev-env JSON and pinned Codex")
    def test_cached_nix_sandbox(self):
        root = self.order.parent
        member = self.members["wm"]
        cwd = Path(member["directory"])
        cwd.mkdir()
        for name in ("flake.nix", "flake.lock"):
            (cwd / name).write_bytes((Path(planner.__file__).parents[1] / name).read_bytes())
        with patch.object(planner.subprocess, "run") as prepare:
            prepare.return_value.stdout = Path(os.environ["STARFLUX_TEST_NIX_JSON"]).read_bytes()
            planner.prepare_nix(root, planner.nix_identity("wm", cwd), "prepare")
        codex = os.environ["STARFLUX_TEST_CODEX"]
        original = subprocess.Popen
        seen = []

        def sandbox(args, **kwargs):
            self.assertEqual(args[:2], ["codex", "exec"])
            self.assertEqual(args[args.index("--sandbox") + 1], "workspace-write")
            options = args[args.index("workspace-write") + 1:-1]
            seen.extend(options)
            env = dict(HOME=str(root), CODEX_HOME=str(root), PATH="/no/inherited/tools")
            probe = """
import os, subprocess
from pathlib import Path
assert os.environ['STARFLUX_NIX_WORKER'] == '1'
assert '/no/inherited/tools' not in os.environ['PATH']
cache = Path(os.environ['XDG_CACHE_HOME'])
assert cache.stat().st_mode & 0o777 == 0o700
(cache / 'probe').touch()
Path('ok.rs').write_text('fn main() {}')
subprocess.run(['rustc', 'ok.rs'], check=True)
subprocess.run(['cargo', '--version'], check=True)
print(cache)
"""
            kwargs["env"] = env
            return original([codex, "sandbox", "-c", "sandbox_mode=workspace-write",
                             *options, "--", "python3", "-IB", "-c", probe], **kwargs)

        with patch.object(planner.subprocess, "Popen", side_effect=sandbox):
            listed = json.loads(planner.call(self.portfolio, "codex", "list_projects", {}))
            self.assertIn("wm", listed)
            report = planner.call(self.portfolio, "codex", "delegate",
                                  dict(project="wm", task="verify"))
        self.assertIn("cargo ", report)
        self.assertTrue((cwd / "ok").is_file())
        self.assertFalse(Path(report.splitlines()[-1]).exists())
        # Strict parsing with a nonexistent provider stops before any model request.
        result = subprocess.run([codex, "exec", "--strict-config", "--skip-git-repo-check",
                                 "--ephemeral", "--sandbox", "workspace-write", *seen,
                                 "-c", "model_provider=offline_missing", "probe"], cwd=cwd,
                                env=dict(HOME=str(root), CODEX_HOME=str(root), PATH="/empty"),
                                capture_output=True, text=True)
        self.assertIn("offline_missing", result.stderr)
        self.assertIn("not found", result.stderr)

    def test_stdio(self):
        root = self.order.parent
        for key in self.members:
            (root / key).mkdir()
        script = root / 'planner.py'
        script.write_bytes(Path(planner.__file__).read_bytes())
        (root / 'portfolio.json').write_text(json.dumps(self.portfolio))
        fake = root / 'codex'
        fake.write_text(f'#!{sys.executable} -I\n' + """
import sys, time
from pathlib import Path
prompt = sys.stdin.read()
if 'FAIL' in prompt:
    sys.exit(9)
if 'BLOCK' in prompt:
    Path('ready').touch()
    time.sleep(10)
print('private report')
""")
        fake.chmod(0o700)
        with subprocess.Popen([sys.executable, '-IB', script, 'codex'], env={'PATH': str(root)},
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0) as proc:
            def send(rid, name, **args):
                msg = dict(id=rid, method='tools/call', params=dict(name=name, arguments=args))
                proc.stdin.write(json.dumps(msg).encode() + b'\n')

            def receive(rid, error=False):
                self.assertTrue(select.select([proc.stdout], [], [], 2)[0], 'response timeout')
                reply = json.loads(proc.stdout.readline())
                self.assertEqual(reply['id'], rid)
                self.assertEqual(reply['result'].get('isError', False), error)
                return reply['result']['content'][0]['text']
            try:
                send('blocked', 'delegate', project='wm', task='BLOCK secret')
                for _ in range(200):
                    if (root / 'wm/ready').exists():
                        break
                    time.sleep(.01)
                self.assertTrue((root / 'wm/ready').exists())
                send(0, 'list_projects')
                send(1, 'get_status')
                self.assertIn('wm', json.loads(receive(0)))
                row = json.loads(receive(1))['jobs'][0]
                self.assertEqual(row['status'], 'running')
                self.assertLessEqual(row['submitted_at'], row['started_at'])
                send(2, 'delegate', project='wm', task='duplicate')
                self.assertIn('locked', receive(2, True))
                send(3, 'delegate', project='amp', task='FAIL')
                receive(3, True)
                send(4, 'delegate', project='amp', task='success')
                self.assertEqual(receive(4), 'private report')
                proc.stdin.write(b'{"method":"notifications/cancelled","params":{"requestId":"blocked"}}\n')
                receive('blocked', True)
                send(5, 'get_status')
                raw = receive(5)
                self.assertNotIn('secret', raw)
                self.assertNotIn('private report', raw)
                jobs = json.loads(raw)['jobs']
                self.assertEqual([j['status'] for j in jobs], ['canceled', 'failed', 'completed'])
                self.assertTrue(all(j['finished_at'] and j['started_at'] for j in jobs))
            finally:
                proc.stdin.close()
                proc.wait(timeout=4)


if __name__ == '__main__':
    unittest.main()
