#!/usr/bin/env python3
"""Files pasted or dropped on the presenting computer reach the pane.

A terminal pastes a dropped or copied file as its path. With --ssh the
project lives on an SSH host (a private sshd on 127.0.0.1), which cannot use
the presenting computer's path: STAR/FLUX sends the files themselves, stages
them on the host and pastes their paths there. Without --ssh the host is this
computer and the paste is left as it was. Ordinary text is never changed.

Runs the real cells frontend in a private PTY, with a private runtime.
"""
import argparse, fcntl, getpass, json, os, pty, secrets, shlex, shutil, signal, socket
import struct, subprocess, termios, threading, time
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
parser.add_argument('--ssh', action='store_true', help='Put the project on a private SSH host')
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
app = Path(os.environ.get('STARFLUX_TEST_APP', str(root / 'scripts/run-local.sh'))).resolve()
report = root / 'target/pasted-files-proof'
report.mkdir(parents=True, exist_ok=True)


from proof_directory import ProofDirectory
with ProofDirectory(prefix='starflux-pastef-') as directory:
    tmp = Path(directory)
    processes = []
    logs = []
    try:
        runtime = tmp / 'runtime'
        runtime.mkdir(mode=0o700)
        state = runtime / 'starflux'
        state.mkdir(mode=0o700)
        name = 'pastef-' + secrets.token_hex(4)
        fixture = tmp / 'fixture.py'
        fixture.write_text("""import os,select,sys,tty
from pathlib import Path
tty.setraw(0)
os.write(1, b'\\x1b[?2004hPASTE_READY\\r\\n')
with open(Path(sys.argv[1])/'input', 'ab', buffering=0) as out:
    while True:
        if not select.select([0],[],[],.1)[0]:continue
        data=os.read(0,65536)
        if not data: break
        out.write(data)
""")
        shell = tmp / 'shell'
        shell.write_text('#!/bin/sh\nexec python3 '
                         + shlex.quote(str(fixture)) + ' ' + shlex.quote(str(tmp)) + '\n')
        shell.chmod(0o700)
        env = {k: v for k, v in os.environ.items() if k not in (
            'KITTY_WINDOW_ID', 'KITTY_PID', 'KITTY_LISTEN_ON', 'WAYLAND_DISPLAY', 'DISPLAY',
            'SSH_CONNECTION', 'SSH_TTY', 'TMUX', 'STY', 'STAR_CORE_TERMINAL_SOCKET')}
        env.update(XDG_RUNTIME_DIR=str(runtime), XDG_DATA_HOME=str(tmp / 'data'),
                   XDG_CONFIG_HOME=str(tmp / 'config'), SHELL=str(shell), TERM='xterm',
                   STAR_TERMINAL_RENDERER='kitty-pixels', STARFLUX_KITTY=str(tmp / 'kitty-must-not-run'))
        ssh_options = []
        project = dict(workspace=name, host=None, directory=str(tmp), agent=None,
                       executable=str(app), project_host=True)
        if args.ssh:
            for key in ('host', 'client'):
                subprocess.run(['ssh-keygen', '-q', '-t', 'ed25519', '-N', '', '-f', str(tmp / key)], check=True)
            (tmp / 'authorized_keys').write_text((tmp / 'client.pub').read_text())
            with socket.socket() as sock:
                sock.bind(('127.0.0.1', 0))
                port = sock.getsockname()[1]
            (tmp / 'known_hosts').write_text(f'[127.0.0.1]:{port} ' + (tmp / 'host.pub').read_text())
            (tmp / 'sshd_config').write_text(
                f'Port {port}\nListenAddress 127.0.0.1\nHostKey {tmp}/host\nPidFile {tmp}/sshd.pid\n'
                f'AuthorizedKeysFile {tmp}/authorized_keys\nStrictModes no\nPasswordAuthentication no\n'
                'KbdInteractiveAuthentication no\nUsePAM no\n'
                'AcceptEnv XDG_RUNTIME_DIR XDG_DATA_HOME XDG_CONFIG_HOME SHELL\n'
                f'AllowUsers {getpass.getuser()}\nPerSourcePenalties no\nLogLevel ERROR\n')
            log = (report / 'sshd.log').open('w')
            logs.append(log)
            processes.append(subprocess.Popen(
                [shutil.which('sshd') or '/usr/sbin/sshd', '-D', '-e', '-f', str(tmp / 'sshd_config')],
                stderr=log, start_new_session=True))
            deadline = time.monotonic() + 5
            while True:
                try:
                    with socket.create_connection(('127.0.0.1', port), timeout=.1):
                        break
                except OSError:
                    assert processes[-1].poll() is None and time.monotonic() < deadline, 'private sshd did not start'
                    time.sleep(.02)
            # The window runs here with the desktop; the project's terminals
            # run on the SSH host, whose sessions have no desktop.
            remote_app = tmp / 'remote-starflux'
            remote_app.write_text('#!/bin/sh\nexec ' + shlex.join(
                ['env', *[k + '=' + env[k] for k in ('XDG_RUNTIME_DIR', 'XDG_DATA_HOME', 'XDG_CONFIG_HOME',
                                                    'SHELL', 'STAR_TERMINAL_RENDERER', 'PATH')],
                 str(app)]) + ' "$@"\n')
            remote_app.chmod(0o700)
            (tmp / 'ssh_config').write_text(
                f'Host proof\n HostName 127.0.0.1\n Port {port}\n User {getpass.getuser()}\n'
                f' IdentityFile {tmp}/client\n IdentitiesOnly yes\n BatchMode yes\n'
                f' StrictHostKeyChecking yes\n UserKnownHostsFile {tmp}/known_hosts\n')
            ssh_options = ['--ssh', 'proof', '--ssh-config', str(tmp / 'ssh_config'),
                           '--remote-executable', str(remote_app)]
        (state / (name + '.json')).write_text(json.dumps(project))
        identity = 'v-paste-files-proof'
        tty_bytes = bytearray()

        def snapshot():
            try:
                return json.loads((state / (identity + '.state.json')).read_text())
            except (ValueError, OSError):
                return {}

        def received():
            path = tmp / 'input'
            return path.read_bytes() if path.exists() else b''

        def wait(predicate, label, timeout=15):
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                value = predicate()
                if value:
                    return value
                time.sleep(.025)
            raise AssertionError(label + '\npane received: ' + repr(received())
                                 + '\nstatus: ' + repr(snapshot().get('status')))

        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 24, 80, 0, 0))
        log = (report / 'frontend.log').open('w')
        logs.append(log)
        frontend = subprocess.Popen([str(app), '--cells', '--workspace', name, '--frontend', identity, *ssh_options],
                                    stdin=slave, stdout=slave, stderr=log, env=env, start_new_session=True)
        processes.append(frontend)
        os.close(slave)

        def read():
            try:
                while chunk := os.read(master, 65536):
                    tty_bytes.extend(chunk)
            except OSError:
                pass
        threading.Thread(target=read, daemon=True).start()
        wait(lambda: snapshot().get('presentation') == 'cells' and b'PASTE_READY' in tty_bytes,
             'cells frontend did not show the pane', timeout=30)
        wait(lambda: (snapshot().get('panes') or [{}])[0].get('pid'), 'pane pid was not reported')

        def paste(text):
            before = len(received())
            os.write(master, b'\x1b[200~' + text.encode() + b'\x1b[201~')
            data = wait(lambda: b'\x1b[201~' in received()[before:] and received()[before:],
                        'the paste did not reach the pane', timeout=60)
            return data.split(b'\x1b[200~', 1)[1].split(b'\x1b[201~', 1)[0].decode()

        # Two files, one over a megabyte so it crosses in several notices,
        # pasted as a terminal pastes a dropped or copied selection.
        files = tmp / 'presenting computer'
        files.mkdir()
        report_file = files / 'report one.pdf'
        report_file.write_bytes(secrets.token_bytes(3 * 1024 * 1024 + 17))
        notes = files / 'notes.md'
        notes.write_bytes(b'# notes\n')
        text = shlex.join([str(report_file), str(notes)])
        pasted = paste(text)
        paths = shlex.split(pasted)
        if args.ssh:
            # The host cannot read the presenting computer's paths: the files
            # themselves are staged there and their new paths pasted.
            assert len(paths) == 2, pasted
            assert paths != [str(report_file), str(notes)], 'the presenting paths were pasted: ' + pasted
            assert [Path(p).name for p in paths] == ['report one.pdf', 'notes.md'], pasted
            assert Path(paths[0]).read_bytes() == report_file.read_bytes(), 'staged file differs'
            assert Path(paths[1]).read_bytes() == notes.read_bytes(), 'staged file differs'
            print('files delivered', *paths, flush=True)
        else:
            # A local window's paths are the host's own: the paste is unchanged.
            assert pasted == text, pasted
            print('local paste unchanged', flush=True)

        # Text that does not name local files is pasted as it was.
        for plain in ('hello world', '/no/such/file.pdf', str(files)):
            assert paste(plain) == plain, plain
        print('text pastes unchanged', flush=True)
    finally:
        if 'state' in dir():
            (state / 'v-paste-files-proof.close').touch()
        for process in reversed(processes):
            try:
                os.killpg(process.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                process.wait(timeout=8)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
        # Terminal owners started for this private runtime end with it.
        for proc in Path('/proc').iterdir():
            if proc.name.isdigit():
                try:
                    if ('XDG_DATA_HOME=' + str(tmp / 'data')).encode() in (proc / 'environ').read_bytes().split(b'\0'):
                        os.kill(int(proc.name), signal.SIGTERM)
                except (OSError, ProcessLookupError):
                    pass
        for log in logs:
            log.close()
