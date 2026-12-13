#!/usr/bin/env python3
"""Offline uninstall qualification using the pinned bootstrap and its native assets."""
import argparse
from contextlib import contextmanager, nullcontext
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import pwd
import re
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import time


def staged_inputs():
    stage = Path(__file__).resolve().parent
    pins = stage / 'input-pins.json'
    if not pins.is_file() or pins.stat().st_size > 8192:
        raise RuntimeError('invalid_stage')
    values = json.loads(pins.read_bytes())
    if not isinstance(values, dict) or not 5 <= len(values) <= 32:
        raise RuntimeError('invalid_stage')
    for relative, expected in values.items():
        path = stage / relative
        if (path.resolve() != path or not path.is_relative_to(stage)
                or not path.is_file() or not isinstance(expected, str)
                or re.fullmatch('[0-9a-f]{64}', expected) is None
                or file_digest(path) != expected):
            raise RuntimeError('invalid_stage')
    for module in ('marmish_native_uninstall_check.py', 'marmish_native_keychain_check.py',
                   'marmish_native_quickstart_check.py', 'marmish_embedded_runtime_check.py'):
        if module not in values:
            raise RuntimeError('invalid_stage')
    return pins


def file_digest(path):
    digest = hashlib.sha256()
    with path.open('rb') as source:
        for block in iter(lambda: source.read(1024 * 1024), b''):
            digest.update(block)
    return digest.hexdigest()


if __name__ == '__main__' and sys.flags.isolated:
    staged_inputs()
    # Python -I excludes the tool directory. Add only the verified stage.
    sys.path.insert(0, str(Path(__file__).resolve().parent))

from marmish_embedded_runtime_check import terminal
import marmish_native_keychain_check as custody
from marmish_native_quickstart_check import interactive, reports

CONFIRM = b'[y/N]: '
ERASE = b'Erase the keys, configuration and local history for '


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def snapshot(root):
    """Capture directory membership, launcher targets, file identity and small-file bytes."""
    entries = {}
    for path in sorted(root.rglob('*')):
        metadata = path.lstat()
        if stat.S_ISLNK(metadata.st_mode):
            contents = os.readlink(path)
        elif stat.S_ISREG(metadata.st_mode) and metadata.st_size <= 1024 * 1024:
            contents = hashlib.sha256(path.read_bytes()).digest()
        else:
            contents = None
        entries[path.relative_to(root)] = (
            metadata.st_mode, metadata.st_ino, metadata.st_size,
            metadata.st_mtime_ns, metadata.st_ctime_ns, contents)
    return entries


def report(result, operation, *, active):
    require(result.returncode == 0, f'{operation}_failed')
    value = json.loads(result.stdout)
    require(value['operation'] == operation and value['active'] == active,
            f'{operation}_report')
    return value


def confirm(env, argv, reply, *, erase=None, redirected=None):
    if redirected is not None:
        # A controlling terminal still exists, but none of the standard
        # descriptors are terminals. Only a real /dev/tty dialogue can proceed.
        argv = ['/bin/sh', '-c', 'exec "$@" </dev/null >"$0" 2>&1',
                str(redirected), *argv]
    with terminal(argv, env) as child:
        child.wait_for(CONFIRM)
        os.write(child.master, reply)
        if erase is not None:
            child.wait_for(ERASE)
            os.write(child.master, erase)
        return child.finish()


@contextmanager
def cleanup_signals():
    """Turn TERM/INT into a finite failure, then allow owned cleanup to finish."""
    state = {'interrupted': False, 'cleaning': False}

    def interrupted(_number, _frame):
        if not state['interrupted']:
            state['interrupted'] = True
            if not state['cleaning']:
                raise RuntimeError('interrupted')

    handlers = [(number, signal.signal(number, interrupted))
                for number in (signal.SIGINT, signal.SIGTERM)]
    try:
        yield state
    finally:
        for number, handler in handlers:
            signal.signal(number, handler)


@contextmanager
def cleanup_context(signals):
    previous = signals['cleaning']
    signals['cleaning'] = True
    try:
        yield
    finally:
        signals['cleaning'] = previous


def command(env, argv, timeout=20, *, data=None):
    child = subprocess.Popen(argv, env=env, stdin=subprocess.PIPE if data is not None
                             else subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, start_new_session=True)
    try:
        output, errors = child.communicate(input=data, timeout=timeout)
        return subprocess.CompletedProcess(argv, child.returncode, output, errors)
    finally:
        try:
            custody.stop(child)
        finally:
            for stream in (child.stdin, child.stdout, child.stderr):
                if stream is not None:
                    stream.close()


