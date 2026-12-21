#!/bin/sh
# C5: observe native main and child instructions on startup, resume and auto-compaction.
# Usage: [C5_CLAUDE=/absolute/path/to/claude] sh scripts/premises/live-claude-style.sh
# Prefer the pinned executable in the native install's versions folder; else use claude on PATH.
# This is a native-client premise, not a run of the zygo proxy or real authentication. The two
# configurations reproduce the native transport settings (proxy key helper/role aliases/gateway
# headers versus direct endpoint/key). Both go to the same local recorder. No real project or login
# store is mounted. The only writes are in a disposable tmpfs. Only reduced evidence goes to stdout.
# Linux user/network namespaces and bubblewrap are required. No fallback to an unisolated client.
# Each invocation has a 9 s limit, the whole run 150 s. Exit 2: unavailable premise or a non-pin
# version; exit 1: expected observations missing; exit 0: observed on the pinned version with mock auth.
#
# Prior disposable probe (2026-12-20 20:05 PST, Claude Code 2.1.353, pin 2.1.332):
# 12 invocations, 56 recorded messages, 3.14 s total native invocation time, max 0.38 s.
# In both configurations, at startup/resume/after auto-compaction: named style 1 main / 0 child;
# none (default over a stale selector) 0 / 0; project marker 1 per request throughout.
# Main native compact_boundary pre/post tokens (mock usage, real native compaction):
# direct named 1000208/2887, direct none 1000173/2829;
# proxy named 1000208/2872, proxy none 1000173/2813.
# Proxy child compaction header auto; direct child summary and message count 5 -> 2, no header.
# Sampled coding lines matched named/none at startup, and line counts were stable by request type.
# This is NOT evidence for 2.1.332 or live authentication. This script reproduces the probe;
# its source has not itself been re-run on the installed version (the bounded prior run suffices).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd -P)
PIN=$(sed -n 's/^ *min_version: "\([0-9.]*\)",.*/\1/p' "$HERE/../../crates/zygo-core/src/client/claude_code.rs")
not_run() { printf 'C5: not run: %s\n' "$1" >&2; exit 2; }
[ -n "$PIN" ] || not_run 'no pinned minimum'
[ "$(uname -s)" = Linux ] || not_run 'Linux namespaces required'
for tool in unshare bwrap ip timeout python3 realpath; do
  command -v "$tool" >/dev/null 2>&1 || not_run "no $tool"
done
CLAUDE=${C5_CLAUDE:-}
if [ -z "$CLAUDE" ]; then
  if [ -x "${HOME:-/nonexistent}/.local/share/claude/versions/$PIN" ]; then
    CLAUDE="$HOME/.local/share/claude/versions/$PIN"
  else
    CLAUDE=$(command -v claude || true)
  fi
fi
[ -n "$CLAUDE" ] && [ -x "$CLAUDE" ] || not_run 'no native Claude executable'
CLAUDE=$(realpath "$CLAUDE")
unshare -rn true 2>/dev/null || not_run 'cannot make user and network namespace'
# Bring loopback up before bwrap drops network administration rights. bwrap preserves this network
# namespace but creates the other namespaces, without the real HOME, /run, /etc or repository.
exec env -i PATH=/usr/bin:/bin timeout -k 1 150 unshare -rn sh -c '
  ip link set lo up || exit 2
  exec "$@"
' sh bwrap --unshare-all --share-net --die-with-parent --new-session --clearenv \
  --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib /lib64 \
  --proc /proc --dev /dev --tmpfs /tmp --dir /etc --dir /native \
  --ro-bind "$CLAUDE" /native/claude \
  --ro-bind "$HERE/mock_upstream.py" /native/mock_upstream.py \
  --ro-bind "$HERE/sse.py" /native/sse.py \
  --chdir /tmp --setenv PATH /usr/bin:/bin --setenv HOME /tmp \
  -- python3 -I - "$PIN" <<'PY'
import json
import pathlib
import re
import subprocess
import sys
import time
import uuid

