#!/usr/bin/env python3
"""Validate an installed embedded profile with disposable credentials and a PTY."""
import argparse
from contextlib import contextmanager
import errno
import hashlib
import json
import os
from pathlib import Path
import pty
import secrets
import select
import signal
import stat
import subprocess
import tempfile
import termios
import time

from marmish_native_quickstart_check import DIALOG, reports

PROMPT = b'Embedded keyring passphrase: '
CONFIRM = b'Confirm embedded keyring passphrase: '
LIMIT = 65536


def require(passed):
    if not passed:
        raise RuntimeError('runtime_check_failed')


def command(env, argv, timeout=20):
    return subprocess.run(argv, env=env, stdin=subprocess.DEVNULL,
                          capture_output=True, start_new_session=True, timeout=timeout)


def failed(result, error):
    require(result.returncode != 0 and error in result.stderr
            and PROMPT not in result.stdout + result.stderr)


class TerminalChild:
    def __init__(self, pid, master):
        self.pid = pid
        self.master = master
        self.output = bytearray()
        self.baseline = termios.tcgetattr(master)
        self.status = None

    def poll(self):
        if self.status is None:
            pid, status = os.waitpid(self.pid, os.WNOHANG)
            if pid:
                self.status = os.waitstatus_to_exitcode(status)
        return self.status

    def read(self):
        if select.select([self.master], [], [], 0.05)[0]:
            try:
                self.output.extend(os.read(self.master, 4096))
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
            require(len(self.output) <= LIMIT)

    def wait_for(self, token):
        deadline = time.monotonic() + 15
        while token not in self.output:
            require(self.poll() is None and time.monotonic() < deadline)
            self.read()

    def hidden_reply(self, prompt, reply):
        self.wait_for(prompt)
        require(not termios.tcgetattr(self.master)[3] & termios.ECHO)
        os.write(self.master, reply + b'\n')

    def finish(self, *, timeout=35):
        deadline = time.monotonic() + timeout
        while self.poll() is None:
            require(time.monotonic() < deadline)
            self.read()
        # The child is reaped. Drain bytes already written to its terminal.
        while select.select([self.master], [], [], 0)[0]:
            previous = len(self.output)
            self.read()
            if previous == len(self.output):
                break
        require(termios.tcgetattr(self.master) == self.baseline)
        return self.status, bytes(self.output)


@contextmanager
def terminal(argv, env):
    # Pause the child before exec until the parent has captured the original modes.
    read_gate, write_gate = os.pipe()
    try:
        pid, master = pty.fork()
    except OSError:
        os.close(read_gate)
        os.close(write_gate)
        raise
    if pid == 0:
        os.close(write_gate)
        try:
            if os.read(read_gate, 1) == b'x':
                os.execve(argv[0], argv, env)
        finally:
            os._exit(125)
    os.close(read_gate)
    child = None
    try:
        child = TerminalChild(pid, master)
        os.write(write_gate, b'x')
        yield child
    finally:
        os.close(write_gate)
        if child is None or child.poll() is None:
            try:
                os.killpg(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)
        os.close(master)


def setup_choices(child, relay):
    for index, (prompt, answer) in enumerate(DIALOG):
        child.wait_for(prompt)
        os.write(child.master, relay.encode() + b'\n' if index == 1 else answer)


def initialize(env, argv, relay, password):
    with terminal(argv, env) as child:
        setup_choices(child, relay)
        child.hidden_reply(PROMPT, password)
        child.hidden_reply(CONFIRM, password)
        code, output = child.finish()
    require(code == 0 and password not in output)
    setup = next(result for result in reports(output) if 'identity_created' in result)
    require(setup['identity_created'] and setup['owner_opened'] and setup['backend'] == 'embedded')
    return setup['npub']


def snapshot(profile):
    result = {}
    for path in profile.rglob('*'):
        mode = path.lstat().st_mode
        require(stat.S_ISDIR(mode) or stat.S_ISREG(mode))
        digest = hashlib.sha256(path.read_bytes()).digest() if stat.S_ISREG(mode) else None
        result[path.relative_to(profile)] = (mode, digest)
    return result


def prompt_interruption(env, daemon, password, kind):
    with terminal(daemon, env) as child:
        child.wait_for(PROMPT)
        require(not termios.tcgetattr(child.master)[3] & termios.ECHO)
        os.write(child.master, password)
        if kind == 'ctrl_c':
            os.write(child.master, b'\x03')
        elif kind == 'ctrl_z':
            os.write(child.master, b'\x1a')
        else:
            os.kill(child.pid, signal.SIGHUP)
        code, output = child.finish(timeout=6)
        require(code != 0 and b'embedded_prompt_interrupted' in output and password not in output)