def runtime_path(temporary):
    # Matches the native identity runtime guard, independently of the chosen profile.
    runtime = temporary / f"mr2-{os.geteuid()}-{'0' * 32}"
    require(len(os.fsencode(runtime)) + 10 < 104, 'fixture_runtime_path_too_long')


def installed_payload(env, prefix, bins, assets, source):
    cli = str(bins / 'marmish')
    pair = ['--prefix', str(prefix), '--bin-dir', str(bins)]
    install = report(command(env, [cli, 'install-status', *pair]), 'status', active=True)
    result = command(env, [cli, 'release-info'])
    require(result.returncode == 0, 'release_info_failed')
    build = json.loads(result.stdout)
    require(re.fullmatch(r'0\.[23]\.[0-9]+(?:-rc\.[0-9]+)?', build['version']) is not None
            and build['target'] in ('x86_64-unknown-linux-gnu', 'aarch64-unknown-linux-gnu',
                                    'x86_64-unknown-linux-musl', 'aarch64-unknown-linux-musl',
                                    'aarch64-apple-darwin')
            and build['commit'] == source
            and (install['version'], install['target']) == (build['version'], build['target']),
            'candidate_source_or_target_mismatch')
    label = f"{build['version']}-{build['target']}"
    manifest = assets / f'marmish-{label}.manifest'
    require(manifest.stat().st_size <= 4096, 'candidate_manifest_invalid')
    lines = manifest.read_text(encoding='ascii').splitlines()
    require(lines[:4] == ['marmish-manifest 1', 'version ' + build['version'],
                          'target ' + build['target'], 'commit ' + source],
            'candidate_manifest_invalid')
    current = prefix / 'versions' / label
    helper = current / 'marmish'
    require(prefix.joinpath('current').resolve(strict=True) == current
            and helper.is_file() and not helper.is_symlink() and
            [line.split()[1] for line in lines if line.startswith('file ') and
             line.endswith(' marmish')] == [file_digest(helper)],
            'candidate_retained_payload')
    return install, current


def fixture_environment(home, temporary):
    account = pwd.getpwuid(os.geteuid())
    env = {'HOME': str(home), 'USER': account.pw_name, 'LOGNAME': account.pw_name,
           'PATH': '/usr/bin:/bin:/usr/sbin', 'LC_ALL': 'C', 'TMPDIR': str(temporary)}
    if platform.system() == 'Darwin':
        profiles = home / 'Library/Application Support/Marmish/v2'
    else:
        xdg = home / 'xdg-data'
        env['XDG_DATA_HOME'] = str(xdg)
        profiles = xdg / 'marmish/v2'
    return env, profiles


