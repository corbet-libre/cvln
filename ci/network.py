#!/usr/bin/env python3
"""Bounded CI network: real containers and core, no mock APIs or public peers."""
import concurrent.futures
import json
import os
from pathlib import Path
import re
import secrets
import select
import shutil
import subprocess
import tempfile
import time

assert os.environ.get('CI'), 'CI only: never run container experiments on a workstation'
ROOT = Path(tempfile.mkdtemp(prefix='cvln-network-', dir=os.environ['RUNNER_TEMP']))
NAME = 'cvln-' + secrets.token_hex(4)
PASSWORD = secrets.token_hex(32)
BOOT_RECORDS = []
NAMES = []
PEERS = []
REPORT = {'private_messages': False, 'calls': False, 'watch': False,
          'owner_restart': False, 'owner_rehydration': False,
          'fresh_device': False, 'bootstrap_dht_disabled': False,
          'owner_semantic_switch': False, 'public_watch_metadata_only': False,
          'competing_republication': False,
          'passkey_restore': 'not tested: requires Vault/Keys composition'}


def docker(*args, **kwargs):
    return subprocess.run(['docker', *args], check=True, capture_output=True, text=True, **kwargs)


def config(index):
    ip = f'11.42.0.{index}'
    directory = ROOT / str(index)
    directory.mkdir(exist_ok=True)
    (directory / 'state').mkdir(exist_ok=True)
    boot = ['tcp://11.42.0.2:5150', 'tcp://11.42.0.3:5150']
    (directory / 'member.json').write_text(json.dumps({'ip': ip, 'bootstrap': boot, 'password': PASSWORD, 'records': BOOT_RECORDS}))
    # JSON is also valid YAML. Only throwaway CI node state uses insecure storage.
    server = {'program_name': 'cvln_test', 'client_api': {'ipc_enabled': False, 'network_enabled': True, 'listen_address': '127.0.0.1:5959'},
              'logging': {kind: {'enabled': False} for kind in ('system', 'terminal', 'file', 'api', 'stats')},
              'core': {'capabilities': {'disable': ['DHTV'] if index in (2, 3) else []},
                       'protected_store': {'directory': '/state/protected', 'always_use_insecure_storage': True},
                       'table_store': {'directory': '/state/table'}, 'block_store': {'directory': '/state/block'},
                       'network': {'network_key_password': PASSWORD, 'upnp': False, 'detect_address_changes': False,
                                   'routing_table': {'bootstrap': boot, 'bootstrap_keys': [], 'bootstrap_records': BOOT_RECORDS},
                                   'protocol': {'udp': {'listen_address': f'{ip}:5150', 'public_address': f'{ip}:5150'},
                                                'tcp': {'listen_address': f'{ip}:5150', 'public_address': f'{ip}:5150'},
                                                'ws': {'listen_address': f'{ip}:5150', 'url': f'ws://{ip}:5150/ws'},
                                                # Otherwise the server also opens WebTransport on 0.0.0.0:5150, which
                                                # collides with the UDP listener, and its network never starts.
                                                'webtransport': {'listen': False}}}}}
    (directory / 'server.json').write_text(json.dumps(server))
    return directory


def args(index):
    directory = config(index)
    name = f'{NAME}-{index}'
    NAMES.append(name)
    coverage = []
    if os.environ.get('LLVM_PROFILE_FILE'):
        profiles = Path(os.environ['LLVM_PROFILE_FILE']).parent.resolve()
        profiles.mkdir(parents=True, exist_ok=True)
        coverage = ['-v', f'{profiles}:/coverage', '-e',
                    f'LLVM_PROFILE_FILE=/coverage/{index}-{time.time_ns()}-%m-%p.profraw']
    return ['run', '--name', name, '--network', NAME, '--ip', f'11.42.0.{index}',
            '--memory', '384m', '--cpus', '0.5', '--log-driver', 'none',
            '-v', f'{directory}:/config:ro', '-v', f'{directory / "state"}:/state', *coverage]


