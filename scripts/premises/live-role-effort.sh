#!/bin/sh
# E1: observe native per-role reasoning effort and override precedence on Claude Code and OpenCode.
# Usage: sh scripts/premises/live-role-effort.sh [--write]
# Runs isolated loopback mock-upstream probes in Linux user/network namespaces via bubblewrap.
# Uses only dummy keys and disposable tmpfs storage; never reads real credentials or modifies user settings.
# Exit 2: unavailable prerequisite; exit 1: observation mismatch; exit 0: all observations recorded/matched.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd -P)
ROOT=$(cd "$HERE/../.." && pwd -P)
WRITE=0
if [ "${1:-}" = "--write" ]; then
  WRITE=1
fi
for tool in unshare bwrap ip timeout python3 realpath; do
  command -v "$tool" >/dev/null 2>&1 || { printf 'E1: not run: no %s\n' "$tool" >&2; exit 2; }
done
CLAUDE=$(command -v claude || true)
OPENCODE=$(command -v opencode || true)
[ -n "$CLAUDE" ] && [ -x "$CLAUDE" ] || { printf 'E1: not run: no claude binary\n' >&2; exit 2; }
[ -n "$OPENCODE" ] && [ -x "$OPENCODE" ] || { printf 'E1: not run: no opencode binary\n' >&2; exit 2; }
CLAUDE=$(realpath "$CLAUDE")
OPENCODE=$(realpath "$OPENCODE")
CLAUDE_PIN=$(sed -n 's/^ *min_version: "\([0-9.]*\)",.*/\1/p' "$ROOT/crates/zygo-core/src/client/claude_code.rs")
OPENCODE_PIN=$(sed -n 's/^ *min_version: "\([0-9.]*\)",.*/\1/p' "$ROOT/crates/zygo-core/src/client/opencode.rs")
unshare -rn true 2>/dev/null || { printf 'E1: not run: cannot create user/network namespace\n' >&2; exit 2; }

OUT_CC="$ROOT/fixtures/claude-code/role-effort.json"
OUT_OC="$ROOT/fixtures/opencode/role-effort.json"
TMP_OUT=$(mktemp -d "${TMPDIR:-/tmp}/zygo-e1-out.XXXXXX")
trap 'rm -rf "$TMP_OUT"' EXIT

env -i PATH=/usr/bin:/bin timeout -k 1 180 unshare -rn sh -c '
  ip link set lo up || exit 2
  exec "$@"
' sh bwrap --unshare-all --share-net --die-with-parent --new-session --clearenv \
  --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib /lib64 \
  --proc /proc --dev /dev --tmpfs /tmp --dir /etc --dir /native --dir /premises \
  --bind "$TMP_OUT" /out \
  --ro-bind "$CLAUDE" /native/claude \
  --ro-bind "$OPENCODE" /native/opencode \
  --ro-bind "$HERE" /premises \
  --chdir /tmp --setenv PATH /usr/bin:/bin --setenv HOME /tmp \
  -- python3 -I - "$CLAUDE_PIN" "$OPENCODE_PIN" <<'PY'
import json
import os
import pathlib
import subprocess
import sys
import time
import uuid

P = pathlib.Path
CLAUDE = '/native/claude'
OPENCODE = '/native/opencode'
PREM = P('/premises')
KEY = 'dummy-key'
CLAUDE_PIN = sys.argv[1]
OPENCODE_PIN = sys.argv[2]


def write(path, obj):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(obj))


def sse(folder, name, kind, args):
    with (folder / name).open('w') as f:
        subprocess.run(['python3', '-I', str(PREM / 'sse.py'), kind, *args], stdout=f, check=True, timeout=2)