def qualify(home, temporary, bootstrap, assets, previous_cli, source, *, static=False):
    env, profiles = fixture_environment(home, temporary)
    prefix = home / '.local/share/marmish-native'
    bins = home / '.local/bin'
    runtime_path(temporary)
    install_argv = [str(bootstrap), '--asset-dir', str(assets)]
    if static:
        install_argv.append('--static')
    output = interactive([*install_argv, '--quickstart', '--key-storage', 'file'], env)
    setups = [value for value in reports(output) if 'identity_created' in value]
    require(len(setups) == 1 and setups[0]['identity_created']
            and setups[0]['backend'] == 'file', 'initial_setup')
    profile_before = snapshot(profiles)
    require(Path('default/config.json') in profile_before
            and Path('default/profile.json') in profile_before, 'profile_files')
    cli = str(bins / 'marmish')
    uninstall = [cli, 'uninstall']
    pair = ['--prefix', str(prefix), '--bin-dir', str(bins)]
    status, current = installed_payload(env, prefix, bins, assets, source)
    require(not static or status['target'].endswith('-musl'), 'static_target_mismatch')
    helper = str(current / 'marmish')
    before = snapshot(home)

    code, output = confirm(env, uninstall, b'\n', redirected=temporary / 'stdio')
    require(code == 0 and str(prefix).encode() in output and str(bins).encode() in output,
            'bare_no_default_confirmation')
    require(snapshot(home) == before, 'bare_no_default_mutated')

    code, output = confirm(env, [*uninstall, '--prefix', str(prefix)], b'\n')
    require(code == 0 and str(bins).encode() in output, 'mixed_default_bin')
    code, output = confirm(env, [*uninstall, '--bin-dir', str(bins)], b'n\n')
    require(code == 0 and str(prefix).encode() in output, 'mixed_default_prefix')
    code, output = confirm(env, [*uninstall, '--bin-dir', str(home / 'escape\x1b')],
                           b'y extra\n')
    require(code == 0 and b'\x1b' not in output and b'escape' in output,
            'escaped_prompt_and_nonaffirmative_input')
    require(snapshot(home) == before, 'mixed_confirmation_mutated')

    code, _ = confirm(env, uninstall, b'\x04')  # Canonical terminal EOF.
    require(code != 0, 'eof_accepted')
    code, _ = confirm(env, uninstall, b'\x03')  # Terminal-generated SIGINT.
    require(code != 0, 'interrupt_accepted')
    detached = command(env, uninstall)
    require(detached.returncode != 0 and CONFIRM not in detached.stdout + detached.stderr
            and b'marmish uninstall --yes' in detached.stderr, 'no_terminal_accepted')
    require(snapshot(home) == before, 'refusal_mutated')

    # Declining must precede any attempt to read or recover installer metadata.
    transaction = prefix / '.transaction.json'
    require(not transaction.exists(), 'transaction_remaining')
    transaction.write_text('invalid transaction fixture')
    transaction.chmod(0o600)
    recovery_before = snapshot(home)
    code, _ = confirm(env, uninstall, b'\n')
    require(code == 0 and snapshot(home) == recovery_before, 'decline_attempted_recovery')
    transaction.unlink()

    def deactivated():
        require(not any(os.path.lexists(bins / name) for name in ('marmish', 'marmishd'))
                and not os.path.lexists(prefix / 'current'), 'launchers_remaining')
        require(current.joinpath('marmish').is_file() and current.joinpath('marmishd').is_file()
                and snapshot(profiles) == profile_before, 'preserved_state')

    daemon = bins / 'marmishd'
    daemon_target = os.readlink(daemon)
    daemon.unlink()
    daemon.symlink_to(temporary / 'unrelated')
    foreign_before = snapshot(home)
    result = command(env, [*uninstall, '--yes'])
    require(result.returncode != 0 and b'unrelated_launcher' in result.stderr,
            'foreign_launcher_accepted')
    require(snapshot(home) == foreign_before, 'foreign_launcher_mutated')
    daemon.unlink()
    daemon.symlink_to(daemon_target)

    code, _ = confirm(env, uninstall, b'yes\n', erase=b'\x04')
    require(code != 0, 'second_eof_accepted')
    require(os.path.lexists(daemon) and snapshot(profiles) == profile_before,
            'second_eof_mutated')
    code, _ = confirm(env, uninstall, b'yes\n', erase=b'\x03')
    require(code != 0 and os.path.lexists(daemon)
            and snapshot(profiles) == profile_before, 'second_interrupt_mutated')
    code, _ = confirm(env, uninstall, b'YeS\n', erase=b'\n')
    require(code == 0, 'interactive_yes_failed')
    deactivated()

    installed = command(env, ['/bin/sh', *install_argv], timeout=120)
    require(installed.returncode == 0, 'reinstall_failed')
    require(snapshot(profiles) == profile_before, 'reinstall_profile_mutated')
    repeated = command(env, [cli, '--key-storage', 'file', 'setup', '--no-grants'], timeout=45)
    require(repeated.returncode == 0, 'profile_reuse_failed')
    reused = json.loads(repeated.stdout)
    require(reused['npub'] == setups[0]['npub'] and not reused['identity_created']
            and not reused['config_changed'], 'profile_identity_changed')
    # Even read-only profile setup may touch its lease. Establish a fresh baseline.
    profile_before = snapshot(profiles)

    bypass = command(env, [*uninstall, '--yes'])
    result = report(bypass, 'uninstall', active=False)
    require(result['generation'] > status['generation']
            and CONFIRM not in bypass.stderr, 'noninteractive_bypass')
    deactivated()

    report(command(env, [helper, 'install', '--select', status['version'], *pair]),
           'select', active=True)
    code, _ = confirm(env, [*uninstall, '--prefix', str(prefix)], b'Y\n', erase=b'n\n')
    require(code == 0, 'mixed_yes_failed')
    deactivated()

    report(command(env, [helper, 'install', '--select', status['version'], *pair]),
           'select', active=True)
    explicit = command(env, [*uninstall, *pair])
    report(explicit, 'uninstall', active=False)
    require(CONFIRM not in explicit.stderr, 'explicit_paths_prompted')
    deactivated()

    absent = home / 'absent'
    absent_env = {**env, 'HOME': str(absent)}
    absent.mkdir(mode=0o700)
    before = snapshot(home)
    missing = report(command(absent_env, [helper, 'uninstall', '--yes']),
                     'uninstall', active=False)
    require(missing['generation'] == 0 and snapshot(home) == before,
            'missing_install_mutated')


    report(command(env, [helper, 'install', '--select', status['version'], *pair]),
           'select', active=True)
    named = [cli, '-i', 'other']
    profile = profiles / 'other'
    setup = command(env, [*named, '--key-storage', 'file', 'setup', '--no-grants'], timeout=45)
    require(setup.returncode == 0, 'named_setup')
    original_npub = json.loads(setup.stdout)['npub']
    sibling = snapshot(profiles / 'default')
    owner = profile / 'owner.lock'
    owner_inode = owner.stat().st_ino
    with owner.open('rb') as held:
        fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
        code, output = confirm(env, [*named, 'uninstall'], b'y\n', erase=b'y\n')
        require(code != 0 and b'profile_in_use' in output and os.path.lexists(daemon),
                'active_profile_removed')
    foreign = profile / 'unrelated'
    foreign.write_text('unrecognized file')
    foreign.chmod(0o600)
    code, output = confirm(env, [*named, 'uninstall'], b'y\n', erase=b'y\n')
    require(code != 0 and b'unexpected_profile_file' in output
            and foreign.is_file() and os.path.lexists(daemon), 'unknown_profile_entry_removed')
    foreign.unlink()
    link = profile / 'daemon.log'
    link.symlink_to(profiles / 'default/config.json')
    code, _ = confirm(env, [*named, 'uninstall'], b'y\n', erase=b'y\n')
    require(code != 0 and link.is_symlink() and os.path.lexists(daemon),
            'unsafe_profile_entry_removed')
    link.unlink()
    code, output = confirm(env, [*named, 'uninstall'], b'y\n', erase=b'y\n')
    require(code == 0 and str(profile).encode() in output and
            sorted(path.name for path in profile.iterdir()) == ['owner.lock']
            and owner.stat().st_ino == owner_inode and not os.path.lexists(daemon)
            and snapshot(profiles / 'default') == sibling, 'named_purge')
    report(command(env, [helper, 'install', '--select', status['version'], *pair]),
           'select', active=True)
    initialized = command(env, [*named, '--key-storage', 'file', 'setup', '--no-grants'],
                          timeout=45)
    require(initialized.returncode == 0, 'purged_profile_not_reusable')
    identity = json.loads(initialized.stdout)
    require(identity['identity_created'] and identity['npub'] != original_npub,
            'purged_profile_reused_identity')

    # Reproduce the on-disk boundary after the durable record was written
    # and a file-backed key was unlinked, using only this disposable profile.
    manifest = profile / 'profile.json'
    original = json.loads(manifest.read_bytes())
    profile_stat, lock_stat = profile.stat(), owner.stat()
    record = {
        'format': 3, 'original': original,
        'directory': [profile_stat.st_dev, profile_stat.st_ino],
        'lock': [lock_stat.st_dev, lock_stat.st_ino],
        'engine': None, 'provider': None, 'progress': ['pending', 'pending'],
    }
    manifest.write_text(json.dumps(record))
    (profile / 'keys' / ('nostr-' + original['nostr_ref'])).unlink()
    fenced = snapshot(profiles)
    for executable in (cli, previous_cli):
        if executable is None:
            continue
        probe = command(env, [executable, '-i', 'other', '--key-storage', 'file',
                              'setup', '--no-grants'], timeout=45)
        require(probe.returncode != 0 and b'invalid_manifest' in probe.stderr
                and snapshot(profiles) == fenced, 'pending_purge_reopened')
    code, _ = confirm(env, [*named, 'uninstall'], b'y\n', erase=b'y\n')
    require(code == 0 and sorted(path.name for path in profile.iterdir()) == ['owner.lock']
            and owner.stat().st_ino == owner_inode and not os.path.lexists(daemon)
            and snapshot(profiles / 'default') == sibling, 'pending_purge_not_resumed')
    return status['target']