P = pathlib.Path
PIN = sys.argv[1]
CLAUDE = '/native/claude'
KEY = 'dummy-key'
STYLE = 'C5_STYLE_MARKER_7F3A'
PROJECT = 'C5_PROJECT_MARKER_7F3A'
FULL = dict(input_tokens=1000, cache_creation_input_tokens=0,
            cache_read_input_tokens=999000, output_tokens=5)


def write(path, obj):
    path.write_text(json.dumps(obj))


def texts(obj):
    if isinstance(obj, str):
        return [obj]
    if isinstance(obj, list):
        return [t for v in obj for t in texts(v)]
    if isinstance(obj, dict):
        return texts(obj.get('text', [])) + texts(obj.get('content', []))
    return []


def sse(folder, name, kind, args, high=False):
    cmd = ['python3', '-I', '/native/sse.py', kind, *args]
    if high:
        cmd += ['--usage', json.dumps(FULL), '--iterations']
    with (folder / name).open('w') as f:
        subprocess.run(cmd, stdout=f, check=True, timeout=1)


def setup(transport, choice):
    r = P('/tmp') / (transport + '-' + choice)
    h, repo = r / 'home', r / 'repo'
    (h / '.claude').mkdir(parents=True)
    repo.mkdir()
    (repo / 'CLAUDE.md').write_text(PROJECT + '\n')
    write(h / '.claude/.claude.json', dict(
        hasCompletedOnboarding=True, numStartups=5, theme='dark',
        customApiKeyResponses=dict(approved=[KEY], rejected=[]),
        projects={str(repo): dict(hasTrustDialogAccepted=True, hasCompletedProjectOnboarding=True)}))
    plug = r / 'plugins/c5-plugin'
    (plug / '.claude-plugin').mkdir(parents=True)
    (plug / 'output-styles').mkdir()
    write(plug / '.claude-plugin/plugin.json', dict(
        name='c5-plugin', version='0.0.1', description='Disposable C5 probe'))
    (plug / 'output-styles/c5-style.md').write_text(
        '---\nname: c5-style\ndescription: C5 fixture style\nkeep-coding-instructions: true\n---\n' + STYLE + '\n')
    if choice == 'none':
        write(h / '.claude/settings.json', dict(outputStyle='c5-plugin:c5-style'))
    env = dict(PATH='/usr/bin:/bin', HOME=str(h), CLAUDE_CONFIG_DIR=str(h / '.claude'),
               XDG_CONFIG_HOME=str(h / '.config'), XDG_DATA_HOME=str(h / '.local/share'),
               XDG_CACHE_HOME=str(h / '.cache'), DISABLE_AUTOUPDATER='1',
               CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC='1', CLAUDE_CODE_DISABLE_AGENT_VIEW='1',
               TERM='xterm-256color', GIT_CONFIG_GLOBAL='/dev/null', GIT_CONFIG_NOSYSTEM='1')
    return r, repo, env


def settings(transport, choice, url, base_env):
    env = dict(base_env)
    cfg = dict(outputStyle='c5-plugin:c5-style' if choice == 'named' else 'default',
               autoMemoryEnabled=False, disableAllHooks=True)
    model = 'claude-opus-5-5'
    if transport == 'proxy':
        cfg.update(apiKeyHelper='printf dummy-key', model='lead', availableModels=['lead', 'code'],
                   modelPicker=dict(options=[dict(model=a, label=a, behavesAs=model) for a in ['lead', 'code']]),
                   env=dict(ANTHROPIC_BASE_URL=url + '/anthropic', ANTHROPIC_MODEL='lead',
                            ANTHROPIC_DEFAULT_OPUS_MODEL='lead', ANTHROPIC_DEFAULT_SONNET_MODEL='code',
                            ANTHROPIC_DEFAULT_HAIKU_MODEL='code', ANTHROPIC_DEFAULT_FABLE_MODEL='lead',
                            CLAUDE_CODE_SUBAGENT_MODEL='code', CLAUDE_CODE_GATEWAY_HINT_HEADERS='1',
                            ANTHROPIC_CUSTOM_HEADERS='X-Zygo-Session: c5-probe',
                            DISABLE_LOGIN_COMMAND='1', DISABLE_LOGOUT_COMMAND='1'))
        model = 'lead'
    else:
        env.update(ANTHROPIC_BASE_URL=url, ANTHROPIC_API_KEY=KEY)
    return cfg, env, model


