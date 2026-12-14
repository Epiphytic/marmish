#!/usr/bin/env python3
"""Qualify the pinned static release on a native RHEL 9 userspace (CI only)."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import secrets
import shutil
import signal
import subprocess
import tempfile
import time
from urllib.parse import urlsplit

from marmish_embedded_runtime_check import CONFIRM, PROMPT, setup_choices, terminal
from marmish_native_quickstart_check import parse_release_version, reports


TARGETS = {
    'x86_64-unknown-linux-musl': (
        'x86_64', 'amd64', 'Advanced Micro Devices X86-64',
        'sha256:e43cb585942232ae19e9f351f01fa543038f289a4479ab4e3166eff7fc3ad0d8',
    ),
    'aarch64-unknown-linux-musl': (
        'aarch64', 'arm64', 'AArch64',
        'sha256:9718100ff7217efa5ca60124454e008f03c5c49bf6b7bdde259f79e020b77c4d',
    ),
}
IMAGE = 'registry.access.redhat.com/ubi9/ubi'
BINARIES = ('marmish', 'marmishd', 'marmish-worker')
ENV = {'PATH': '/usr/bin:/bin', 'LC_ALL': 'C'}
STOP_GUEST = '''
executable=$(readlink -f "$1") || exit 1
matches() {
    # Embedded unlock disables dumpability, which also hides /proc/PID/exe.
    first=$(awk 'BEGIN { RS="\\0" } NR == 1 { print; exit }' "$1" 2>/dev/null) || return 1
    [ "$first" = "$launcher" ] || [ "$first" = "$executable" ] || return 1
    grep -zFxq -- "$state" "$1"
}
launcher=$1
state=$2
pid=
for process in /proc/[0-9]*; do
    matches "$process/cmdline" || continue
    [ -z "$pid" ] || exit 1
    pid=${process##*/}
done
[ -n "$pid" ] || exit 1
kill -TERM "$pid" || exit 1
waited=0
while matches "/proc/$pid/cmdline"; do
    [ "$waited" -lt 45 ] || exit 1
    sleep 1
    waited=$((waited + 1))
done
'''


class Failure(RuntimeError):
    """Only fixed fixture labels may reach CI output."""


def require(condition, label):
    if not condition:
        raise Failure(label)


def execute(argv, *, env=ENV, data=b'', timeout=30, expect=0):
    result = subprocess.run(argv, input=data, env=env, capture_output=True, timeout=timeout)
    require(result.returncode == expect, 'subprocess_failed')
    return result.stdout


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def versioned_manifest(directory, target, source):
    manifests = list(directory.glob(f'marmish-*-{target}.manifest'))
    require(len(manifests) == 1, 'manifest_count')
    manifest = manifests[0]
    require(0 < manifest.stat().st_size <= 4096, 'manifest_size')
    version = manifest.name.removeprefix('marmish-').removesuffix(f'-{target}.manifest')
    parse_release_version(version)
    require(f'commit {source}' in manifest.read_text(encoding='ascii').splitlines(),
            'manifest_commit')
    return manifest, version


def check_elf(assets, version, target, machine):
    for binary in BINARIES:
        path = assets / f'{binary}-{version}-{target}'
        header = execute(['/usr/bin/readelf', '-hW', str(path)]).decode('ascii')
        program = execute(['/usr/bin/readelf', '-lW', str(path)])
        dynamic = execute(['/usr/bin/readelf', '-dW', str(path)])
        require(re.search(r'^\s*Class:\s+ELF64$', header, re.M)
                and re.search(r'^\s*Machine:\s+' + re.escape(machine) + '$', header, re.M),
                'elf_architecture')
        require(not re.search(rb'^\s*INTERP\s', program, re.M) and b'(NEEDED)' not in dynamic,
                'elf_dynamic_dependency')


@contextmanager
def ubi(root, assets, bootstrap, platform, image_digest):
    uid, gid = os.getuid(), os.getgid()
    require(uid != 0 and gid != 0, 'runner_root')
    docker = ['/usr/bin/docker', '--config', str(root / 'empty-docker-config'),
              '--host', 'unix:///var/run/docker.sock']
    reference = f'{IMAGE}@{image_digest}'
    execute([*docker, 'pull', '--platform', platform, reference], timeout=240)
    actual = execute([*docker, 'image', 'inspect', '--format', '{{.Os}}/{{.Architecture}}',
                      reference]).decode('ascii').strip()
    require(actual == platform, 'ubi_architecture')

    name = 'marmish-static-' + secrets.token_hex(10)
    scratch = root / 'guest-home'
    scratch.mkdir(mode=0o700)
    passwd = root / 'passwd'
    passwd.write_text(f'fixture:x:{uid}:{gid}:Marmish fixture:/home/fixture:/bin/sh\n',
                      encoding='ascii')
    group = root / 'group'
    group.write_text(f'fixture:x:{gid}:\n', encoding='ascii')
    mounts = [
        (scratch, '/home/fixture', False),
        (passwd, '/etc/passwd', True),
        (group, '/etc/group', True),
        (assets, '/mnt/assets', True),
        (bootstrap, '/mnt/install.sh', True),
    ]
    for host, _, _ in mounts:
        require(',' not in str(host), 'fixture_mount_path')
    arguments = [*docker, 'run', '--detach', '--pull', 'never', '--name', name,
                 '--platform', platform, '--user', f'{uid}:{gid}', '--read-only',
                 '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges',
                 '--pids-limit', '256', '--ulimit', 'core=0:0', '--log-driver', 'none', '--init',
                 '--tmpfs', '/tmp:rw,nosuid,nodev,exec,mode=1777,size=256m']
    for host, guest, readonly in mounts:
        mount = f'type=bind,source={host},target={guest}'
        arguments += ['--mount', mount + (',readonly' if readonly else '')]
    try:
        execute([*arguments, '--entrypoint', '/usr/bin/sleep', reference, '1800'], timeout=45)
        yield docker, name
    finally:
        # Also remove a container created just before a run timeout.
        removed = subprocess.run([*docker, 'rm', '--force', name], stdin=subprocess.DEVNULL,
                                 env=ENV, capture_output=True, timeout=30)
        require(removed.returncode == 0 or b'No such container' in removed.stderr,
                'container_cleanup')


class Endpoint:
    def __init__(self, local_home, home, bootstrap, assets, docker=None):
        self.home = home
        self.local_home = local_home
        self.bootstrap = bootstrap
        self.assets = assets
        self.docker = docker
        local_home.mkdir(mode=0o700)
        for name in ('runtime', 'tmp'):
            (local_home / name).mkdir(mode=0o700)
        user = 'fixture' if docker else pwd.getpwuid(os.getuid()).pw_name
        self.env = dict(ENV, HOME=str(home), USER=user, LOGNAME=user,
                        TMPDIR=str(home / 'tmp'), XDG_RUNTIME_DIR=str(home / 'runtime'))

    def command(self, *argv, tty=False):
        if self.docker is None:
            return list(argv), self.env
        docker, name = self.docker
        flags = ['-i', '-t'] if tty else ['-i']
        env = [f'{key}={value}' for key, value in self.env.items()]
        return [*docker, 'exec', *flags, name, '/usr/bin/env', '-i', *env, *argv], ENV

    def run(self, *args, **options):
        argv, env = self.command(*args)
        return execute(argv, env=env, **options)

    def install(self, relay, backend, variant=(), password=None):
        argv, env = self.command('/bin/sh', str(self.bootstrap), '--asset-dir', str(self.assets),
                                 '--prefix', str(self.home / 'install'),
                                 '--bin-dir', str(self.home / 'bin'),
                                 '--state-dir', str(self.home / 'state'), '--quickstart',
                                 '--key-storage', backend, *variant, tty=True)
        with terminal(argv, env) as child:
            setup_choices(child, relay)
            if password is not None:
                # Docker manages the outer PTY independently. Verify the
                # passphrase stays out of observed output below.
                child.wait_for(PROMPT)
                os.write(child.master, password + b'\n')
                child.wait_for(CONFIRM)
                os.write(child.master, password + b'\n')
            code, output = child.finish(timeout=90)
        require(code == 0 and (password is None or password not in output), 'quickstart_exit')
        setup = next((item for item in reports(output) if 'identity_created' in item), {})
        require(setup.get('identity_created') is True and setup.get('owner_opened') is True
                and setup.get('backend') == backend, 'quickstart_identity')
        npub = setup.get('npub', '')
        require(re.fullmatch(r'npub1[a-z0-9]{58}', npub), 'quickstart_npub')
        return npub

    def identity_command(self, executable, *argv):
        return [str(self.home / 'bin' / executable), '--state-dir', str(self.home / 'state'),
                *argv]

    def cli(self, *argv, **options):
        return self.run(*self.identity_command('marmish', *argv), **options)

    def verify_target(self, target, source, version):
        info = json.loads(self.cli('release-info'))
        require((info.get('target'), info.get('commit'), info.get('version')) ==
                (target, source, version), 'installed_provenance')

    def ready(self):
        deadline = time.monotonic() + 85
        while time.monotonic() < deadline:
            argv, env = self.command(*self.identity_command('marmish', '--no-autostart', 'status'))
            try:
                status = subprocess.run(argv, env=env, input=b'', capture_output=True, timeout=5)
            except subprocess.TimeoutExpired:
                continue
            if status.returncode == 0:
                state = json.loads(status.stdout).get('result', {}).get('state')
                if state == 'active':
                    return
            time.sleep(0.25)
        raise Failure('daemon_readiness')

    def configure(self, peers):
        args = [argument for peer in peers for argument in ('--grant', peer, '--trust', peer)]
        self.cli('setup', '--update', *args, timeout=45)
        # Authorize only fixed executable paths inside the disposable fixture.
        path = self.local_home / 'state' / 'default' / 'config.json'
        config = json.loads(path.read_text(encoding='utf-8'))
        config['command_policy'] = {'version': 1, 'defaults': {'allow_exec': ['/usr/bin/**']}}
        config['cwd'] = str(self.home)
        path.write_text(json.dumps(config), encoding='utf-8')

    def unattended(self):
        self.run(*self.identity_command('marmishd'), timeout=100)
        try:
            self.ready()
        finally:
            self.stop_guest()
        log = self.local_home / 'state' / 'default' / 'daemon.log'
        require(log.stat().st_size <= 65536, 'shutdown_log_size')
        verify_shutdown(log.read_bytes())

    def stop_guest(self):
        require(self.docker is not None, 'guest_stop_scope')
        self.run('/bin/sh', '-c', STOP_GUEST, 'fixture-stop',
                 str(self.home / 'bin' / 'marmishd'), str(self.home / 'state'), timeout=50)

    @contextmanager
    def foreground(self):
        log = self.local_home / 'foreground.log'
        argv, env = self.command(*self.identity_command('marmishd', '--foreground'))
        start = time.monotonic()
        with log.open('wb') as output:
            child = subprocess.Popen(argv, env=env, stdin=subprocess.DEVNULL, stdout=output,
                                     stderr=subprocess.STDOUT, start_new_session=True)
            try:
                self.ready()
                yield elapsed_ms(start)
            finally:
                if child.poll() is None:
                    if self.docker:
                        self.stop_guest()
                    else:
                        os.killpg(child.pid, signal.SIGTERM)
                try:
                    child.wait(timeout=45)
                except subprocess.TimeoutExpired:
                    os.killpg(child.pid, signal.SIGKILL)
                    child.wait()
                    raise Failure('daemon_stop_timeout') from None
        require(child.returncode == 0 and log.stat().st_size <= 65536, 'daemon_stop')
        verify_shutdown(log.read_bytes())


def elapsed_ms(start):
    return max(1, round((time.monotonic() - start) * 1000))


def verify_shutdown(output):
    observed = reports(output)
    require(observed and all(observed[-1].get(key) is True for key in (
        'engine_stop_complete', 'mdk_stop_complete', 'runtime_cleanup_complete',
    )) and observed[-1].get('stream_stop_complete', True) is True, 'daemon_shutdown')


def verify_unlock(endpoint, password):
    daemon = endpoint.identity_command('marmishd')
    no_tty, environment = endpoint.command(*daemon)
    denied = subprocess.run(no_tty, env=environment, input=b'', capture_output=True, timeout=20)
    require(denied.returncode != 0 and b'embedded_foreground_required' in denied.stderr,
            'embedded_unattended_refusal')
    foreground, environment = endpoint.command(*daemon, '--foreground', tty=True)
    with terminal(foreground, environment) as child:
        child.wait_for(PROMPT)
        os.write(child.master, password + b'\n')
        try:
            endpoint.ready()
        finally:
            endpoint.stop_guest()
        code, output = child.finish(timeout=35)
        require(code == 0 and password not in output, 'embedded_foreground_exit')
        verify_shutdown(output)


def command_latency(client, remote):
    start = time.monotonic()
    marker = "marmish literal ' \" \\ $ * ; グ"
    # The shell receives a fixed program and the test data as a literal argv item.
    output = client.cli('--no-autostart', 'stream', remote, '--', '/bin/sh', '-c',
                        'printf "%s" "$1"; exit 7', 'fixture', marker, expect=7, timeout=100)
    require(output == marker.encode('utf-8'), 'command_output')
    return elapsed_ms(start)


def throughput(client, remote):
    data = bytes(range(256)) * 128
    start = time.monotonic()
    output = client.cli('--no-autostart', 'stream', remote, '--', '/usr/bin/cat',
                        data=data, timeout=120)
    require(output == data, 'stream_bytes')
    return max(1, round(len(data) / (time.monotonic() - start)))


def qualify(args, root, assets, version, host_platform, image_digest, report):
    with ubi(root, assets, args.bootstrap, host_platform, image_digest) as docker:
        guest_home = Path('/home/fixture')
        guest_assets = Path('/mnt/assets')
        guest_bootstrap = Path('/mnt/install.sh')
        static = Endpoint(root / 'guest-home/file', guest_home / 'file',
                          guest_bootstrap, guest_assets, docker)
        require(static.run('/usr/bin/id', '-u').strip() == str(os.getuid()).encode() and
                static.run('/usr/bin/id', '-un').strip() == b'fixture', 'guest_account')
        require(static.run('/usr/bin/getconf', 'GNU_LIBC_VERSION').strip() == b'glibc 2.34',
                'guest_glibc')
        kernel = static.run('/usr/bin/uname', '-r').decode('ascii').strip()
        require(re.fullmatch(r'[A-Za-z0-9._+~-]{1,128}', kernel), 'kernel_version')

        print('marmish static qualification: UBI default bootstrap', flush=True)
        static_npub = static.install(args.relay, 'file')
        static.verify_target(args.target, args.source, version)
        print('marmish static qualification: UBI explicit static and embedded unlock', flush=True)
        embedded = Endpoint(root / 'guest-home/embedded', guest_home / 'embedded',
                            guest_bootstrap, guest_assets, docker)
        password = secrets.token_hex(32).encode('ascii')
        embedded.install(args.relay, 'embedded', ('--static',), password)
        embedded.verify_target(args.target, args.source, version)
        verify_unlock(embedded, password)

        print('marmish static qualification: GNU comparison endpoints', flush=True)
        gnu = Endpoint(root / 'gnu', root / 'gnu', args.bootstrap, assets)
        base = Endpoint(root / 'baseline', root / 'baseline', args.bootstrap, assets)
        gnu_npub = gnu.install(args.relay, 'file')
        base_npub = base.install(args.relay, 'file')
        dynamic_target = args.target.removesuffix('-musl') + '-gnu'
        gnu.verify_target(dynamic_target, args.source, version)
        base.verify_target(dynamic_target, args.source, version)
        static.configure([gnu_npub])
        gnu.configure([static_npub, base_npub])
        base.configure([gnu_npub])
        static.unattended()
        print('marmish static qualification: live WSS Marmot commands and streams', flush=True)
        with static.foreground() as static_start, gnu.foreground() as gnu_start, base.foreground():
            # Warm the rooms before measuring the same calls on mixed and GNU pairs.
            command_latency(static, gnu_npub)
            command_latency(gnu, static_npub)
            command_latency(base, gnu_npub)
            static_command = command_latency(static, gnu_npub)
            gnu_command = command_latency(base, gnu_npub)
            static_stream = throughput(static, gnu_npub)
            throughput(gnu, static_npub)
            gnu_stream = throughput(base, gnu_npub)
    report['kernel'] = kernel
    report['checks'] = dict.fromkeys((
        'elf_static', 'unprivileged', 'auto_static', 'explicit_static', 'embedded_unlock',
        'file_unattended', 'static_server', 'static_client', 'cleanup',
    ), True)
    report['timings'] = {
        'static_startup_ms': static_start, 'gnu_startup_ms': gnu_start,
        'static_command_ms': static_command, 'gnu_command_ms': gnu_command,
        'static_stream_bytes_per_second': static_stream,
        'gnu_stream_bytes_per_second': gnu_stream,
    }


def run(args):
    expected_arch, platform, machine, image_digest = TARGETS[args.target]
    require(os.uname().sysname == 'Linux' and os.uname().machine == expected_arch,
            'host_architecture')
    require(re.fullmatch(r'[0-9a-f]{40}', args.source) and args.source != '0' * 40,
            'source_format')
    require(all(re.fullmatch(r'[1-9][0-9]{0,18}', value) for value in (args.run, args.attempt)),
            'run_format')
    relay = urlsplit(args.relay)
    require(relay.scheme == 'wss' and relay.hostname and not relay.hostname.endswith('.onion')
            and not (relay.username or relay.password or relay.fragment)
            and all(33 <= ord(character) <= 126 for character in args.relay),
            'relay_format')
    args.bootstrap = args.bootstrap.resolve(strict=True)
    static, version = versioned_manifest(args.static_assets, args.target, args.source)
    dynamic_target = args.target.removesuffix('-musl') + '-gnu'
    gnu, gnu_version = versioned_manifest(args.gnu_assets, dynamic_target, args.source)
    require(gnu_version == version, 'asset_versions')
    check_elf(args.static_assets, version, args.target, machine)
    report = {'schema': 1, 'source_commit': args.source, 'version': version, 'target': args.target,
              'run_id': args.run, 'run_attempt': args.attempt, 'image_digest': image_digest,
              'glibc': '2.34', 'bootstrap_sha256': digest(args.bootstrap),
              'static_manifest_sha256': digest(static), 'gnu_manifest_sha256': digest(gnu)}
    with tempfile.TemporaryDirectory(prefix='.marmish-static-', dir=Path.home()) as directory:
        root = Path(directory)
        assets = root / 'assets'
        assets.mkdir(mode=0o700)
        for source in (args.static_assets, args.gnu_assets):
            for file in source.iterdir():
                require(file.is_file() and not file.is_symlink(), 'asset_file')
                destination = assets / file.name
                require(not destination.exists(), 'asset_collision')
                shutil.copyfile(file, destination)
        require(len(list(assets.iterdir())) == 10, 'asset_inventory')
        qualify(args, root, assets, version, f'linux/{platform}', image_digest, report)
    with args.report.open('x', encoding='ascii') as stream:
        stream.write(json.dumps(report, sort_keys=True, separators=(',', ':')) + '\n')
    print('marmish static qualification: passed and cleaned', flush=True)


def interrupted(_kind, _frame):
    raise KeyboardInterrupt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bootstrap', type=Path, required=True)
    parser.add_argument('--gnu-assets', type=Path, required=True)
    parser.add_argument('--static-assets', type=Path, required=True)
    parser.add_argument('--target', choices=tuple(TARGETS), required=True)
    parser.add_argument('--source', required=True)
    parser.add_argument('--run', required=True)
    parser.add_argument('--attempt', required=True)
    parser.add_argument('--relay', required=True)
    parser.add_argument('--report', type=Path, required=True)
    args = parser.parse_args()
    signal.signal(signal.SIGTERM, interrupted)
    try:
        run(args)
    except Failure as error:
        parser.exit(1, f'marmish static qualification: {error}\n')
    except (KeyboardInterrupt, OSError, ValueError, RuntimeError, StopIteration, TypeError,
            subprocess.SubprocessError):
        parser.exit(1, 'marmish static qualification: bounded fixture failure\n')


if __name__ == '__main__':
    main()