def qualify_secret_service(binary, result, signals):
    with private_root('/tmp', 'mp-', result, signals) as root:
        fixture = custody.LinuxProvider(root, {'PATH': '/usr/bin:/bin:/usr/sbin', 'LC_ALL': 'C'})
        replacement = custody.LinuxProvider(root, {})
        with provider_fixture(fixture, result, signals), provider_fixture(replacement, result, signals):
            env = fixture.start()
            test_env = dict(env, MARMISH_TEST_PURGE_RESTART='1')
            child = subprocess.Popen(
                [str(binary), '--ignored', '--exact',
                 'purge::tests::secret_service_purge_preserves_unrelated_items'],
                env=test_env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL, start_new_session=True)
            try:
                deadline = time.monotonic() + 10
                while not root.joinpath('purge-restart-ready').is_file():
                    require(child.poll() is None and time.monotonic() < deadline,
                            'secret_service_initial_delete')
                    time.sleep(0.025)
                with cleanup_context(signals):
                    fixture.close()
                require(not signals['interrupted'], 'interrupted')
                replacement.environment = env.copy()
                shutil.rmtree(root / 'active-bus')
                require(replacement.bus('active-bus') == env['DBUS_SESSION_BUS_ADDRESS'],
                        'secret_service_restarted_socket')
                replacement.unlock()
                root.joinpath('purge-restart-done').touch()
                require(child.wait(timeout=10) == 0, 'secret_service_restart_recovery')
            finally:
                with cleanup_context(signals):
                    try:
                        custody.stop(child)
                    except Exception:
                        result['cleanup_complete'] = False
                        result['cleanup_failure'] = 'restart_child_cleanup_incomplete'