def rules(folder, phase, prompt):
    child = 'C5_CHILD_' + phase.upper()
    sse(folder, 'dispatch.sse', 'tool', ['Agent', 'toolu_c5_agent_' + phase, json.dumps(dict(
        description='C5 child check', prompt=child, subagent_type='general-purpose', run_in_background=False))],
        phase == 'compact')
    sse(folder, 'child.sse', 'tool', ['Bash', 'toolu_c5_bash_' + phase, json.dumps(dict(
        command='printf c5-probe', description='Print fixture'))], phase == 'compact')
    rs = [dict(name='dispatch', last=prompt, no_header=['x-claude-code-compaction', 'x-claude-code-agent-id'],
               times=1, sse='dispatch.sse'),
          dict(name='child', last=child, no_header=['x-claude-code-compaction'], times=1, sse='child.sse')]
    if phase == 'compact':
        # Direct mode does not necessarily send the gateway compaction header. Match the native
        # summary request's last non-system message too, as in the prior detailed probe.
        sse(folder, 'summary.sse', 'text', ['<analysis>Disposable probe summary.</analysis>\n'
                                           '<summary>Disposable probe summary.</summary>'])
        rs.insert(0, dict(name='summary-explicit', sse='summary.sse',
                          last='(?i)(?:create a detailed summary|summarize the conversation|summary of the conversation|summarize this conversation)'))
    write(folder / 'rules.json', rs)


def observe(rec, stdout, sid, transport, choice, phase):
    boundary = result = False
    for line in stdout.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get('type') == 'result':
            result = not event.get('is_error') and event.get('session_id') == sid
            print('  result', event.get('subtype'), 'same-session', event.get('session_id') == sid)
        if event.get('type') == 'system' and event.get('subtype') == 'compact_boundary':
            meta = event.get('compact_metadata') or {}
            boundary = (meta.get('trigger') == 'auto' and event.get('session_id') == sid
                        and event.get('parent_tool_use_id') is None)
            print('  native compact_boundary', meta.get('trigger'), meta.get('pre_tokens'), meta.get('post_tokens'))
    ok = result and not (rec / 'ABORT').exists()
    counts = {False: [], True: []}
    samples = {}
    for path in sorted(rec.glob('[0-9]*.json')):
        r = json.loads(path.read_text())
        body, hdr = r.get('body') or {}, r.get('headers') or {}
        if not isinstance(body, dict) or 'messages' not in body:
            continue
        child = bool(hdr.get('x-claude-code-agent-id'))
        messages = body['messages']
        system = '\n'.join(texts(body.get('system', [])) + [
            t for m in messages if m.get('role') == 'system' for t in texts(m.get('content', []))])
        other = '\n'.join(t for m in messages if m.get('role') != 'system' for t in texts(m.get('content', [])))
        coding = [line for line in system.splitlines()
                  if re.search(r'(?i)\b(code|coding|software|programming|implementation|bug|tests?|files?)\b', line)]
        # Reduce to counts and two fixed, previously observed coding lines; never emit raw prompts.
        sample = ('ALWAYS prefer editing an existing file to creating a new one.' if child
                  else 'Reference code as `file_path:line_number`')
        counts[child].append((len(messages), r.get('reply'), hdr.get('x-claude-code-compaction')))
        samples.setdefault(child, len(coding))
        expected = int(choice == 'named' and not child)
        ok &= (system.count(STYLE) == expected and other.count(STYLE) == 0
               and system.count(PROJECT) + other.count(PROJECT) == 1 and r.get('credential') == 'primary')
        print(' ', path.stem, r.get('path'), 'model', body.get('model'), 'class', hdr.get('x-claude-code-request-class'),
              'child', child, 'compact', hdr.get('x-claude-code-compaction'), 'reply', r.get('reply'),
              'style system/other', system.count(STYLE), other.count(STYLE),
              'project system/other', system.count(PROJECT), other.count(PROJECT),
              'messages', len(messages), 'coding-lines', len(coding), 'sample-coding-line', sample in system)
    ok &= bool(counts[False] and counts[True])
    if phase == 'compact':
        # Require a real main compact event and a child summary request followed by reduced history.
        child_compact = any((reply in ('summary-explicit', 'default-summary') or flag == 'auto')
                            and any(n < size for n, _, _ in counts[True][i + 1:])
                            for i, (size, reply, flag) in enumerate(counts[True]))
        main_reduced = any(n < counts[False][0][0] for n, _, _ in counts[False][1:]) if counts[False] else False
        print('  main reduced', main_reduced, 'child summary then reduced', child_compact)
        ok &= boundary and main_reduced and child_compact
    return ok, samples