class Peer:
    def __init__(self, index):
        self.index = index
        self.p = subprocess.Popen(['docker', *args(index), '-i', NAME, 'participant'],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, text=True, bufsize=1)
        PEERS.append(self)
        assert self.read(90) == {'started': True}, 'participant failed startup'

    def read(self, timeout=200):
        if not select.select([self.p.stdout], [], [], timeout)[0]:
            raise AssertionError('participant response deadline')
        line = self.p.stdout.readline()
        assert line, 'participant exited'
        return json.loads(line)

    def command(self, op, **values):
        self.p.stdin.write(json.dumps({'op': op, **values}) + '\n')
        self.p.stdin.flush()
        return self.read()

    def ok(self, op, **values):
        response = self.command(op, **values)
        assert 'ok' in response, f'operation refused: {op}'
        return response['ok']

    def stop(self):
        self.p.stdin.write('{"op":"stop"}\n')
        self.p.stdin.flush()
        self.p.wait(timeout=60)
        assert self.p.returncode == 0, 'participant shutdown failed'
        docker('rm', f'{NAME}-{self.index}')
        NAMES.remove(f'{NAME}-{self.index}')


def retry(operation, timeout=180):
    deadline = time.monotonic() + timeout
    while True:
        result = operation()
        if 'ok' in result:
            return result['ok']
        assert time.monotonic() < deadline, 'network readiness deadline'
        time.sleep(1)


def server_api(index, request):
    # Loopback control only. Raw peer/config responses never enter CI artifacts.
    script = '''import socket,json
request = json.loads(%r)
with socket.create_connection(("127.0.0.1",5959), timeout=20) as connection:
    connection.sendall((json.dumps(request)+"\\n").encode())
    for line in connection.makefile():
        response = json.loads(line)
        if response.get("type") == "Response" and response.get("id") == request["id"]:
            print(json.dumps(response))
            break
    else:
        raise RuntimeError("control connection closed")
''' % json.dumps(request)
    return json.loads(docker('exec', f'{NAME}-{index}', 'python3', '-c', script, timeout=30).stdout)


def remote_holders():
    # The fixture creates exactly one record. Use upstream's diagnostic inventory,
    # never private TableStore reads or synthetic replica acknowledgments.
    return sum('subkeys=1\n' in server_api(index, {
        'id': 4, 'op': 'Debug', 'command': 'record list remote'})['value']
        for index in range(4, 10))