def qualify_installed_provider(root, fixture, bootstrap, assets, source, *, static=False):
    runtime_path(root)
    env = fixture.start()
    home = Path(env['HOME'])
    prefix = home / '.local/share/marmish-native'
    bins = home / '.local/bin'
    state = root / 'state'
    install_args = ['/bin/sh', str(bootstrap), '--asset-dir', str(assets),
                    '--prefix', str(prefix), '--bin-dir', str(bins)]
    if static:
        install_args.append('--static')
    require(command(env, install_args, timeout=120).returncode == 0, 'provider_install')
    install, current = installed_payload(env, prefix, bins, assets, source)
    require(not static or install['target'].endswith('-musl'), 'static_target_mismatch')
    cli, helper = str(bins / 'marmish'), str(current / 'marmish')
    pair = ['--prefix', str(prefix), '--bin-dir', str(bins)]

    def call(argv, request=None):
        data = json.dumps(request).encode() if request is not None else None
        response = command(env, argv, timeout=45, data=data)
        require(response.returncode == 0, 'provider_command')
        return json.loads(response.stdout)

    def provider_request(action):
        request = {'action': action, 'namespace': 'marmish-v2', 'version': 1}
        response = command(env, [helper, '_vault-helper'], data=json.dumps(request).encode())
        value = json.loads(response.stdout)
        require(value.get('version') == 1 and value.get('ok') == (response.returncode == 0),
                'provider_response')
        return value

    def await_probe(error=None):
        deadline = time.monotonic() + 15
        while True:
            value = provider_request('probe')
            expected = value.get('ok') if error is None else value.get('error') == error
            if expected:
                return
            require(time.monotonic() < deadline, 'provider_probe')
            time.sleep(0.1)

    def items():
        listing = provider_request('list')
        require(listing['ok'], 'provider_list')
        observed = listing['result']['items']
        unique = {(item['reference']['purpose'], item['reference']['id']) for item in observed}
        require(len(unique) == len(observed), 'provider_item_uniqueness')
        return unique

    def args(name):
        return [cli, '--state-dir', str(state), '-i', name]

    def references(manifest):
        return {(purpose, manifest[purpose + '_ref']) for purpose in ('nostr', 'sqlcipher')}

    await_probe()
    require(not items(), 'provider_not_empty')
    manifests = {}
    for name in ('remove', 'sibling'):
        setup = call([*args(name), '--relay', 'wss://relay.invalid/', '--tor', 'off',
                      'setup', '--no-grants'])
        profile = state / name
        manifest = json.loads(profile.joinpath('profile.json').read_bytes())
        require(setup['identity_created'] and setup['backend'] == 'keychain'
                and manifest['backend'] == 'keychain' and not profile.joinpath('keys').exists(),
                'provider_custody')
        require(call([*args(name), 'init'])['identity'] == manifest['public_key'],
                'provider_initial_reload')
        manifests[name] = manifest

    prior_items = references(manifests['remove']) | references(manifests['sibling'])
    require(len(prior_items) == 4 and items() == prior_items
            and manifests['remove']['public_key'] != manifests['sibling']['public_key'],
            'provider_initial_items')
    before = snapshot(state)
    launchers = snapshot(bins)
    selector = os.readlink(prefix / 'current')
    uninstall = [*args('remove'), 'uninstall']
    fixture.lock()
    await_probe('locked_or_denied')
    code, out = confirm(env, uninstall, b'y\n', erase=b'y\n')
    require(code != 0 and b'locked_or_denied' in out and snapshot(state) == before
            and snapshot(bins) == launchers and os.readlink(prefix / 'current') == selector,
            'provider_locked_purge')
    fixture.unlock()
    await_probe()
    require(items() == prior_items, 'provider_locked_items_changed')
    code, _ = confirm(env, uninstall, b'y\n', erase=b'y\n')
    require(code == 0 and all(not os.path.lexists(bins / name) for name in ('marmish', 'marmishd'))
            and not os.path.lexists(prefix / 'current'), 'provider_uninstall')

    sibling_before = {path: value for path, value in before.items() if path.parts[0] == 'sibling'}
    sibling_after = {path: value for path, value in snapshot(state).items()
                     if path.parts[0] == 'sibling'}
    require(items() == references(manifests['sibling'])
            and sorted(path.name for path in (state / 'remove').iterdir()) == ['owner.lock']
            and sibling_after == sibling_before, 'provider_erased_wrong_items')
    call([helper, 'install', '--select', install['version'], *pair])
    require(call([*args('sibling'), 'init'])['identity'] == manifests['sibling']['public_key'],
            'provider_sibling_reload')

    if isinstance(fixture, custody.LinuxProvider):
        check_pending_linux_purge(env, args, helper, state, call, items)


