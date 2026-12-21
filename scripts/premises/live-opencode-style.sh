#!/bin/sh
# C6: observe actual OpenCode 2.4.3 model requests from the generated style hook.
# Usage: [OPENCODE_BIN=/absolute/path/to/opencode] sh scripts/premises/live-opencode-style.sh [proxy|native|proxy-project]
# With no argument, observe all three cases. Keep raw evidence in the disposable run directory.
# Only the loopback interface exists. No real HOME, agent service, auth store or model API is mounted.
set -eu
W=$(CDPATH='' cd -- "$(dirname "$0")/../.." && pwd)
OC=$(realpath "${OPENCODE_BIN:-$(command -v opencode)}")
[ -x "$OC" ]
for tool in bwrap python3 timeout; do command -v "$tool" >/dev/null; done
case ${1:-all} in
  all) cases='proxy native proxy-project' ;;
  proxy|native|proxy-project) cases=$1 ;;
  *) printf '%s\n' 'Expected proxy, native or proxy-project' >&2; exit 2 ;;
esac
R=$(mktemp -d /tmp/zygo-opencode-style.XXXXXX)
printf 'Evidence directory: %s\n' "$R"
bwrap --unshare-net --unshare-pid --die-with-parent --clearenv \
  --setenv PATH /usr/bin:/bin --ro-bind /usr /usr \
  --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib /lib64 \
  --proc /proc --dev /dev --tmpfs /tmp --dir /home \
  --bind "$R" /probe --ro-bind "$OC" /probe/opencode \
  --ro-bind "$W/scripts/premises" /premises \
  --ro-bind "$W/crates/zygo-launch/src/client/opencode/opencode-plugin.js" /hook.js \
  --ro-bind "$W/fixtures/opencode/style-retention.json" /expected.json \
  --chdir /probe -- /usr/bin/python3 -I - $cases <<'PY'
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

P = Path('/probe')
PREM = Path('/premises')
sys.path.insert(0, str(PREM / 'opencode'))
from v2_probe import config, summary

STYLE = 'Style marker.\n'
CODING = 'You are an AI agent running in OpenCode, a coding agent harness.'
PROJECT = 'C6 project instructions marker.'
KEY = 'c6-disposable-dummy-key'


def rules(root):
    # The child sequence and summary reply from run-opencode.sh.
    path = root / 'rules.json'
    for prefix, trigger, steps in [
        ('pv4p', 'tracer-v2-pv4-parent', [
            {'tool': 'subagent', 'input': {'agent': 'zygo-code', 'description': 'pv4 child', 'prompt': 'tracer-v2-pv4-kid'}},
            {'text': 'pv4 parent done'}]),
        ('pv4k', 'tracer-v2-pv4-kid', [
            {'tool': 'shell', 'input': {'command': 'echo tracer-v2-pv4-kid-tool', 'description': 'echo'}},
            {'text': 'kid done'}]),
    ]:
        spec = root / (prefix + '.json')
        spec.write_text(json.dumps({'trigger': trigger, 'extra': {'body': '"tools"'}, 'steps': steps}))
        subprocess.run([sys.executable, '-I', str(PREM / 'steps.py'), str(root), prefix, str(path), str(spec)], check=True)
    sse = root / 'summary.sse'
    with sse.open('w') as out:
        subprocess.run([sys.executable, '-I', str(PREM / 'sse.py'), 'text', summary()], check=True, stdout=out)
    rs = json.loads(path.read_text())
    rs.insert(0, {'name': 'summary', 'sse': str(sse), 'last': 'You MUST summarize'})
    path.write_text(json.dumps(rs))
    return path