try:
    if os.environ.get('CVLN_NETWORK_IMAGE'):
        docker('tag', os.environ['CVLN_NETWORK_IMAGE'], NAME)
    else:
        docker('build', '-t', NAME, '-f', 'ci/Dockerfile', os.environ.get('CVLN_NETWORK_PROGRAMS', 'target/network-image'))
    # Public-shaped addresses make upstream's PublicInternet routing domain usable
    # without changing its address classification. Docker --internal forbids egress.
    docker('network', 'create', '--internal', '--subnet', '11.42.0.0/24', NAME)
    # Obtain the bootstrap payload through upstream itself, retaining each node's
    # generated state for its subsequent real server process. Each node prints its
    # node line; the two lines become one payload, unsigned because every node here
    # has bootstrap_keys: [].
    lines = []
    for index in (2, 3):
        output = docker(*args(index), '-i', '--rm', NAME, 'veilid-server',
                        '--config-file', '/config/server.json', '--dump-bootstrap-records',
                        '--bootstrap-hostname', f'11.42.0.{index}', input='\n', timeout=60).stdout
        NAMES.remove(f'{NAME}-{index}')
        found = re.findall(r'node\|\S+', output)
        assert found, 'upstream did not print a bootstrap node line'
        lines.extend(found)
    output = docker(*args(2), '-i', '--rm', NAME, 'veilid-server',
                    '--config-file', '/config/server.json', '--sign-bootstrap-payload',
                    '--bootstrap-payload-lifetime', 'none', *lines, input='\n', timeout=60).stdout
    NAMES.remove(f'{NAME}-2')
    payload = [line.strip() for line in output.splitlines() if line.startswith('2|')]
    assert payload, 'upstream did not sign a bootstrap payload'
    BOOT_RECORDS.extend(payload)
    for index in range(2, 10):
        docker(*args(index), '-d', NAME, 'veilid-server', '--config-file', '/config/server.json')
    a, b = Peer(20), Peer(21)
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        list(pool.map(lambda peer: peer.ok('attach'), (a, b)))
    addresses = [retry(lambda: peer.command('listen', name='first')) for peer in (a, b)]
    assert addresses[0] != addresses[1]
    assert a.ok('listen', name='second') != addresses[0]
    assert a.command('listen', name='over-limit') == {'error': True}
    a.ok('close', name='second')
    for sender, receiver, address in ((a, b, addresses[1]), (b, a, addresses[0])):
        for payload in ([], [7], [i % 256 for i in range(32768)]):
            sender.ok('message', address=address, payload=payload)
            assert receiver.ok('receive', name='first') == {'message': payload}
            with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
                response = pool.submit(sender.ok, 'call', address=address, payload=payload)
                assert receiver.ok('receive', name='first') == {'call': payload}
                assert response.result() == payload
        assert sender.command('message', address=address, payload=[1]*32769) == {'error': True}
    REPORT['private_messages'] = REPORT['calls'] = True
    # Full queues must close the listener visibly; no silently dropped success.
    for _ in range(6):
        a.ok('message', address=addresses[1], payload=[4])
    assert b.command('receive', name='first') == {'error': True}
    b.ok('close', name='first')
    retry(lambda: b.command('listen', name='renewed'))
    record = a.ok('create', read_secret=list(secrets.token_bytes(32)))
    payload = list(secrets.token_bytes(1024))
    assert a.ok('set', sequence=7, payload=payload) in ('queued', 'replicated')
    assert a.ok('flush', key=record['key']) is True
    b.ok('open', key=record['key'])
    original = b.ok('get', key=record['key'])
    assert original == {'data': payload, 'seq': 7}
    assert b.ok('watch', key=record['key']) is True
    updated = payload + [42]
    assert a.ok('set', sequence=8, payload=updated) in ('queued', 'replicated')
    assert a.ok('flush', key=record['key']) is True
    change = b.ok('changed')
    assert change['ranges'] == [[0, 0]] and not change['lost']
    hints = b.ok('public_changes')
    opaque_key = ':'.join(record['key'].split(':')[:2])
    assert any(hint['key'] == opaque_key and hint['ranges'] == [[0, 0]] for hint in hints)
    assert all(set(hint) == {'key', 'ranges', 'count'} and len(hint['key'].split(':')) == 2 for hint in hints)
    assert record['key'] not in json.dumps(hints)
    REPORT['public_watch_metadata_only'] = True
    assert b.ok('get', key=record['key'])['data'] == updated
    REPORT['watch'] = True
    a.ok('background')
    a.ok('foreground')
    a.stop()
    b.stop()
    # Lose all remote copies, including the second application cache. Keep only
    # the original owner's native local state. These are job-owned fixture paths.
    for index in range(4, 10):
        docker('stop', '--time', '30', f'{NAME}-{index}')
        docker('rm', f'{NAME}-{index}')
        NAMES.remove(f'{NAME}-{index}')
        shutil.rmtree(ROOT / str(index) / 'state')
        docker(*args(index), '-d', NAME, 'veilid-server', '--config-file', '/config/server.json')
    a = Peer(20) # Same local native TableStore, no replacement data supplied.
    a.ok('attach')
    assert remote_holders() == 0
    a.ok('open', key=record['key']) # Upstream owner rehydration.
    deadline = time.monotonic() + 240
    while remote_holders() < 5:
        assert time.monotonic() < deadline, 'upstream owner rehydration deadline'
        time.sleep(1)
    REPORT['owner_restart'] = True
    REPORT['owner_rehydration'] = True
    a.stop()
    # Both original application holders are now gone. No call to set/get during
    # rehydration supplied the value to the new storage peers.
    fresh = Peer(22) # Empty member state, same externally supplied record capability.
    fresh.ok('attach')
    fresh.ok('open', key=record['key'])
    assert fresh.ok('get', key=record['key']) == {'data': updated, 'seq': 8}
    REPORT['fresh_device'] = True
    fresh.stop()
    # Switch to empty local custody after losing every remote copy. The original
    # full read key/owner/schema and semantic value come from the job's owner only.
    # This is not a passkey ceremony or third-party signed-record import.
    for index in range(4, 10):
        docker('stop', '--time', '30', f'{NAME}-{index}')
        docker('rm', f'{NAME}-{index}')
        NAMES.remove(f'{NAME}-{index}')
        shutil.rmtree(ROOT / str(index) / 'state')
        docker(*args(index), '-d', NAME, 'veilid-server', '--config-file', '/config/server.json')
    switched = Peer(23)
    switched.ok('owner', **record)
    assert switched.ok('set', sequence=8, payload=updated) == 'queued'
    switched.ok('attach')
    assert switched.ok('flush') is True
    assert switched.ok('set', sequence=8, payload=updated) == 'replicated'
    assert switched.ok('set', sequence=8, payload=[99]) == 'conflict'
    verify = Peer(24)
    verify.ok('attach')
    verify.ok('open', key=record['key'])
    assert verify.ok('get') == {'data': updated, 'seq': 8}
    verify.stop()
    REPORT['owner_semantic_switch'] = True
    competing = Peer(25)
    competing.ok('attach')
    competing.ok('owner', **record)
    assert switched.ok('watch') is True
    # Real independent owners race across maintained network transactions while
    # actual core watches update the local cache. A stale write must never be
    # assigned a later sequence and overwrite the newer owner's content.
    sequence = 8
    current = updated
    for round_number in range(8):
        older = current + [100 + round_number]
        newer = current + [200 + round_number]
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            stale = pool.submit(switched.command, 'set', sequence=sequence + 1, payload=older)
            fresh_write = pool.submit(competing.command, 'set', sequence=sequence + 2, payload=newer)
            outcomes = [stale.result(), fresh_write.result()]
        assert all(result in ({'ok': 'replicated'}, {'ok': 'conflict'}, {'error': True}) for result in outcomes)
        observed = switched.ok('get')
        assert observed['seq'] <= sequence + 2, 'stale data was assigned a later sequence'
        if observed['seq'] == sequence + 2:
            assert observed['data'] == newer, 'stale data overwrote the newer owner value'
        else:
            # Reconcile actual state after contention before explicitly issuing
            # another owner operation. The production method never retries.
            assert competing.ok('set', sequence=sequence + 2, payload=newer) == 'replicated'
        assert switched.ok('set', sequence=sequence + 1, payload=older) == 'conflict'
        assert switched.ok('get') == {'data': newer, 'seq': sequence + 2}
        assert competing.ok('get') == {'data': newer, 'seq': sequence + 2}
        current, sequence = newer, sequence + 2
    REPORT['competing_republication'] = True
    competing.stop()
    switched.stop()
    for index in (2, 3):
        state = server_api(index, {'id': 1, 'op': 'GetState'})
        assert 'DHTV' in state['value']['config']['config']['capabilities']['disable']
        remote = server_api(index, {'id': 2, 'op': 'Debug', 'command': 'record list remote'})
        local = server_api(index, {'id': 3, 'op': 'Debug', 'command': 'record list local'})
        for result in (remote, local):
            text = result['value']
            assert 'Records:\nSubkey Cache Count: 0\n' in text
            assert 'Uncommitted Record Changes: 0\n' in text
            assert 'Uncommitted Subkey Changes: 0\n' in text
            assert 'Records with inbound transactions: 0\n' in text
            assert 'Records with inbound watches: 0\n' in text
    REPORT['bootstrap_dht_disabled'] = True
finally:
    (Path(os.environ.get('CI_ACCEPTANCE_ARTIFACTS', '.')) / 'network-report.json').write_text(json.dumps(REPORT, indent=2) + '\n')
    for name in NAMES:
        subprocess.run(['docker', 'rm', '-f', name], capture_output=True, check=False)
    subprocess.run(['docker', 'network', 'rm', NAME], capture_output=True, check=False)
