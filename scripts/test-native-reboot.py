#!/usr/bin/env python3
"""Open a private project in two views after a simulated boot change."""
import json
import os
from pathlib import Path
import subprocess
import time
import uuid

from proof_directory import ProofDirectory

app = Path(os.environ.get('STARFLUX_TEST_APP', Path(__file__).resolve().parent / 'run-local.sh'))
boot = Path('/proc/sys/kernel/random/boot_id').read_text().strip()


def uid():
    return str(uuid.uuid4())


def save(path, value):
    path.write_text(json.dumps(value))
    path.chmod(0o600)


def check(restore_agents):
    with ProofDirectory(prefix='sf-reboot-') as temp:
        tmp = Path(temp)
        runtime = tmp / 'runtime'
        data = tmp / 'data/starflux'
        projects = data / 'projects'
        native = data / 'native-sources'
        slots = native / 'panes/reboot'
        notes = native / 'shutdown'
        settings = tmp / 'config/starflux'
        for folder in (runtime, data, projects, native, native / 'launches',
                       native / 'panes', slots, notes, settings):
            folder.mkdir(mode=0o700, parents=True)
        save(settings / 'config.json', dict(restore_agents=restore_agents, restore_agents_delay_ms=0))
        shell = tmp / 'shell'
        shell.write_text("""#!/bin/sh
echo "$STARFLUX_PANE $1" >> "$REBOOT_LOG"
while IFS= read -r line; do echo "received:$line"; done
""")
        shell.chmod(0o700)
        log = tmp / 'starts'
        env = dict(os.environ, XDG_RUNTIME_DIR=str(runtime), XDG_DATA_HOME=str(data.parent),
                   XDG_CONFIG_HOME=str(settings.parent), SHELL=str(shell), REBOOT_LOG=str(log),
                   STARFLUX_SNAPSHOT_SERVICE='off', STAR_TERMINAL_RENDERER='native')
        project = tmp / 'project'
        if not restore_agents:
            project.mkdir()
        save(projects / 'reboot.json', dict(workspace='reboot', directory=str(project),
                                            executable=str(app), project_host=True))
        # Simulate a reused PID. No signal may go to the process at that PID.
        ticks = int(Path('/proc/self/stat').read_text().rsplit(')', 1)[1].split()[19])
        owner = dict(instance=uid(), boot=uid(), pid=os.getpid(), start_ticks=ticks)
        model = projects / 'reboot.model.json'
        sources, epochs = {}, {}
        for pane in range(4):
            source = dict(id=uid(), epoch=uid(), boot=owner['boot'], pid=os.getpid(), start_ticks=ticks)
            epochs[str(pane)] = uid()
            binding = dict(version=1, project='reboot', pane=pane, terminal_epoch=epochs[str(pane)],
                           owner=owner, source_id=source['id'], source_epoch=source['epoch'],
                           launch_digest='a' * 64, source=source if pane != 3 else None)
            sources[str(pane)] = dict(namespace=str(data), binding=binding)
            save(slots / f'p{pane}.json', binding)
            if pane in (1, 2):
                save(notes / (source['id'] + '.json'),
                     dict(version=1, boot=owner['boot'], at=1, agent='fake', pid=os.getpid(),
                          start_ticks=ticks, source_epoch=source['epoch'] if pane == 1 else uid(),
                          resume=dict(argv=[str(shell), 'resume'])))
        save(model, dict(terminal_first=True, space='terminals', terminals=[0, 1, 2, 3],
                         terminal_labels={'0': 'keep'}, terminal_epochs=epochs,
                         terminal_commands={'0': str(shell) + ' never-replay'}, native_sources=sources))

        def view():
            return subprocess.Popen([app, '--serve-view', 'reboot', 'v-' + uuid.uuid4().hex[:24]],
                                    env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)

        views = [view(), view()]

        def wait(condition):
            end = time.monotonic() + 15
            while not condition():
                assert all(v.poll() is None for v in views), 'controller exited'
                assert time.monotonic() < end, (model.read_text(), log.read_text() if log.exists() else '')
                time.sleep(.05)

        # No pending launch should be published before a late mount is ready.
        if restore_agents:
            wait(lambda: any('Source directory is unavailable' in f.read_text()
                             for f in (runtime / 'starflux').glob('*.state.json')))
            assert json.loads(model.read_text())['terminal_epochs'] == epochs
            project.mkdir()
        wait(lambda: log.exists() and len(log.read_text().splitlines()) >= 4)
        wait(lambda: all(p['binding']['source'] and p['binding']['owner']['boot'] == boot
                         for p in json.loads(model.read_text())['native_sources'].values()))
        ready = json.loads(model.read_text())
        assert ready['terminal_labels'] == {'0': 'keep'} and ready['terminals'] == [0, 1, 2, 3]
        assert all(ready['terminal_epochs'][k] != old for k, old in epochs.items())
        assert not ready['terminal_commands']
        views.append(view())

        def attached():
            snapshots = list((runtime / 'starflux').glob('*.state.json'))
            return len(snapshots) == len(views) and all(
                {str(p['pane']): p['epoch'] for p in json.loads(f.read_text())['snapshot_coverage']}
                == ready['terminal_epochs'] for f in snapshots)

        wait(attached)

        def api(method, **params):
            request = dict(version=1, id=1, method=method, params=params)
            if method == 'panes.send':
                request['operation_id'] = uid()
            reply = json.loads(subprocess.check_output([app, '--api', json.dumps(request)], env=env))
            assert reply['ok'], reply
            return reply['result']

        for pane in range(1, 5):
            address = dict(project='reboot', pane=pane)
            result = api('panes.get', **address)
            assert result['capabilities']['input'] and result['epoch'] == ready['terminal_epochs'][str(pane - 1)]
            api('panes.send', target=result['target'], text='ping', submit=True)
            wait(lambda: 'received:ping' in api('panes.capture', **address)['text'])
        assert json.loads(model.read_text())['native_sources'] == ready['native_sources']
        assert sorted(log.read_text().splitlines()) == [
            '1 -l', '2 resume' if restore_agents else '2 -l', '3 -l', '4 -l']


check(True)
check(False)
print('PASS: native reboot recovery, delayed mount, agent policy, concurrent views, reattach')