def cc_case(name, settings_obj=None, user_settings=None, project_settings=None, local_settings=None,
            agents_obj=None, extra_env=None, extra_args=None, model='lead', behaves_as='claude-opus-5-5',
            subagent=None, resume_sid=None, dir_key=None, omit_effort_key=False):
    r = P('/tmp') / ('cc-' + (dir_key or name))
    h, repo = r / 'home', r / 'repo'
    (h / '.claude').mkdir(parents=True, exist_ok=True)
    repo.mkdir(parents=True, exist_ok=True)
    write(h / '.claude/.claude.json', dict(
        hasCompletedOnboarding=True, numStartups=5, theme='dark',
        customApiKeyResponses=dict(approved=[KEY], rejected=[]),
        projects={str(repo): dict(hasTrustDialogAccepted=True, hasCompletedProjectOnboarding=True)}))
    if user_settings is not None:
        write(h / '.claude/settings.json', user_settings)
    if project_settings is not None:
        write(repo / '.claude/settings.json', project_settings)
    if local_settings is not None:
        write(repo / '.claude/settings.local.json', local_settings)
    d = r / f'run-{name}'
    rec = d / 'rec'
    rec.mkdir(parents=True, exist_ok=True)
    prompt = f'PROBE_{name}'
    if subagent:
        child_prompt = f'CHILD_{name}'
        sse(d, 'dispatch.sse', 'tool', ['Agent', f'toolu_{name}', json.dumps(dict(
            description='probe child', prompt=child_prompt, subagent_type=subagent, run_in_background=False))])
        sse(d, 'child.sse', 'text', ['child done'])
        rules = [
            dict(name='dispatch', last=prompt, no_header=['x-claude-code-agent-id'], times=1, sse='dispatch.sse'),
            dict(name='child', last=child_prompt, sse='child.sse'),
        ]
    else:
        sse(d, 'main.sse', 'text', ['ok'])
        rules = [dict(name='main', last=prompt, sse='main.sse')]
    write(d / 'rules.json', rules)
    mock = subprocess.Popen(['python3', '-I', str(PREM / 'mock_upstream.py'), '--dir', str(rec),
                             '--rules', str(d / 'rules.json'), '--port-file', str(d / 'port')],
                            env=dict(PATH='/usr/bin:/bin', MOCK_KEY=KEY),
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(50):
            if (d / 'port').exists():
                break
            time.sleep(0.02)
        url = 'http://127.0.0.1:' + (d / 'port').read_text().strip()
        picker_row = dict(model=model, label=model)
        if behaves_as:
            picker_row['behavesAs'] = behaves_as
        cfg = dict(
            apiKeyHelper=f'printf {KEY}',
            model=model,
            availableModels=['lead', 'triage', 'code', 'design', 'plan', 'review', 'read'],
            modelPicker=dict(options=[picker_row]),
            autoMemoryEnabled=False,
            disableAllHooks=True,
            env=dict(
                ANTHROPIC_BASE_URL=url + '/anthropic',
                ANTHROPIC_MODEL=model,
                ANTHROPIC_DEFAULT_OPUS_MODEL='lead',
                ANTHROPIC_DEFAULT_SONNET_MODEL='code',
                ANTHROPIC_DEFAULT_HAIKU_MODEL='read',
                ANTHROPIC_DEFAULT_FABLE_MODEL='design[1m]',
                CLAUDE_CODE_SUBAGENT_MODEL='code',
                CLAUDE_CODE_GATEWAY_HINT_HEADERS='1',
                DISABLE_LOGIN_COMMAND='1',
                DISABLE_LOGOUT_COMMAND='1',
            ),
        )
        if settings_obj:
            cfg.update(settings_obj)
        if omit_effort_key:
            cfg.pop('effortLevel', None)
        write(d / 'settings.json', cfg)
        env = dict(PATH='/usr/bin:/bin', HOME=str(h), CLAUDE_CONFIG_DIR=str(h / '.claude'),
                   XDG_CONFIG_HOME=str(h / '.config'), XDG_DATA_HOME=str(h / '.local/share'),
                   XDG_CACHE_HOME=str(h / '.cache'), DISABLE_AUTOUPDATER='1',
                   CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC='1', CLAUDE_CODE_DISABLE_AGENT_VIEW='1',
                   TERM='xterm-256color', GIT_CONFIG_GLOBAL='/dev/null', GIT_CONFIG_NOSYSTEM='1')
        if extra_env:
            env.update(extra_env)
        sid = resume_sid or str(uuid.uuid4())
        args = ['-p', prompt, '--settings', str(d / 'settings.json'),
                '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}',
                '--allowedTools', 'Agent', '--output-format', 'json',
                '--resume' if resume_sid else '--session-id', sid]
        if agents_obj is not None:
            args += ['--agents', json.dumps(agents_obj)]
        if extra_args:
            args += extra_args
        p = subprocess.run(['timeout', '-k', '.5', '8.5', CLAUDE, *args], env=env, cwd=repo,
                           stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=9.5)
        assert p.returncode == 0, f'claude {name} failed: rc={p.returncode} {p.stderr[:200]}'
        reqs = []
        for f in sorted(rec.glob('[0-9]*.json')):
            j = json.loads(f.read_text())
            b, hdr = j.get('body') or {}, j.get('headers') or {}
            if not isinstance(b, dict) or 'messages' not in b:
                continue
            cls = hdr.get('x-claude-code-request-class')
            if cls == 'auxiliary':
                continue
            oc = b.get('output_config')
            reqs.append({
                'kind': cls or ('subagent' if hdr.get('x-claude-code-agent-id') else 'main'),
                'model': b.get('model'),
                'effort': oc.get('effort') if isinstance(oc, dict) else None,
            })
        return reqs, sid
    finally:
        mock.terminate()
        mock.wait(timeout=2)


def oc_case(name, mutate_cfg=None, user_cfg=None, extra_args=None, subagent=None, dir_key=None, prompt=None):
    root = P('/tmp') / ('oc-' + (dir_key or name))
    for sub in ('home', 'config', 'data', 'cache', 'state', 'tmp', 'work'):
        (root / sub).mkdir(parents=True, exist_ok=True)
    (root / 'token').write_text(KEY)
    d = root / f'run-{name}'
    rec = d / 'rec'
    rec.mkdir(parents=True, exist_ok=True)
    rules_path = d / 'rules.json'
    if subagent:
        for prefix, trigger, steps in [
            ('p', 'probe-parent', [
                {'tool': 'subagent', 'input': {'agent': subagent, 'description': 'child', 'prompt': 'probe-child'}},
                {'text': 'parent done'}]),
            ('k', 'probe-child', [{'text': 'child done'}]),
        ]:
            spec = d / f'{prefix}.json'
            spec.write_text(json.dumps({'trigger': trigger, 'extra': {'body': '"tools"'}, 'steps': steps}))
            subprocess.run([sys.executable, '-I', str(PREM / 'steps.py'), str(d), prefix, str(rules_path), str(spec)], check=True)
    else:
        sse(d, 'ok.sse', 'text', ['ok'])
        rules_path.write_text(json.dumps([{'name': 'ok', 'sse': str(d / 'ok.sse'), 'last': 'probe-main'}]))
    port = d / 'port'
    mock = subprocess.Popen([sys.executable, '-I', str(PREM / 'mock_upstream.py'), '--dir', str(rec),
                             '--port-file', str(port), '--rules', str(rules_path)],
                            env={**os.environ, 'MOCK_KEY': KEY}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            if port.exists():
                break
            time.sleep(0.02)
        url = 'http://127.0.0.1:' + port.read_text().strip()
        if user_cfg is not None:
            p = root / 'config/opencode/opencode.json'
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(json.dumps(user_cfg))
        cfg = {
            '$schema': 'https://opencode.ai/config.json',
            'model': 'zygo/lead#medium',
            'default_agent': 'build',
            'policies': [
                {'action': 'provider.use', 'resource': '*', 'effect': 'deny'},
                {'action': 'provider.use', 'resource': 'zygo', 'effect': 'allow'},
            ],
            'providers': {
                'zygo': {
                    'package': 'aisdk:@ai-sdk/anthropic',
                    'name': 'zygo',
                    'settings': {'baseURL': url + '/anthropic/v1', 'apiKey': f'{{file:{root}/token}}'},
                    'models': {
                        'lead': {'name': 'lead', 'limit': {'context': 200000, 'output': 32000}},
                        'lead@prov': {'name': 'lead@prov', 'limit': {'context': 200000, 'output': 32000}},
                        'code': {'name': 'code', 'limit': {'context': 200000, 'output': 32000}},
                        'triage': {'name': 'triage', 'limit': {'context': 200000, 'output': 32000}},
                        'read': {'name': 'read', 'limit': {'context': 200000, 'output': 32000}},
                    },
                }
            },
            'agents': {
                'build': {'model': 'zygo/lead#medium'},
                'title': {'model': 'zygo/read#medium'},
                'zygo-code': {'mode': 'subagent', 'description': 'c', 'system': 'p', 'model': 'zygo/code#medium'},
                'zygo-triage': {'mode': 'subagent', 'description': 't', 'system': 'p', 'model': 'zygo/triage#high'},
            },
        }
        if mutate_cfg:
            mutate_cfg(cfg)
        env = {
            'PATH': '/usr/bin:/bin', 'HOME': str(root / 'home'), 'TMPDIR': str(root / 'tmp'),
            'TERM': 'dumb', 'OPENCODE_DISABLE_AUTOUPDATE': '1', 'OPENCODE_DISABLE_MODELS_FETCH': '1',
            'OPENCODE_CONFIG_CONTENT': json.dumps(cfg),
            'XDG_CONFIG_HOME': str(root / 'config'), 'XDG_DATA_HOME': str(root / 'data'),
            'XDG_CACHE_HOME': str(root / 'cache'), 'XDG_STATE_HOME': str(root / 'state'),
        }
        args = ['run', '--standalone', '--format', 'json', '--auto']
        if extra_args:
            args += extra_args
        args.append(prompt or ('probe-parent' if subagent else 'probe-main'))
        p = subprocess.run(['/usr/bin/timeout', '-k', '0.2s', '9s', OPENCODE, *args],
                           cwd=root / 'work', env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True)
        assert p.returncode == 0, f'opencode {name} failed: rc={p.returncode} {(p.stderr or p.stdout)[:240]}'
        sid = None
        for line in p.stdout.splitlines():
            if line.startswith('{'):
                try:
                    sid = json.loads(line).get('sessionID') or sid
                except ValueError:
                    pass
        reqs = []
        for f in sorted(rec.glob('[0-9]*.json')):
            j = json.loads(f.read_text())
            b = j.get('body') or {}
            if not isinstance(b, dict) or 'messages' not in b:
                continue
            oc = b.get('output_config')
            reqs.append({
                'model': b.get('model'),
                'effort': oc.get('effort') if isinstance(oc, dict) else None,
            })
        return reqs, sid
    finally:
        mock.terminate()
        mock.wait(timeout=2)


cc_ver = subprocess.check_output([CLAUDE, '--version'], text=True).strip()
oc_ver = subprocess.check_output([OPENCODE, '--version'], text=True).strip()

agents = {
    'zygo-code': {'description': 'c', 'prompt': 'p', 'model': 'code', 'effort': 'low'},
    'zygo-triage': {'description': 't', 'prompt': 'p', 'model': 'triage', 'effort': 'high'},
    'zygo-design': {'description': 'd', 'prompt': 'p', 'model': 'design', 'effort': 'medium'},
}

cc_obs = {}
cc_obs['main_default_behaves_as_opus'] = cc_case('default-opus', behaves_as='claude-opus-5-5')[0]
cc_obs['main_default_unrecognized_alias'] = cc_case('default-nobehave', behaves_as=None)[0]
cc_obs['main_zygo_medium_unrecognized_alias'] = cc_case('med-nobehave', settings_obj={'effortLevel': 'medium'}, behaves_as=None)[0]
cc_obs['main_zygo_high_opus'] = cc_case('high-opus', settings_obj={'effortLevel': 'high'}, behaves_as='claude-opus-5-5')[0]
cc_obs['main_zygo_low_opus'] = cc_case('low-opus', settings_obj={'effortLevel': 'low'}, behaves_as='claude-opus-5-5')[0]
cc_obs['main_settings_clobbers_user_low'] = cc_case('clobber-user-low', user_settings={'effortLevel': 'low'}, settings_obj={'effortLevel': 'medium'})[0]
cc_obs['main_omit_user_low'] = cc_case('omit-user-low', user_settings={'effortLevel': 'low'}, omit_effort_key=True)[0]
cc_obs['main_omit_user_high'] = cc_case('omit-user-high', user_settings={'effortLevel': 'high'}, omit_effort_key=True)[0]
cc_obs['main_omit_project_high_nobehave'] = cc_case('omit-proj-high', project_settings={'effortLevel': 'high'}, behaves_as=None, omit_effort_key=True)[0]
cc_obs['main_omit_local_low_nobehave'] = cc_case('omit-local-low', local_settings={'effortLevel': 'low'}, behaves_as=None, omit_effort_key=True)[0]
cc_obs['main_user_env_high_wins'] = cc_case('user-env-high', user_settings={'env': {'CLAUDE_CODE_EFFORT_LEVEL': 'high'}}, settings_obj={'effortLevel': 'medium'})[0]
cc_obs['main_proc_env_low_wins'] = cc_case('proc-env-low', extra_env={'CLAUDE_CODE_EFFORT_LEVEL': 'low'}, settings_obj={'effortLevel': 'medium'})[0]
cc_obs['main_flag_high_wins'] = cc_case('flag-high', extra_args=['--effort', 'high'], settings_obj={'effortLevel': 'medium'})[0]
cc_obs['main_flag_low_wins'] = cc_case('flag-low', extra_args=['--effort', 'low'], settings_obj={'effortLevel': 'medium'})[0]
cc_obs['main_env_beats_flag'] = cc_case('env-beats-flag', extra_env={'CLAUDE_CODE_EFFORT_LEVEL': 'high'}, extra_args=['--effort', 'low'], settings_obj={'effortLevel': 'medium'})[0]
cc_obs['main_haiku_capability_preserved'] = cc_case('haiku-cap', model='read', behaves_as='claude-haiku-4-5', settings_obj={'effortLevel': 'high'})[0]
cc_obs['subagent_code_low'] = cc_case('sub-code-low', agents_obj=agents, settings_obj={'effortLevel': 'medium'}, subagent='zygo-code')[0]
cc_obs['subagent_triage_high'] = cc_case('sub-triage-high', agents_obj=agents, settings_obj={'effortLevel': 'medium'}, subagent='zygo-triage')[0]
cc_obs['subagent_triage_high_nobehave'] = cc_case('sub-triage-nobehave', agents_obj=agents, settings_obj={'effortLevel': 'medium'}, behaves_as=None, subagent='zygo-triage')[0]
cc_obs['subagent_env_overrides_agent'] = cc_case('sub-env-high', agents_obj=agents, settings_obj={'effortLevel': 'medium'}, extra_env={'CLAUDE_CODE_EFFORT_LEVEL': 'high'}, subagent='zygo-code')[0]
cc_obs['subagent_agent_beats_flag'] = cc_case('sub-agent-beats-flag', agents_obj=agents, settings_obj={'effortLevel': 'medium'}, extra_args=['--effort', 'low'], subagent='zygo-triage')[0]
cc_obs['resume_defaults'], rsid = cc_case('resume-start', agents_obj=agents, settings_obj={'effortLevel': 'medium'}, dir_key='resume-dir', subagent='zygo-triage')
cc_obs['resume_flag_low'] = cc_case('resume-flag-low', agents_obj=agents, settings_obj={'effortLevel': 'medium'}, extra_args=['--effort', 'low'], resume_sid=rsid, dir_key='resume-dir', subagent='zygo-triage')[0]
cc_obs['resume_omit_user_high'] = cc_case('resume-user-high', agents_obj=agents, user_settings={'effortLevel': 'high'}, omit_effort_key=True, resume_sid=rsid, dir_key='resume-dir', subagent='zygo-code')[0]

oc_obs = {}
oc_obs['main_hash_low'] = oc_case('hash-low', mutate_cfg=lambda c: (c.update(model='zygo/lead#low'), c['agents']['build'].update(model='zygo/lead#low')))[0]
oc_obs['main_hash_medium'] = oc_case('hash-medium')[0]
oc_obs['main_hash_high'] = oc_case('hash-high', mutate_cfg=lambda c: (c.update(model='zygo/lead#high'), c['agents']['build'].update(model='zygo/lead#high')))[0]
oc_obs['main_hash_pinned_high'] = oc_case('hash-pinned-high', mutate_cfg=lambda c: (c.update(model='zygo/lead@prov#high'), c['agents']['build'].update(model='zygo/lead@prov#high')))[0]
oc_obs['main_no_variant'] = oc_case('no-variant', mutate_cfg=lambda c: (c.update(model='zygo/lead'), c['agents']['build'].update(model='zygo/lead')))[0]
oc_obs['subagent_triage_high'] = oc_case('sub-triage-high', subagent='zygo-triage')[0]
oc_obs['cli_m_low_overrides_inline_medium'] = oc_case('cli-low', extra_args=['-m', 'zygo/lead#low'])[0]
oc_obs['cli_m_high_overrides_inline_medium'] = oc_case('cli-high', extra_args=['-m', 'zygo/lead#high'])[0]
oc_obs['cli_m_no_variant_overrides_inline_medium'] = oc_case('cli-none', extra_args=['-m', 'zygo/lead'])[0]
oc_obs['cli_m_pinned_low_overrides_inline_medium'] = oc_case('cli-pinned-low', extra_args=['-m', 'zygo/lead@prov#low'])[0]
oc_obs['user_model_body_high_overrides_inline_medium'] = oc_case('user-body-high', user_cfg={'providers': {'zygo': {'models': {'lead': {'body': {'output_config': {'effort': 'high'}}}}}}})[0]
oc_obs['resume_defaults'], osid = oc_case('resume-start', subagent='zygo-triage', dir_key='resume-dir')
oc_obs['resume_cli_low'] = oc_case('resume-cli-low', extra_args=['--session', osid, '-m', 'zygo/lead#low'], dir_key='resume-dir', prompt='probe-main')[0]
oc_obs['external_agent_untouched'] = oc_case('ext-agent', mutate_cfg=lambda c: c['agents'].update({'ext-foo': {'mode': 'subagent', 'description': 'e', 'system': 'p'}}), subagent='ext-foo')[0]

cc_doc = {
    'client': 'claude-code',
    'min_version': CLAUDE_PIN,
    'observed_version': cc_ver,
    'mechanism': {
        'main': 'settings.effortLevel (omitted when a native effort setting is already present via --effort, CLAUDE_CODE_EFFORT_LEVEL, or user/project/local/managed settings.json)',
        'subagent': 'agents.<zygo-role>.effort',
        'notes': [
            'Passing effortLevel in --settings overrides user/project/local settings.json, so zygo omits it whenever an explicit native effort setting exists.',
            'CLAUDE_CODE_EFFORT_LEVEL overrides both settings.effortLevel and --effort and agent effort.',
            'Agent effort overrides --effort and settings.effortLevel.',
            'Haiku capability check is preserved natively (output_config.effort stays null for claude-haiku-4-5).',
            'Custom roles and external plugin agents are untouched.',
        ],
    },
    'observations': cc_obs,
}

oc_doc = {
    'client': 'opencode',
    'min_version': OPENCODE_PIN,
    'observed_version': oc_ver,
    'mechanism': {
        'main': 'model and agents.<primary>.model formatted as zygo/<role>#<effort>',
        'subagent': 'agents.<name>.model formatted as zygo/<role>#<effort>',
        'title': 'agents.title.model formatted as zygo/<role>#<effort> for built-in role',
        'notes': [
            'OpenCode v2.4.3 sends output_config.effort natively for #<effort> without requiring providers.zygo.models.<role>.variants.',
            'Pinned models formatted as zygo/<role>@<provider>#<effort> preserve the provider pin and send output_config.effort.',
            'agents.<name>.variant and agents.<name>.request.body.output_config.effort have no effect on OpenCode v2.4.3.',
            'CLI -m zygo/<role>#<effort>, -m zygo/<role>, and user providers.zygo.models.<role>.body.output_config.effort override the inline variant.',
            'Custom roles, external plugin agents, and local-only sessions without zygo-managed roles are untouched.',
        ],
    },
    'observations': oc_obs,
}

P('/out/claude-code.json').write_text(json.dumps(cc_doc, indent=2, sort_keys=True) + '\n')
P('/out/opencode.json').write_text(json.dumps(oc_doc, indent=2, sort_keys=True) + '\n')
print(f'Recorded Claude Code ({len(cc_obs)} cases) and OpenCode ({len(oc_obs)} cases)')
PY

if [ "$WRITE" = 1 ]; then
  cp "$TMP_OUT/claude-code.json" "$OUT_CC"
  cp "$TMP_OUT/opencode.json" "$OUT_OC"
  printf 'Wrote %s and %s\n' "$OUT_CC" "$OUT_OC"
else
  diff -u "$OUT_CC" "$TMP_OUT/claude-code.json"
  diff -u "$OUT_OC" "$TMP_OUT/opencode.json"
  printf 'E1: native role effort fixtures match live observations\n'
fi