def check_pending_linux_purge(env, args, helper, state, call, items):
    # A missing item with no durable issued delete is never treated as erased.
    label = 'pending'
    profile = state / label
    setup = call([*args(label), '--relay', 'wss://relay.invalid/', '--tor', 'off',
                  'setup', '--no-grants', '--key-storage', 'keychain'])
    require(setup['backend'] == 'keychain', 'pending_provider_custody')
    manifest = profile / 'profile.json'
    original = json.loads(manifest.read_bytes())
    refs = {'nostr': original['nostr_ref'], 'sqlcipher': original['sqlcipher_ref']}
    proof = call([helper, '_vault-purge'], dict(refs, action='preflight'))['proof']
    call([helper, '_vault-purge'], dict(
        refs, action='delete', proof=proof, purpose='nostr',
        allow_absent=False, check_only=False))
    folder, lockfile = profile.stat(), profile.joinpath('owner.lock').stat()
    manifest.write_text(json.dumps({
        'format': 3, 'original': original, 'engine': None, 'provider': proof,
        'directory': [folder.st_dev, folder.st_ino],
        'lock': [lockfile.st_dev, lockfile.st_ino], 'progress': ['pending', 'pending'],
    }))
    remaining = items()
    for _ in range(2):
        code, output = confirm(env, [*args(label), 'uninstall'], b'y\n', erase=b'y\n')
        require(code != 0 and b'missing' in output and Path(args(label)[0]).is_symlink()
                and json.loads(manifest.read_bytes())['progress'] == ['pending', 'pending']
                and items() == remaining, 'provider_missing_promoted')


def failure_category(error):
    if type(error) in (RuntimeError, custody.Refused) and re.fullmatch('[a-z_]{1,90}', str(error)):
        return str(error)
    return 'fixture_error'


@contextmanager
def provider_fixture(fixture, result, signals=None):
    try:
        yield fixture
    finally:
        with cleanup_context(signals if signals is not None else {'cleaning': False}):
            try:
                if isinstance(fixture, custody.MacProvider):
                    fixture.close(missing_ok=True)
                else:
                    fixture.close()
            except Exception:
                result['cleanup_failure'] = 'provider_cleanup_incomplete'
                result['cleanup_complete'] = False


