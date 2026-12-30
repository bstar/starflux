"""Inspect the most recent local preview receipt without launching anything."""
import fcntl
import json
import os
from pathlib import Path
import re
import stat
import sys
import time

def private_file(path, flags):
    fd = os.open(path, flags | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    info = os.fstat(fd)
    if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid()
            or info.st_mode & 0o077 or info.st_nlink != 1):
        os.close(fd)
        raise ValueError('Unsafe activity file')
    return os.fdopen(fd, 'rb')


LAUNCH_HINTS = {
    'flux-build': 'Check the Nix dependency build in the terminal',
    'flux-tests-codex-writer': 'Failed test agent_state::tests::codex_resume_checks_live_writer_and_allows_released_files',
    'flux-tests': 'Check failed Cargo tests in the terminal',
    'preparation': 'Check reviewed inputs and builds',
    'preflight': 'Check display, workspace and host readiness',
    'spawn': 'Check viewer executable and reservation',
    'placement': 'Inspect viewer and workspace before retry',
    'recovery': 'Inspect existing viewer and desktop binding',
    'attach-spawn': 'Check attach support and desktop binding',
    'attach-placement': 'Inspect attached viewer before retry',
}


def launch_status():
    unknown = dict(freshness='unknown')
    try:
        root = Path.home() / '.starflux-preview'
        info = root.lstat()
        if not (stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid()
                and stat.S_IMODE(info.st_mode) == 0o700):
            return unknown
        with private_file(root / 'latest', os.O_RDONLY) as source:
            if stat.S_IMODE(os.fstat(source.fileno()).st_mode) != 0o600:
                return unknown
            match = re.fullmatch(rb'([1-9][0-9]{12}) ([1-9][0-9]?) ([a-z-]+) (running|failed|interrupted|verified)'
                                 rb'(?: (wm|hypr):(occupied|pinned|viewer|slots|dock|count|peer|inventory)'
                                 rb':([0-9]{1,5}):([0-9]{1,5}):([0-9]{1,5}):([0-9]{1,5}):([A-Z-]))?\n',
                                 source.read(129))
            if not match or match.end() > 128:
                return unknown
            stamp, workspace, stage, outcome = (x.decode('ascii') for x in match.groups()[:4])
            details = {}
            if match[5]:
                if outcome != 'failed':
                    return unknown
                details = dict(backend=match[5].decode(), reason_code=match[6].decode(),
                               windows=int(match[7]), target=int(match[8]), pinned=int(match[9]),
                               panels=int(match[10]), slot=match[11].decode())
            age = time.time_ns() // 1_000_000 - int(stamp)
            if age < 0 or stage not in LAUNCH_HINTS or (
                    outcome == 'verified' and stage not in ('placement', 'attach-placement', 'recovery')):
                return unknown
            if outcome == 'running':
                try:
                    fcntl.flock(source, fcntl.LOCK_SH | fcntl.LOCK_NB)
                    outcome = 'interrupted'
                except BlockingIOError:
                    pass
            fresh = age < 900_000
            reason = {'running': 'Await placement checks', 'verified': 'Viewer placement checked only'}.get(
                outcome, LAUNCH_HINTS[stage])
            return dict(**details, attempt_ms=int(stamp), workspace=int(workspace), stage=stage,
                        outcome=outcome, reason=reason, freshness='current' if fresh else 'stale',
                        placement_verified=fresh and outcome == 'verified')
    except (OSError, ValueError):
        return unknown


if __name__ == "__main__":
    if sys.argv[1:] != ["--launch-status"]:
        sys.exit("usage: preview-status.py --launch-status")
    print(json.dumps(launch_status()))