def setup(root, url, provider, style, project):
    for name in ('home', 'config', 'data', 'cache', 'state', 'tmp', 'work', 'plugin'):
        (root / name).mkdir(parents=True)
    if project:
        (root / 'work/AGENTS.md').write_text(PROJECT + '\n')
    # Exact JSON substitutions in OpenCode::build. The callback only records calls and returns no text.
    callback = root / 'callback'
    log = root / 'callback.log'
    callback.write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >> {log}\n/bin/cat >> {log}\nprintf "\\n" >> {log}\n')
    callback.chmod(0o700)
    source = Path('/hook.js').read_text()
    (root / 'plugin/index.js').write_text(source.replace('__ZYGO_PATH__', json.dumps(str(callback)), 1)
                                       .replace('__ZYGO_STYLE__', json.dumps(style), 1))
    cfg = config('native', url, str(P), str(PREM), KEY)
    cfg.pop('mcp'); cfg.pop('commands')
    if provider != 'zygo':
        cfg = json.loads(json.dumps(cfg).replace('zygo/', provider + '/'))
        cfg['providers'][provider] = cfg['providers'].pop('zygo')
        cfg['providers'][provider]['name'] = provider
        cfg['policies'][1]['resource'] = provider
    cfg['plugins'] = [str(root / 'plugin')]
    (root / 'config.json').write_text(json.dumps(cfg, indent=2))
    env = {'PATH': '/usr/bin:/bin', 'HOME': str(root / 'home'), 'TMPDIR': str(root / 'tmp'),
           'TERM': 'dumb', 'OPENCODE_DISABLE_AUTOUPDATE': '1', 'OPENCODE_DISABLE_MODELS_FETCH': '1',
           'OPENCODE_CONFIG_CONTENT': json.dumps(cfg), 'HTTP_PROXY': url, 'HTTPS_PROXY': url,
           'ALL_PROXY': url, 'NO_PROXY': '127.0.0.1,localhost'}
    for name in ('config', 'data', 'cache', 'state'):
        env['XDG_' + name.upper() + '_HOME'] = str(root / name)
    if provider != 'zygo':
        (root / 'view.json').write_text('{"transport":"local-only"}')
        env['ZYGO_SESSION_DIR'] = str(root)
    return env


def command(root, env, label, args):
    out = root / (label + '.out')
    start = time.monotonic()
    with out.open('w') as f:
        rc = subprocess.run(['/usr/bin/timeout', '-k', '0.2s', '9s', '/probe/opencode', *args],
                            cwd=root / 'work', env=env, stdin=subprocess.DEVNULL,
                            stdout=f, stderr=subprocess.STDOUT).returncode
    print(label, 'exit', rc, 'seconds', round(time.monotonic() - start, 2), flush=True)
    if rc:
        raise SystemExit(f'{label}: native command failed; see {out}')
    return out.read_text()


def classify(path, label):
    # Classify by request payload, not arrival order (child and parent run concurrently).
    r = json.loads(path.read_text())
    b = r['body']; messages = b['messages']; last = json.dumps(messages[-1]); system = json.dumps(b.get('system', []))
    model = b['model']; reply = r['reply']
    if model == 'read': case = 'parent_title' if 'tracer-v2-pv4-parent' in last else 'title'
    elif reply == 'summary': case = 'compaction'
    elif model == 'code': case = 'child_tool' if reply == 'pv4k-01' else 'child'
    elif 'tracer-c6-after-compact' in last: case = 'after_compaction'
    elif 'tracer-c6-resume' in last: case = 'resume'
    elif 'pv4p-00' == reply: case = 'parent_start'
    elif 'pv4p-01' == reply: case = 'parent_tool'
    elif 'background-result' in last: case = 'parent_after_child'
    else: case = 'startup'
    identity = re.search(r'- Provider ID: (\w+)', system)
    return label + '/' + case, {
        'model': model, 'provider_id': identity.group(1) if identity else None,
        'style_count': system.count(STYLE.strip()), 'coding_count': system.count(CODING),
        'project_count': system.count(PROJECT), 'child_instruction_count': system.count('tracer-v2-native-agent-prompt'),
        'summary_in_history': 'tracer-v2-summary objective' in json.dumps(messages),
    }