@contextmanager
def private_root(base, prefix, result, signals):
    directory = tempfile.TemporaryDirectory(prefix=prefix, dir=base)
    try:
        yield Path(directory.name)
    finally:
        with cleanup_context(signals):
            try:
                directory.cleanup()
                require(not os.path.lexists(directory.name), 'fixture_root_remaining')
            except Exception:
                result.setdefault('cleanup_failure', 'fixture_root_remaining')
                result['cleanup_complete'] = False


def linux_native(args, result, signals):
    with private_root('/tmp', 'mp-', result, signals) as root:
        fixture = custody.LinuxProvider(root, {'PATH': '/usr/bin:/bin:/usr/sbin',
                                               'LC_ALL': 'C', 'TMPDIR': str(root)})
        with provider_fixture(fixture, result, signals):
            qualify_installed_provider(root, fixture, args.bootstrap, args.assets_dir,
                                       args.source_commit, static=args.static)


def mac_inner(args, result, signals):
    require(sys.flags.isolated and args.pins == staged_inputs()
            and args.bootstrap in args.pins.parent.iterdir()
            and args.assets_dir == args.pins.parent / 'assets', 'invalid_stage')
    account = custody.require_owned_uninstall_account()
    require(1 <= args.deadline_seconds <= 540, 'invalid_deadline')
    def deadline(_number, _frame):
        signals['interrupted'] = True
        if not signals['cleaning']:
            raise RuntimeError('qualification_deadline')
    previous = signal.signal(signal.SIGALRM, deadline)
    signal.alarm(args.deadline_seconds)
    try:
        with private_root(account.pw_dir, '.mu-', result, signals) as root:
            env = {'HOME': account.pw_dir, 'USER': account.pw_name, 'LOGNAME': account.pw_name,
                   'PATH': '/usr/bin:/bin:/usr/sbin', 'LC_ALL': 'C', 'TMPDIR': str(root)}
            fixture = custody.MacProvider(root, env)
            with provider_fixture(fixture, result, signals):
                qualify_installed_provider(root, fixture, args.bootstrap, args.assets_dir,
                                           args.source_commit)
    finally:
        signal.alarm(0)
        signal.signal(signal.SIGALRM, previous)


def file_check(args, result, signals):
    base = '/private/tmp' if platform.system() == 'Darwin' else '/tmp'
    with private_root(base, '.mu-', result, signals) as root:
        home, temporary = root / 'h', root / 't'
        home.mkdir(mode=0o700)
        temporary.mkdir(mode=0o700)
        return qualify(home, temporary, args.bootstrap, args.assets_dir,
                       str(args.previous_cli) if args.previous_cli else None,
                       args.source_commit, static=args.static)


def mac_supervised(args, result, signals):
    with private_root('/private/tmp', '.mu-report-', result, signals) as root:
        path = root / 'result.json'
        code = custody.mac_account(args.bootstrap, args.assets_dir, path,
                                   uninstall_source=args.source_commit)
        received = json.loads(path.read_bytes())
        if received.get('cleanup_complete') is not True:
            result['cleanup_complete'] = False
            result['cleanup_failure'] = 'macos_account_cleanup_incomplete'
        for key in ('owned_account_removed', 'account_inventory_unchanged'):
            result[key] = received.get(key) is True
        if not (code == 0 and received.get('ok') is True and result['cleanup_complete']):
            # The supervisor emits only bounded/static failure and stage labels.
            for key in ('failure', 'failure_stage', 'cleanup_failure', 'cleanup_failure_stage',
                        'account_inventory_failure', 'interrupted_child_stop_failure', 'recovery_account'):
                value = received.get(key)
                if isinstance(value, str) and re.fullmatch('[a-z0-9_]{1,90}', value):
                    result[key] = value
            raise RuntimeError('macos_account_qualification_failed')


