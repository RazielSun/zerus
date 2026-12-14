#!/usr/bin/env python3
"""Select additive PR coverage. Other runs retain their explicit platform matrix."""
import os
from pathlib import Path
import re
import subprocess


PLATFORMS = ('linux', 'arch', 'macos', 'windows', 'ios')
COMPONENTS = ('quick', 'client_core', 'client_frontend', 'relay', 'connector', 'android')
FULL = frozenset((*PLATFORMS, *COMPONENTS))
# Only the server feature in services/mobile/relay/src/lib.rs uses these.
# The other modules can be consumed by the connector or directly by hgs.
SERVER_MODULES = frozenset(('config', 'db', 'http', 'notification_highwater', 'push', 'registry', 'store', 'test_backend'))


def affected(path):
    if (not path or '\\' in path or any(ord(char) < 32 or ord(char) == 127 for char in path)
            or any(part in ('', '.', '..') for part in path.split('/'))):
        return FULL
    # Never infer documentation from an extension alone. Some Markdown is
    # compiled into hgs, and license inputs ship in the platform packages.
    if path in ('README.md', 'CONTRIBUTING.md', 'AGENTS.md', 'CLAUDE.md', 'SECURITY.md') or (
            path.startswith('docs/') and not path.startswith('docs/licenses/') and path.endswith('.md')):
        return set()
    # The Rust team worktree tests compile NewTeam.tsx into hgs. Keep the
    # webview entry point, IPC types, bindings, fixtures and translations
    # with native coverage as well.
    if path in ('client/src/ui/teams/NewTeam.tsx', 'client/src/main.tsx',
                'client/src/bridge.ts', 'client/src/types.ts'):
        return FULL
    if path.startswith('client/src/') and path.endswith(('.ts', '.tsx', '.css')):
        return {'client_frontend'}
    # Both desktop Rust and the replica crates consume Android test vectors.
    if (path.startswith('mobile/android/') and '/src/test/resources/' not in path
            and path.endswith(('.kt', '.kts', '.xml', '.properties', '.pro', '.png'))):
        return {'android'}
    if path.startswith('mobile/ios/') and path.endswith((
            '.swift', '.xcconfig', '.xcscheme', '.xcstrings', '.xcprivacy', '.plist',
            '.entitlements', '.pbxproj', '.png')):
        return {'ios'}
    if path.startswith('services/mobile/relay/'):
        relative = path.removeprefix('services/mobile/relay/')
        server_module = (relative.startswith('src/') and relative.endswith('.rs')
                         and relative[4:-3].split('/')[0] in SERVER_MODULES)
        if (server_module or relative in ('src/main.rs', 'src/postgres.sql', 'src/sqlite.sql')
                or relative.startswith('tests/') and relative.endswith(('.rs', '.sql', '.py'))):
            return {'relay'}
    if path.startswith('packaging/windows/'):
        return {'windows'}
    if path.startswith('packaging/macos/'):
        return {'macos'}
    if path.startswith('tray/'):
        return FULL - {'ios'}
    return FULL


def pr_coverage(paths):
    if not paths:
        return FULL
    chosen = set()
    for path in paths:
        chosen.update(affected(path))
        if chosen == FULL:
            break
    return chosen


def changed_paths(base, head):
    if not all(re.fullmatch('[0-9a-f]{40}', value or '') for value in (base, head)):
        raise ValueError('Unknown PR revisions')
    ancestor = subprocess.check_output(['git', 'merge-base', '--all', base, head], timeout=30, text=True).strip()
    if not re.fullmatch('[0-9a-f]{40}', ancestor):
        raise ValueError('Unknown or ambiguous merge base')
    # Treat a move as a deletion and an addition, even across components.
    raw = subprocess.check_output(['git', 'diff', '--no-renames', '--name-only', '-z', ancestor, head, '--'], timeout=30)
    if len(raw) > 2 * 1024**2 or raw and not raw.endswith(b'\0'):
        raise ValueError('Unknown bounded PR inventory')
    paths = raw[:-1].decode('utf-8').split('\0') if raw else []
    if len(paths) > 10000:
        raise ValueError('PR inventory exceeds bounds')
    return paths


def native_bridge_changed(paths, base, head):
    # Also inspect the original side of a deletion or rename, and the merge
    # checkout. Pathspecs are fixed. No PR filenames become command arguments.
    if not all(re.fullmatch('[0-9a-f]{40}', value or '') for value in (base, head)):
        raise ValueError('Unknown PR revisions')
    found = subprocess.run(
        ['git', 'grep', '-azlF', '--no-textconv', '-e', '@tauri-apps/', '-e', '__TAURI',
         base, head, 'HEAD', '--', 'client/src'], timeout=30, stdout=subprocess.PIPE)
    if found.returncode == 1 and not found.stdout:
        return False
    found.check_returncode()
    if len(found.stdout) > 2 * 1024**2 or not found.stdout.endswith(b'\0'):
        raise ValueError('Unknown native bridge inventory')
    changed = set(paths)
    for row in found.stdout[:-1].decode('utf-8').split('\0'):
        revision, _, path = row.partition(':')
        if revision not in (base, head, 'HEAD') or not path.startswith('client/src/'):
            raise ValueError('Malformed native bridge inventory')
        if path in changed:
            return True
    return False


def select(env):
    def flag(name):
        if env.get(name) not in ('true', 'false'):
            raise ValueError('Explicit boolean coverage required: ' + name)
        return env[name] == 'true'

    requested = {name for name in PLATFORMS if flag('RUN_' + name.upper())}
    filter_pr = flag('FILTER_PR_PLATFORMS')
    if flag('FAST_ONLY'):
        if (env.get('EVENT_NAME') != 'push' or env.get('GITHUB_REPOSITORY') != 'ufna/zerus'
                or env.get('GITHUB_REF') != 'refs/heads/main' or filter_pr or requested):
            raise ValueError('Fast-only checks require a main push without a requested matrix')
        chosen = set()
    elif filter_pr:
        if env.get('EVENT_NAME') != 'pull_request':
            raise ValueError('Path selection is only for PR checks')
        try:
            base, head = env.get('PR_BASE'), env.get('PR_HEAD')
            paths = changed_paths(base, head)
            chosen = pr_coverage(paths)
            if chosen != FULL and 'client_frontend' in chosen and native_bridge_changed(paths, base, head):
                chosen = FULL
        except (OSError, ValueError, UnicodeError, subprocess.SubprocessError):
            chosen = FULL
            print('PR inventory unavailable. Retaining full coverage.')
    else:
        chosen = set(COMPONENTS)
    return {'run_' + name: name in requested or name in chosen for name in (*PLATFORMS, *COMPONENTS)}


def main():
    chosen = select(os.environ)
    with Path(os.environ['GITHUB_OUTPUT']).open('a') as out:
        for key, enabled in chosen.items():
            out.write(f'{key}={str(enabled).lower()}\n')
    with Path(os.environ['GITHUB_STEP_SUMMARY']).open('a') as out:
        out.write('### CI coverage\n\nFast source, privacy and workflow checks always run.\n\n')
        for key, enabled in chosen.items():
            out.write(f'- {key}: {str(enabled).lower()}\n')


if __name__ == '__main__':
    main()
