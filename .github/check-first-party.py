#!/usr/bin/env python3
"""Require main declarations and one resolved revision per first-party crate."""
import re
import argparse
import json
import os
import subprocess
import tomllib
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

FIRST_PARTY = re.compile(r"^(?:git\+)?https://(?:github\.com/(?:corbet-(?:foss|libs)|cmtymeet)|git\.corbet\.ch/(?:corbet-(?:foss|libs|libre|fsl)|cmty(?:meet|mt)))/")
SHA = re.compile(r"^[0-9a-f]{40}$")


def check_lock(packages):
    names = {p['name'] for p in packages if FIRST_PARTY.match((p.get('source') or ''))}
    for name in names:
        entries = [p for p in packages if p['name'] == name]
        if len(entries) != 1:
            raise ValueError(f'Duplicate first-party crate: {name}')
        source = urlsplit(entries[0]['source'].removeprefix('git+'))
        query = parse_qs(source.query, keep_blank_values=True)
        if not SHA.fullmatch(source.fragment):
            raise ValueError(f'Missing resolved revision for {name}')
        if query != {'branch': ['main']}:
            raise ValueError(f'Invalid first-party source selector for {name}')


def check_metadata(value):
    if value.get('version') != 1 or not value.get('packages'):
        raise ValueError('Missing original Cargo metadata graph')
    packages = value['packages']
    identities = {p['id'] for p in packages}
    if len(identities) != len(packages):
        raise ValueError('Duplicate Cargo package identity')
    if not value.get('workspace_members') or not set(value['workspace_members']) <= identities:
        raise ValueError('Missing actual workspace package')
    nodes = value.get('resolve', {}).get('nodes', [])
    if {n['id'] for n in nodes} != identities:
        raise ValueError('Incomplete resolved Cargo graph')
    check_lock(packages)


def check_manifest(value):
    if isinstance(value, dict):
        if FIRST_PARTY.match(value.get('git', '')):
            if value.get('branch') != 'main' or {'rev', 'tag'}.intersection(value):
                raise ValueError('First-party dependency must declare branch = "main"')
        for item in value.values():
            check_manifest(item)
    elif isinstance(value, list):
        for item in value:
            check_manifest(item)


def check_layout(paths):
    # The resolver artifact cannot substitute for a committed input snapshot.
    if 'Cargo.toml' in paths and 'Cargo.lock' not in paths:
        raise ValueError('Root Cargo workspace requires a committed Cargo.lock')


def rejects(function, value):
    try:
        function(value)
    except ValueError:
        return
    raise AssertionError(f'Invalid input accepted: {value!r}')


def self_test():
    check_layout(['Cargo.toml', 'Cargo.lock'])
    check_layout([])
    rejects(check_layout, ['Cargo.toml'])
    rejects(check_layout, ['Cargo.toml', 'nested/Cargo.lock'])
    repo = 'https://github.com/corbet-foss/example'
    source = 'git+' + repo + '?branch=main#' + 'a' * 40
    package = {'name': 'example', 'source': source}
    check_lock([package])
    check_lock([{'name': 'local', 'source': None}])
    metadata = {'version': 1, 'packages': [dict(package, id='package')],
                'workspace_members': ['package'], 'resolve': {'nodes': [{'id': 'package'}]}}
    check_metadata(metadata)
    rejects(check_metadata, {})
    rejects(check_metadata, dict(metadata, resolve={'nodes': []}))
    rejects(check_metadata, dict(metadata, workspace_members=['unknown']))
    rejects(check_metadata, dict(metadata, packages=metadata['packages'] * 2))
    rejects(check_metadata, dict(metadata, packages=[dict(package, id='package', source=source.replace('main', 'wrong'))]))
    rejects(check_lock, [dict(package, source='git+' + repo + '?rev=' + 'a' * 40 + '#' + 'a' * 40)])
    for packages in ([package, package], [package, {'name': 'example'}],
                     [package, dict(package, source=source[:-1] + 'b')],
                     [dict(package, source=source.replace('main', 'develop'))],
                     [dict(package, source=source.replace('branch=main', 'tag=v1'))],
                     [dict(package, source=source.replace('branch=main', 'rev=' + 'b' * 40))],
                     [dict(package, source=source.replace('#' + 'a' * 40, '#short'))],
                     [dict(package, source=source.replace('branch=main', 'branch=main&branch=main'))]):
        rejects(check_lock, packages)
    for declaration in ({'git': repo}, {'git': repo, 'rev': 'a' * 40},
                        {'git': repo, 'branch': 'other'},
                        {'git': repo, 'branch': 'main', 'rev': 'a' * 40},
                        {'git': repo, 'branch': 'main', 'tag': 'v1'}):
        rejects(check_manifest, {'target': {'cfg(wasm)': {'dependencies': {'alias': declaration}}}})
    check_manifest({'workspace': {'dependencies': {'alias': {'git': repo, 'package': 'example', 'branch': 'main'}}}})


def check_first_party_orgs():
    """Every current owner resolves on the canonical forge; github.com keeps its former owners."""
    for owner in ('corbet-foss', 'corbet-libs', 'corbet-libre', 'corbet-fsl',
                  'cmtymeet', 'cmtymt'):
        url = f'https://git.corbet.ch/{owner}/example'
        if not FIRST_PARTY.match(url):
            raise AssertionError(f'First-party owner rejected: {url}')
    for url in ('https://git.corbet.ch.evil.test/corbet-libre/example',
                'https://user@git.corbet.ch/corbet-libre/example',
                'https://git.corbet.ch:443/corbet-libre/example',
                'https://git.corbet.ch/corbet-libre.evil/example',
                'https://github.com/corbet-libre/example',
                'https://github.com/corbet-fsl/example',
                'https://github.com/cmtymt/example'):
        if FIRST_PARTY.match(url):
            raise AssertionError(f'Invalid first-party owner accepted: {url}')

if __name__ == '__main__':
    check_first_party_orgs()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--archive', action='store_true')
    parser.add_argument('--self-test', action='store_true')
    parser.add_argument('--metadata', type=Path)
    args = parser.parse_args()
    self_test()
    if args.metadata:
        check_metadata(json.loads(args.metadata.read_text()))
    if not args.self_test:
        if args.archive:
            # The executor has verified a committed source archive. It intentionally
            # contains no .git directory; inspect its source files before resolution.
            paths = []
            for root, directories, files in os.walk('.'):
                directories[:] = [d for d in directories if d not in ('.git', 'target')]
                paths.extend(str(Path(root) / name) for name in files)
        else:
            paths = subprocess.check_output(['git', 'ls-files', '-z'], text=True).split('\0')
        check_layout(paths)
        for name in paths:
            path = Path(name)
            if path.name == 'Cargo.toml':
                check_manifest(tomllib.loads(path.read_text()))
            elif path.name == 'Cargo.lock':
                check_lock(tomllib.loads(path.read_text())['package'])
        print('First-party declarations follow main; locked crate revisions are unique')