def probe(r, repo, base_env, sid, transport, choice, phase):
    d = r / phase
    rec = d / 'rec'
    rec.mkdir(parents=True)
    prompt = 'C5_MAIN_' + phase.upper()
    rules(d, phase, prompt)
    mock = subprocess.Popen(['python3', '-I', '/native/mock_upstream.py', '--dir', str(rec),
                             '--rules', str(d / 'rules.json'), '--port-file', str(d / 'port')],
                            env=dict(PATH='/usr/bin:/bin', MOCK_KEY=KEY),
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(50):
            if (d / 'port').exists():
                break
            time.sleep(.02)
        if not (d / 'port').exists():
            print('  mock did not start')
            return False, {}
        cfg, env, model = settings(transport, choice, 'http://127.0.0.1:' + (d / 'port').read_text().strip(), base_env)
        write(d / 'settings.json', cfg)
        args = ['-p', prompt, '--model', model, '--plugin-dir', str(r / 'plugins'), '--settings', str(d / 'settings.json'),
                '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}', '--allowedTools', 'Agent',
                'Bash(printf c5-probe)', '--output-format', 'stream-json', '--verbose',
                '--session-id' if phase == 'startup' else '--resume', sid]
        start = time.monotonic()
        try:
            p = subprocess.run(['timeout', '-k', '.5', '8.5', CLAUDE, *args], env=env, cwd=repo,
                               stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=9.5)
        except subprocess.TimeoutExpired:
            print('  native invocation timed out')
            return False, {}
        print('CASE', transport, choice, phase, 'exit', p.returncode, 'seconds', round(time.monotonic() - start, 2),
              'abort', (rec / 'ABORT').exists(), flush=True)
        ok, samples = observe(rec, p.stdout, sid, transport, choice, phase)
        return p.returncode == 0 and ok, samples
    finally:
        mock.terminate()
        mock.wait(timeout=1)


version = subprocess.check_output([CLAUDE, '--version'], text=True, timeout=5).strip()
print('C5 native version:', version, 'pinned minimum:', PIN, flush=True)
print('Loopback only; mock authentication; native settings only (no zygo proxy).', flush=True)
passed = True
for transport in ('local-only', 'proxy'):
    startup = {}
    for choice in ('named', 'none'):
        r, repo, base_env = setup(transport, choice)
        sid = str(uuid.uuid4())
        for phase in ('startup', 'resume', 'compact'):
            ok, samples = probe(r, repo, base_env, sid, transport, choice, phase)
            passed &= ok
            if phase == 'startup':
                startup[choice] = samples
    print(transport, 'startup coding-related line counts named/none', startup)
    # Counts support retention of sampled coding content, not proof that the flag alone caused it.
    passed &= bool(startup['named']) and startup['named'] == startup['none']
print('Native marker and lifecycle observations:', 'observed' if passed else 'incomplete')
if version.split()[0] != PIN:
    print('Pinned minimum NOT RUN; this version cannot establish minimum-version support.')
    sys.exit(2 if passed else 1)
sys.exit(0 if passed else 1)
PY