def run(options, root, result):
    env = dict(PATH='/usr/bin:/bin', LC_ALL='C', HOME=str(Path.home()), TMPDIR=str(root))
    state = root / 'state'
    profile = state / 'default'
    cli = [str(options.bin_dir / 'marmish'), '--state-dir', str(state)]
    daemon = [str(options.bin_dir / 'marmishd'), '--state-dir', str(state)]
    foreground = [*daemon, '--foreground']
    password = secrets.token_hex(32).encode()
    wrong = secrets.token_hex(32).encode()

    result['stage'] = 'setup'
    npub = initialize(env, [*cli, 'setup', '--interactive', '--key-storage', 'embedded'],
                      options.relay, password)
    before = snapshot(profile)
    require(Path('keyring.oo7') in before)
    repeat = command(env, [*cli, 'setup', '--no-grants'])
    require(repeat.returncode == 0 and PROMPT not in repeat.stdout + repeat.stderr)
    report = json.loads(repeat.stdout)
    require(report['npub'] == npub and not report['owner_opened'] and not report['config_changed'])
    require(snapshot(profile) == before)

    if options.old_bin_dir:
        result['stage'] = 'legacy'
        old = options.old_bin_dir
        old_cli = [str(old / 'marmish')]
        old_daemon = [str(old / 'marmishd')]
        for executable in (old_cli, old_daemon):
            identity = command(env, [*executable, 'release-info'])
            require(identity.returncode == 0 and
                    json.loads(identity.stdout)['commit'] == '77634dfbed8d9ebdb93e58a7c4aa0a246146d103')
        for executable, args in ((old_cli, ['setup', '--no-grants']),
                                 (old_cli, ['init']), (old_daemon, ['--foreground'])):
            failed(command(env, [*executable, '--state-dir', str(state), *args]), b'invalid_manifest')
            require(snapshot(profile) == before)
        result['legacy_profile_untouched'] = True

    result['stage'] = 'named_profile'
    named = initialize(env, [*cli, '-i', 'other', 'setup', '--interactive',
                       '--key-storage', 'embedded'], options.relay, wrong)
    require(named != npub and snapshot(profile) == before)
    require((state / 'other' / 'keyring.oo7').is_file())
    result['independent_named_profile'] = True

    result['stage'] = 'prompt_interruptions'
    for kind in ('ctrl_c', 'ctrl_z', 'sighup'):
        prompt_interruption(env, foreground, password, kind)
    require(snapshot(profile) == before)
    result['terminal_restored_after_interruptions'] = True

    result['stage'] = 'prompt_confirmation'
    with terminal([*cli, '-i', 'mismatch', 'setup', '--interactive',
                   '--key-storage', 'embedded'], env) as child:
        setup_choices(child, options.relay)
        child.hidden_reply(PROMPT, password)
        child.hidden_reply(CONFIRM, wrong)
        code, output = child.finish()
        require(code != 0 and b'embedded_passphrase_mismatch' in output)
        require(password not in output and wrong not in output)
    require(not (state / 'mismatch' / 'keyring.oo7').exists())
    result['terminal_restored_after_mismatch'] = True

    result['stage'] = 'wrong_passphrase'
    with terminal(foreground, env) as child:
        child.hidden_reply(PROMPT, wrong)
        code, output = child.finish()
        require(code != 0 and b'embedded_unlock_failed' in output and wrong not in output)
    require(snapshot(profile) == before)
    result['wrong_passphrase_profile_untouched'] = True

    result['stage'] = 'no_prompt'
    failed(command(env, foreground), b'embedded_tty_required')
    failed(command(env, daemon), b'embedded_foreground_required')
    failed(command(env, [*cli, 'commands']), b'embedded_foreground_required')
    result['detached_and_autostart_refused'] = True

    result['stage'] = 'foreground'
    with terminal(foreground, env) as child:
        child.wait_for(PROMPT)
        result['stage'] = 'competing_lease'
        failed(command(env, foreground), b'profile_in_use')
        result['competing_lease_refused'] = True
        result['stage'] = 'foreground_activate'
        child.hidden_reply(PROMPT, password)
        deadline = time.monotonic() + 35
        while True:
            require(child.poll() is None and time.monotonic() < deadline)
            status = command(env, [*cli, '--no-autostart', 'status'], timeout=4)
            if status.returncode == 0 and json.loads(status.stdout)['result']['state'] == 'active':
                break
            child.read()
        result['stage'] = 'foreground_reuse'
        commands = command(env, [*cli, '--no-autostart', 'commands'])
        require(commands.returncode == 0 and PROMPT not in commands.stdout + commands.stderr)
        result['stage'] = 'foreground_shutdown'
        os.kill(child.pid, signal.SIGTERM)
        code, output = child.finish()
        require(code == 0 and password not in output)
        stopped = reports(output)[-1]
        require(all(stopped.get(key) for key in ('engine_stop_complete',
                    'mdk_stop_complete', 'runtime_cleanup_complete')))
        require(stopped.get('stream_stop_complete', True))
    result['foreground_reused_and_stopped'] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bin-dir', required=True, type=Path)
    parser.add_argument('--old-bin-dir', type=Path)
    parser.add_argument('--relay', required=True)
    parser.add_argument('--report', type=Path)
    options = parser.parse_args()
    options.bin_dir = options.bin_dir.resolve()
    if options.old_bin_dir:
        options.old_bin_dir = options.old_bin_dir.resolve()
    result = {'schema': 1, 'kind': 'embedded_runtime_pty', 'ok': False}
    try:
        with tempfile.TemporaryDirectory(prefix='mm-embedded-') as work:
            run(options, Path(work), result)
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError, StopIteration, IndexError):
        # Terminal bytes, environment, paths, and command errors are fixture-private.
        pass
    else:
        result['ok'] = True
        del result['stage']
    encoded = json.dumps(result, indent=2) + '\n'
    if options.report:
        options.report.write_text(encoded)
    else:
        print(encoded, end='')
    return 0 if result['ok'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