def validate(report, provider, project, lifecycle):
    expected = {'named/title', 'none/title', 'named/startup', 'none/startup'}
    if lifecycle:
        expected.update('named/' + c for c in ('resume', 'child', 'child_tool', 'parent_title', 'parent_start',
                                               'parent_tool', 'parent_after_child', 'compaction', 'after_compaction'))
    assert report.keys() == expected, sorted(report)
    for name, row in report.items():
        main = row['model'] == 'lead'
        child = row['model'] == 'code'
        assert row['style_count'] == int(main and name.startswith('named/')), (name, row)
        if main or child:
            assert row['provider_id'] == provider, (name, row)
            assert row['project_count'] == int(project), (name, row)
        if main:
            assert row['coding_count'] == 1, (name, row)
        if child:
            assert row['child_instruction_count'] == 1, (name, row)
    if lifecycle:
        assert report['named/after_compaction']['summary_in_history']


def observe(root, provider, project, lifecycle):
    rec = root / 'rec'
    root.mkdir()
    port = root / 'port'
    mock = subprocess.Popen([sys.executable, '-I', str(PREM / 'mock_upstream.py'), '--dir', str(rec),
                             '--port-file', str(port), '--rules', str(rules(root))],
                            env={**os.environ, 'MOCK_KEY': KEY}, stdout=(root / 'mock.log').open('w'),
                            stderr=subprocess.STDOUT)
    cases = {}
    try:
        for _ in range(100):
            if port.exists(): break
            time.sleep(.02)
        url = 'http://127.0.0.1:' + port.read_text().strip()
        for label, style in [('named', STYLE), ('none', None)]:
            run = root / label
            env = setup(run, url, provider, style, project)
            version = command(run, env, 'version', ['--version']) if label == 'named' else None
            if version is not None and version.strip() != 'opencode v2.4.3':
                raise SystemExit('Expected OpenCode v2.4.3: ' + version)
            args = ['run', '--standalone', '--format', 'json']
            result = command(run, env, label, args + ['tracer-c6-' + label])
            sid = next(json.loads(line)['sessionID'] for line in result.splitlines() if line.startswith('{'))
            if label == 'named' and lifecycle:
                command(run, env, 'resume', args + ['--session', sid, 'tracer-c6-resume'])
                command(run, env, 'child', args + ['--auto', 'tracer-v2-pv4-parent start'])
                command(run, env, 'compact', ['api', '--standalone', 'POST', '/api/session/' + sid + '/compact', '--data', '{}'])
                command(run, env, 'after-compact', args + ['--session', sid, 'tracer-c6-after-compact'])
                assert 'hook pre-compact ' in (run / 'callback.log').read_text()
            # Classify by the actual request payload, not arrival order (child and parent run concurrently).
            for path in sorted(rec.glob('*.json')):
                if path in cases: continue
                cases[path] = classify(path, label)
        assert not (rec / 'connect.txt').exists() or not (rec / 'connect.txt').read_text()
    finally:
        mock.terminate(); mock.wait(timeout=1)
    report = dict(cases.values())
    assert len(report) == len(cases), 'Unexpected duplicate request classification'
    validate(report, provider, project, lifecycle)
    return report


(P / 'sess dir').mkdir()
(P / 'sess dir/token').write_text(KEY)
results = {}
expected = json.loads(Path('/expected.json').read_text())['observations']
for case in sys.argv[1:]:
    results[case] = observe(P / case, 'native' if case == 'native' else 'zygo', case != 'proxy', True)
    (P / 'observations.json').write_text(json.dumps(results, indent=2, sort_keys=True) + '\n')
    assert results[case] == expected[case], f'{case}: observations differ from fixture'
    print(f'{case}: {len(results[case])} requests match the fixture', flush=True)
PY
