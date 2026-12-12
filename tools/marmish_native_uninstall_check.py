#!/usr/bin/env python3
"""Offline uninstall qualification using the pinned bootstrap and its native assets."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import pwd
import shutil
import stat
import subprocess
import tempfile
import time

from marmish_embedded_runtime_check import command, terminal
from marmish_native_keychain_check import LinuxProvider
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


def qualify(home, temporary, bootstrap, assets, previous_cli):
    account = pwd.getpwuid(os.geteuid())
    env = {'HOME': str(home), 'USER': account.pw_name, 'LOGNAME': account.pw_name,
           'PATH': '/usr/bin:/bin:/usr/sbin', 'LC_ALL': 'C', 'TMPDIR': str(temporary)}
    prefix = home / '.local/share/marmish-native'
    bins = home / '.local/bin'
    if os.uname().sysname == 'Darwin':
        profiles = home / 'Library/Application Support/Marmish/v2'
    else:
        xdg = home / 'xdg-data'
        env['XDG_DATA_HOME'] = str(xdg)
        profiles = xdg / 'marmish/v2'

    install_argv = [str(bootstrap), '--asset-dir', str(assets)]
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
    status = report(command(env, [cli, 'install-status', *pair]), 'status', active=True)
    current = prefix.joinpath('current').resolve(strict=True)
    require(current.parent == prefix / 'versions', 'installed_current')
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


def qualify_secret_service(binary):
    with tempfile.TemporaryDirectory(prefix='mp-', dir='/tmp') as directory:
        root = Path(directory)
        fixture = LinuxProvider(root, {'PATH': '/usr/bin:/bin:/usr/sbin', 'LC_ALL': 'C'})
        try:
            env = fixture.start()
            test_env = dict(env, MARMISH_TEST_PURGE_RESTART='1')
            with subprocess.Popen(
                    [str(binary), '--ignored', '--exact',
                     'purge::tests::secret_service_purge_preserves_unrelated_items'],
                    env=test_env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL) as child:
                try:
                    deadline = time.monotonic() + 10
                    while not root.joinpath('purge-restart-ready').is_file():
                        require(child.poll() is None and time.monotonic() < deadline,
                                'secret_service_initial_delete')
                        time.sleep(0.025)
                    fixture.close()
                    fixture = LinuxProvider(root, env)
                    shutil.rmtree(root / 'active-bus')
                    require(fixture.bus('active-bus') == env['DBUS_SESSION_BUS_ADDRESS'],
                            'secret_service_restarted_socket')
                    fixture.unlock()
                    root.joinpath('purge-restart-done').touch()
                    require(child.wait(timeout=10) == 0, 'secret_service_restart_recovery')
                finally:
                    if child.poll() is None:
                        child.kill()
                        child.wait()
        finally:
            fixture.close()


def qualify_installed_secret_service(bootstrap, assets):
    with tempfile.TemporaryDirectory(prefix='mp-', dir='/tmp') as directory:
        root = Path(directory)
        fixture = LinuxProvider(root, {'PATH': '/usr/bin:/bin:/usr/sbin',
                                       'LC_ALL': 'C', 'TMPDIR': str(root)})
        try:
            env = fixture.start()
            home = Path(env['HOME'])
            cli = str(home / '.local/bin/marmish')
            prefix = home / '.local/share/marmish-native'
            state = Path(env['XDG_DATA_HOME']) / 'marmish/v2'

            def call(argv, request=None):
                response = subprocess.run(
                    argv, env=env, capture_output=True, timeout=40,
                    input=json.dumps(request).encode() if request else b'')
                require(response.returncode == 0, 'installed_secret_service_command')
                return json.loads(response.stdout)

            install = command(env, [str(bootstrap), '--asset-dir', str(assets)], timeout=40)
            require(install.returncode == 0, 'installed_secret_service_install')
            helper = str(prefix.joinpath('current/marmish').resolve(strict=True))
            paths = ['--prefix', str(prefix), '--bin-dir', str(home / '.local/bin')]
            installed = call([cli, 'install-status', *paths])
            for name in ('remove', 'pending'):
                setup = call([cli, '-i', name, '--relay', 'wss://relay.invalid/',
                              'setup', '--no-grants', '--key-storage', 'keychain'])
                require(setup['backend'] == 'keychain', 'installed_secret_service_custody')
            for lock, expected in ((fixture.lock, False), (fixture.unlock, True)):
                lock()
                code, _ = confirm(env, [cli, '-i', 'remove', 'uninstall'],
                                  b'y\n', erase=b'y\n')
                require((code == 0) == expected and os.path.lexists(cli) != expected,
                        'installed_secret_service_uninstall')
            profile = state / 'pending'
            original = json.loads(profile.joinpath('profile.json').read_bytes())
            listing = call([helper, '_vault-helper'],
                           {'action': 'list', 'namespace': 'marmish-v2', 'version': 1})
            remaining = {item['reference']['id'] for item in listing['result']['items']}
            require(remaining == {original['nostr_ref'], original['sqlcipher_ref']},
                    'installed_secret_service_exact_items')
            call([helper, 'install', '--select', installed['version'], *paths])

            refs = {'nostr': original['nostr_ref'], 'sqlcipher': original['sqlcipher_ref']}
            proof = call([helper, '_vault-purge'], dict(refs, action='preflight'))['proof']
            call([helper, '_vault-purge'], dict(
                refs, action='delete', proof=proof, purpose='nostr',
                allow_absent=False, check_only=False))
            manifest = profile / 'profile.json'
            folder, lockfile = profile.stat(), profile.joinpath('owner.lock').stat()
            manifest.write_text(json.dumps({
                'format': 3, 'original': original, 'engine': None, 'provider': proof,
                'directory': [folder.st_dev, folder.st_ino],
                'lock': [lockfile.st_dev, lockfile.st_ino], 'progress': ['pending', 'pending'],
            }))
            for _ in range(2):
                code, output = confirm(env, [cli, '-i', 'pending', 'uninstall'],
                                       b'y\n', erase=b'y\n')
                require(code != 0 and b'missing' in output and os.path.lexists(cli)
                        and json.loads(manifest.read_bytes())['progress'] == ['pending', 'pending'],
                        'installed_secret_service_missing_promoted')
        finally:
            fixture.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bootstrap', required=True, type=Path)
    parser.add_argument('--assets-dir', required=True, type=Path)
    parser.add_argument('--previous-cli', type=Path, help='published predecessor for fencing checks')
    parser.add_argument('--secret-service-vault-test', type=Path,
                        help='Linux cargo test binary for disposable provider restart coverage')
    args = parser.parse_args()
    account = pwd.getpwuid(os.geteuid())
    try:
        with tempfile.TemporaryDirectory(prefix='.mu-', dir=account.pw_dir) as directory:
            root = Path(directory)
            home, temporary = root / 'h', root / 't'
            home.mkdir(mode=0o700)
            temporary.mkdir(mode=0o700)
            qualify(home, temporary, args.bootstrap.resolve(), args.assets_dir.resolve(),
                    str(args.previous_cli.resolve()) if args.previous_cli else None)
        if args.secret_service_vault_test:
            qualify_secret_service(args.secret_service_vault_test.resolve())
            qualify_installed_secret_service(args.bootstrap.resolve(), args.assets_dir.resolve())
    except RuntimeError as error:
        # Check labels are finite. The terminal helper only emits fixed labels.
        print(json.dumps({'kind': 'native_uninstall', 'ok': False, 'failure': str(error)}))
        return 1
    except Exception:
        # Never include terminal output, profile paths, key material or provider details.
        print(json.dumps({'kind': 'native_uninstall', 'ok': False, 'failure': 'fixture_error'}))
        return 1
    print(json.dumps({'kind': 'native_uninstall', 'ok': True,
                      'previous_binary_checked': args.previous_cli is not None,
                      'secret_service_restart_checked': args.secret_service_vault_test is not None}))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
