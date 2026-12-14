"""Isolation contracts for installed native uninstall qualification."""
from contextlib import ExitStack, redirect_stdout
import errno
import fcntl
import io
import json
import os
from pathlib import Path
import signal
import stat
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

import marmish_native_keychain_check as provider
import marmish_native_uninstall_check as check


class MacUsersLockTests(unittest.TestCase):
    def setUp(self):
        contexts = ExitStack()
        self.addCleanup(contexts.close)
        directory = contexts.enter_context(tempfile.TemporaryDirectory())
        real_open = os.open
        self.real_fstat = os.fstat
        self.opened = []

        def open_fixture(_, flags):
            fd = real_open(directory, flags)
            self.opened.append(fd)
            return fd

        self.open = contexts.enter_context(mock.patch.object(provider.os, 'open', side_effect=open_fixture))
        self.metadata = contexts.enter_context(mock.patch.object(provider.os, 'fstat',
            return_value=SimpleNamespace(st_uid=0, st_mode=stat.S_IFDIR | 0o755)))

    def assert_closed(self):
        self.assertEqual(len(self.opened), 1)
        with self.assertRaises(OSError) as error:
            self.real_fstat(self.opened[0])
        self.assertEqual(error.exception.errno, errno.EBADF)

    def test_lock_is_noninheritable_and_released_on_exit(self):
        with provider.mac_users_lock():
            path, flags = self.open.call_args.args
            self.assertEqual(Path(path), Path('/Users'))
            self.assertEqual(flags, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
            self.assertFalse(os.get_inheritable(self.opened[0]))
        self.assert_closed()

    def test_lock_times_out_only_when_busy(self):
        with mock.patch.object(provider.fcntl, 'flock',
                               side_effect=OSError(errno.EWOULDBLOCK, 'busy')) as flock:
            with self.assertRaisesRegex(provider.Refused, '^owned_account_lock_timeout$'):
                with provider.mac_users_lock(timeout=0):
                    self.fail('Granted a busy /Users lock')
        flock.assert_called_once_with(self.opened[0], fcntl.LOCK_EX | fcntl.LOCK_NB)
        self.assert_closed()

    def test_unsupported_lock_fails_without_retry(self):
        with mock.patch.object(provider.fcntl, 'flock',
                               side_effect=OSError(errno.EOPNOTSUPP, 'unsupported')) as flock:
            with self.assertRaisesRegex(provider.Refused, '^owned_account_lock_unavailable$'):
                with provider.mac_users_lock():
                    self.fail('Granted an unsupported /Users lock')
        flock.assert_called_once_with(self.opened[0], fcntl.LOCK_EX | fcntl.LOCK_NB)
        self.assert_closed()

    def test_invalid_directory_owner_mode_or_type_refuses_before_lock(self):
        for metadata in (
                SimpleNamespace(st_uid=1000, st_mode=stat.S_IFDIR | 0o755),
                SimpleNamespace(st_uid=0, st_mode=stat.S_IFDIR | 0o775),
                SimpleNamespace(st_uid=0, st_mode=stat.S_IFDIR | 0o757),
                SimpleNamespace(st_uid=0, st_mode=stat.S_IFREG | 0o755)):
            with self.subTest(uid=metadata.st_uid, mode=metadata.st_mode):
                self.opened.clear()
                self.metadata.return_value = metadata
                with mock.patch.object(provider.fcntl, 'flock') as flock, \
                        self.assertRaisesRegex(provider.Refused, '^owned_account_lock_unsafe$'):
                    with provider.mac_users_lock():
                        self.fail('Granted an unsafe /Users lock')
                flock.assert_not_called()
                self.assert_closed()


class MacUninstallOwnershipTests(unittest.TestCase):
    name = 'marmishu0123456789'
    uid = 55017

    def setUp(self):
        self.record = dict(provider.uninstall_account_attributes(self.name, self.uid),
                           RecordName=self.name)
        self.other_uid_owner = False
        self.commands = []

    def execute(self, args, **_kwargs):
        self.commands.append(args)
        dscl = provider.DSCL
        user = '/Users/' + self.name
        if args == [*dscl, '-list', '/Users']:
            return 0, (self.name + '\n').encode() if self.record is not None else b'root\n'
        if args == [*dscl, '-list', '/Users', 'UniqueID']:
            values = f'{self.name} {self.uid}\n'
            if self.other_uid_owner:
                values += f'other {self.uid}\n'
            return 0, values.encode()
        if args == [*dscl, '-read', user]:
            return 0, ''.join(f'{key}: {value}\n' for key, value in self.record.items()).encode()
        if args == [*provider.SUDO, *dscl, '-delete', user]:
            self.record = None
            return 0, b''
        self.fail(f'Unexpected fixture operation: {args}')

    def test_record_ignores_extra_attributes_and_checks_known_fields_once(self):
        fields = self.record.copy()
        self.record['dsAttrTypeNative:record_fixture'] = 'marker'
        self.record['dsAttrTypeNative:other_fixture'] = '\n extra value'
        self.record['AuthenticationAuthority'] = '\n ;DisabledUser;'
        self.assertEqual(provider.require_uninstall_record(self.execute, self.name, self.uid), fields)
        self.record['dsAttrTypeStandard:RealName'] = 'Duplicate marker'
        with self.assertRaisesRegex(provider.Refused, '^owned_account_cleanup_identity$'):
            provider.require_uninstall_record(self.execute, self.name, self.uid)

    def test_marker_mismatch_blocks_any_cleanup_mutation(self):
        self.record['RealName'] = 'Different fixture'
        with self.assertRaisesRegex(provider.Refused, '^owned_account_cleanup_identity$'):
            provider.cleanup_uninstall_account(self.execute, {}, self.name, self.uid,
                Path('/Users') / self.name, launched=True, home_attempted=True)
        self.assertEqual(len(self.commands), 2)

    def test_duplicate_uid_blocks_any_uid_scoped_operation(self):
        self.other_uid_owner = True
        with self.assertRaisesRegex(provider.Refused, '^owned_account_uid_collision$'):
            provider.cleanup_uninstall_account(self.execute, {}, self.name, self.uid,
                Path('/Users') / self.name, launched=True, home_attempted=True)
        self.assertEqual(len(self.commands), 3)

    def test_changed_uid_refused_before_uid_scoped_operation(self):
        self.record['UniqueID'] = str(self.uid + 1)
        with self.assertRaisesRegex(provider.Refused, '^owned_account_cleanup_identity$'):
            provider.cleanup_uninstall_account(self.execute, {}, self.name, self.uid,
                Path('/Users') / self.name, launched=True, home_attempted=True)
        self.assertEqual(len(self.commands), 2)

    def test_partial_marked_account_cleanup_removes_only_its_record(self):
        self.record = {key: self.record[key] for key in ('RealName', 'RecordName')}
        with tempfile.TemporaryDirectory() as directory:
            home = Path(directory) / self.name
            result = {}
            provider.cleanup_uninstall_account(self.execute, result, self.name, self.uid,
                home, launched=False, home_attempted=False)
        self.assertIsNone(self.record)
        self.assertTrue(result['owned_account_removed'])
        commands = [args for args in self.commands if args[:2] == provider.SUDO]
        self.assertEqual(commands, [[*provider.SUDO, *provider.DSCL, '-delete', '/Users/' + self.name]])

    def test_recovery_validates_record_and_cleans_under_the_same_lock(self):
        self.record = {key: self.record[key] for key in ('RealName', 'RecordName')}
        lock = mock.MagicMock()

        def execute(args, _environment, **kwargs):
            lock.__enter__.assert_called_once()
            lock.__exit__.assert_not_called()
            return self.execute(args, **kwargs)

        with mock.patch.object(provider.platform, 'system', return_value='Darwin'), \
                mock.patch.object(provider, 'mac_users_lock', return_value=lock), \
                mock.patch.object(provider, 'execute', side_effect=execute), \
                mock.patch.object(Path, 'lstat', side_effect=FileNotFoundError):
            provider.recover_uninstall_account(self.name)
        lock.__exit__.assert_called_once_with(None, None, None)
        self.assertIsNone(self.record)


class UninstallFixtureTests(unittest.TestCase):
    def test_fixture_environment_ignores_login_state(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            home, temporary = root / 'home', root / 'temp'
            home.mkdir()
            temporary.mkdir()
            ambient = dict.fromkeys((
                'HOME', 'TMPDIR', 'XDG_DATA_HOME', 'XDG_CONFIG_HOME',
                'XDG_CACHE_HOME', 'XDG_STATE_HOME', 'XDG_RUNTIME_DIR',
                'DBUS_SESSION_BUS_ADDRESS', 'GNOME_KEYRING_CONTROL', 'SSH_AUTH_SOCK',
                'MARMISH_STATE_DIR', 'MARMISH_KEY_STORAGE'), '/must-not-read')
            with mock.patch.dict(os.environ, ambient):
                environment, profiles = check.fixture_environment(home, temporary)
            self.assertEqual(Path(environment['HOME']), home)
            self.assertEqual(Path(environment['TMPDIR']), temporary)
            self.assertTrue(profiles.is_relative_to(home))
            self.assertFalse(set(('DBUS_SESSION_BUS_ADDRESS', 'GNOME_KEYRING_CONTROL',
                                  'SSH_AUTH_SOCK', 'MARMISH_STATE_DIR', 'MARMISH_KEY_STORAGE'))
                             & environment.keys())
            for name in ('XDG_DATA_HOME', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME',
                         'XDG_STATE_HOME', 'XDG_RUNTIME_DIR'):
                if name in environment:
                    self.assertTrue(Path(environment[name]).is_relative_to(root), name)
            self.assertNotIn('/must-not-read', environment.values())

    def test_second_interrupt_records_cancellation_without_truncating_cleanup(self):
        previous = {sig: signal.getsignal(sig) for sig in (signal.SIGINT, signal.SIGTERM)}
        with check.cleanup_signals() as state:
            self.assertFalse(state['interrupted'])
            with self.assertRaisesRegex(RuntimeError, '^interrupted$'):
                signal.raise_signal(signal.SIGINT)
            with check.cleanup_context(state):
                signal.raise_signal(signal.SIGTERM)
                self.assertTrue(state['interrupted'])
        self.assertEqual(previous, {sig: signal.getsignal(sig) for sig in previous})

    def test_first_interrupt_during_cleanup_is_recorded_without_raising(self):
        with check.cleanup_signals() as state, check.cleanup_context(state):
            signal.raise_signal(signal.SIGTERM)
            signal.raise_signal(signal.SIGINT)
            self.assertTrue(state['interrupted'])

    def test_cancellation_during_file_cleanup_blocks_provider_start(self):
        def cancel(_args, _result, signals):
            with check.cleanup_context(signals):
                signal.raise_signal(signal.SIGTERM)
            return 'x86_64-unknown-linux-gnu'

        output = io.StringIO()
        with mock.patch.object(check.platform, 'system', return_value='Linux'), \
                mock.patch.object(check, 'file_check', side_effect=cancel), \
                mock.patch.object(check, 'linux_native') as provider_check, redirect_stdout(output):
            status = check.main(['--bootstrap', '/unused/bootstrap', '--assets-dir',
                                 '/unused/assets', '--source-commit', '1' * 40])
        provider_check.assert_not_called()
        result = json.loads(output.getvalue())
        self.assertEqual(status, 1)
        self.assertEqual(result['failure'], 'interrupted')
        self.assertTrue(result['cleanup_complete'])

    def test_macos_keychain_checks_span_the_file_phase(self):
        observations = []

        def selections():
            observations.append('snapshot')
            return tuple(observations)

        def failed_file_phase(*_args):
            observations.append('fixture')
            raise RuntimeError('fixture_failed')

        output = io.StringIO()
        with mock.patch.object(check.platform, 'system', return_value='Darwin'), \
                mock.patch.object(check, 'runner_keychain_snapshot', side_effect=selections), \
                mock.patch.object(check, 'file_check', side_effect=failed_file_phase), redirect_stdout(output):
            status = check.main(['--bootstrap', '/unused/bootstrap', '--assets-dir',
                                 '/unused/assets', '--source-commit', '1' * 40, '--file-only'])
        self.assertEqual(observations, ['snapshot', 'fixture', 'snapshot'])
        result = json.loads(output.getvalue())
        self.assertEqual(status, 1)
        self.assertEqual(result['failure'], 'fixture_failed')
        self.assertEqual(result['cleanup_failure'], 'runner_keychain_changed')
        self.assertFalse(result['cleanup_complete'])

    def test_checks_preserve_primary_failure_with_a_separate_cleanup_failure(self):
        source = '1' * 40
        fixture = mock.Mock()
        fixture.close.side_effect = OSError('unbounded diagnostic')
        output = io.StringIO()

        def failed_provider(_args, result, signals):
            with check.provider_fixture(fixture, result, signals):
                raise RuntimeError('installed_commit_mismatch')

        with mock.patch.object(check.platform, 'system', return_value='Linux'), \
                mock.patch.object(check, 'file_check', return_value='x86_64-unknown-linux-gnu'), \
                mock.patch.object(check, 'linux_native', side_effect=failed_provider), \
                redirect_stdout(output):
            status = check.main(['--bootstrap', '/unused/bootstrap', '--assets-dir',
                                 '/unused/assets', '--source-commit', source])
        fixture.close.assert_called_once_with()
        result = json.loads(output.getvalue())
        self.assertEqual(status, 1)
        self.assertFalse(result['ok'])
        self.assertFalse(result['cleanup_complete'])
        self.assertEqual(result['failure'], 'installed_commit_mismatch')
        self.assertEqual(result['cleanup_failure'], 'provider_cleanup_incomplete')
        self.assertNotIn('unbounded diagnostic', output.getvalue())


class UninstallModesTests(unittest.TestCase):
    def run_file_only(self, *options):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            bootstrap = root / 'install.sh'
            bootstrap.touch()
            assets = root / 'assets'
            assets.mkdir()
            source = '1' * 40
            args = ['--bootstrap', str(bootstrap), '--assets-dir', str(assets),
                    '--source-commit', source, '--file-only', *options]
            output = io.StringIO()
            target = 'x86_64-unknown-linux-musl' if '--static' in options else 'x86_64-unknown-linux-gnu'
            with mock.patch.object(check, 'qualify', return_value=target) as qualify, \
                    mock.patch.object(check, 'linux_native') as linux, \
                    mock.patch.object(check, 'mac_supervised') as mac, \
                    redirect_stdout(output):
                status = check.main(args)
            linux.assert_not_called()
            mac.assert_not_called()
            qualify.assert_called_once()
            home, temporary, passed_bootstrap, passed_assets, previous, passed_source = qualify.call_args.args
            self.assertEqual((passed_bootstrap, passed_assets, previous, passed_source),
                             (bootstrap, assets, None, source))
            self.assertFalse(home.exists())
            self.assertFalse(temporary.exists())
            return status, json.loads(output.getvalue()), qualify.call_args.kwargs

    def test_file_only_checks_file_custody_and_reports_cleanup(self):
        status, report, kwargs = self.run_file_only()
        self.assertEqual(status, 0, report)
        self.assertEqual({field: report[field] for field in
            ('kind', 'ok', 'file_checked', 'provider', 'static_requested', 'cleanup_complete')},
            dict(kind='native_uninstall', ok=True, file_checked=True, provider='none',
                 static_requested=False, cleanup_complete=True))
        self.assertFalse(kwargs.get('static', False))

    @unittest.skipUnless(os.uname().sysname == 'Linux', 'Static installer targets Linux')
    def test_static_file_only_passes_static_flag_through(self):
        status, report, kwargs = self.run_file_only('--static')
        self.assertEqual(status, 0, report)
        self.assertTrue(report['static_requested'])
        self.assertTrue(kwargs['static'])
        self.assertEqual(report['provider'], 'none')


if __name__ == '__main__':
    unittest.main()