def runner_keychain_snapshot():
    environment = {'HOME': pwd.getpwuid(os.geteuid()).pw_dir,
                   'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'LC_ALL': 'C'}
    # Absence of a default keychain is also a state that must stay unchanged.
    return tuple(custody.execute(['/usr/bin/security', operation, '-d', 'user'],
                                environment, success=False)
                 for operation in ('default-keychain', 'list-keychains'))


@contextmanager
def preserve_runner_keychain(result, signals):
    before = runner_keychain_snapshot()
    try:
        yield
    finally:
        with cleanup_context(signals):
            try:
                unchanged = runner_keychain_snapshot() == before
            except Exception:
                unchanged = False
            result['runner_keychain_unchanged'] = unchanged
            if not unchanged:
                result['cleanup_complete'] = False
                result.setdefault('cleanup_failure', 'runner_keychain_changed')


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bootstrap', type=Path)
    parser.add_argument('--assets-dir', type=Path)
    parser.add_argument('--source-commit', help='expected exact source SHA in the package')
    parser.add_argument('--file-only', action='store_true', help='exercise file custody without an OS keychain')
    parser.add_argument('--static', action='store_true', help='select the static Linux package')
    parser.add_argument('--previous-cli', type=Path, help='published predecessor for fencing checks')
    parser.add_argument('--secret-service-vault-test', type=Path,
                        help='Linux cargo test binary for disposable provider restart coverage')
    parser.add_argument('--recover-account', help='remove one abandoned macOS fixture account')
    parser.add_argument('--mac-inner', action='store_true', help=argparse.SUPPRESS)
    parser.add_argument('--pins', type=Path, help=argparse.SUPPRESS)
    parser.add_argument('--report', type=Path, help=argparse.SUPPRESS)
    parser.add_argument('--deadline-seconds', type=int, default=480, help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    system = platform.system()
    if args.recover_account:
        if system != 'Darwin' or any((args.bootstrap, args.assets_dir, args.source_commit,
                args.file_only, args.static, args.previous_cli, args.secret_service_vault_test,
                args.mac_inner, args.pins, args.report)):
            parser.error('--recover-account must be used by itself on macOS')
        try:
            custody.recover_uninstall_account(args.recover_account)
        except Exception:
            print(json.dumps({'kind': 'native_uninstall_recovery', 'ok': False}))
            return 1
        print(json.dumps({'kind': 'native_uninstall_recovery', 'ok': True}))
        return 0
    if (not args.bootstrap or not args.assets_dir
            or not re.fullmatch('[a-f0-9]{40}', args.source_commit or '')):
        parser.error('--bootstrap, --assets-dir and a 40-character --source-commit are required')
    if (system not in ('Darwin', 'Linux') or (system != 'Linux' and args.static)
            or (args.secret_service_vault_test and (system != 'Linux' or args.file_only))
            or (args.mac_inner and (system != 'Darwin' or not args.pins or not args.report))
            or (not args.mac_inner and (args.pins or args.report))):
        parser.error('invalid platform or fixture mode')
    args.bootstrap, args.assets_dir = args.bootstrap.resolve(), args.assets_dir.resolve()
    if args.previous_cli:
        args.previous_cli = args.previous_cli.resolve()
    result = {'kind': 'native_uninstall', 'ok': False, 'source_commit': args.source_commit,
              'file_checked': False, 'provider': 'none', 'static_requested': args.static,
              'cleanup_complete': True, 'previous_binary_checked': False,
              'secret_service_restart_checked': False}
    try:
        with cleanup_signals() as signals:
            keychain = (preserve_runner_keychain(result, signals)
                        if system == 'Darwin' and not args.mac_inner else nullcontext())
            with keychain:
                if not args.mac_inner:
                    result.update(target=file_check(args, result, signals), file_checked=True,
                                  previous_binary_checked=args.previous_cli is not None)
                require(not signals['interrupted'], 'interrupted')
                require(result['cleanup_complete'], 'cleanup_incomplete')
                if not args.file_only:
                    result['provider'] = 'macos-keychain' if system == 'Darwin' else 'secret-service'
                    if args.mac_inner:
                        mac_inner(args, result, signals)
                    elif system == 'Darwin':
                        mac_supervised(args, result, signals)
                    else:
                        linux_native(args, result, signals)
                    require(not signals['interrupted'], 'interrupted')
                    require(result['cleanup_complete'], 'cleanup_incomplete')
                    if args.secret_service_vault_test:
                        qualify_secret_service(args.secret_service_vault_test.resolve(), result, signals)
                        result['secret_service_restart_checked'] = True
            result['ok'] = result['cleanup_complete'] and not signals['interrupted']
            if not result['ok']:
                result.setdefault('failure', 'interrupted' if signals['interrupted'] else 'cleanup_incomplete')
    except Exception as error:
        result.setdefault('failure', failure_category(error))
        result['ok'] = False
    output = json.dumps(result) + '\n'
    if args.report:
        args.report.write_text(output)
    else:
        print(output, end='')
    return 0 if result['ok'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
