#!/bin/sh
# Live check N35-D (node N38): a plugin installed in the pinned Claude Code (`claude plugin
# install act-lite@act101-marketplace`; the marketplace act101-ai/act101 registers under that
# name) and also selected in zygo (act-lite, on by default) shows in `zygo doctor`; the place
# and layout of installed_plugins.json, for the default and a custom CLAUDE_CONFIG_DIR.
# Needs the network (GitHub); no mock, no key.
# Live check MK-P2 (marketplace design MK§8, node MK-4): Claude Code loads a client-own plugin (`act101`, from a local
# scratch marketplace, installed with `claude plugin install`) in a session that starts with a session plugin folder
# (`--plugin-dir`, as zygo starts it). The init event of `claude -p` lists both plugins. No account: a scratch HOME and
# CLAUDE_CONFIG_DIR, a placeholder key and a base URL that nothing listens on, so no model request succeeds.
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps
pinned_agents
FX="$REPO_DIR/fixtures/claude-code/live"
mkdir -p "$FX"
WANT='plugin zygo:act-lite: also installed in Claude Code as act-lite@act101-marketplace; it would load twice'

doctor_run() { # <name> <config dir, relative to the run's home>
  live_run "$1"
  : >"$RUN/zygo.toml"
  LIVE_CC_DIR="$H/$2"
  mkdir -p "$LIVE_CC_DIR"
  [ "$2" = .claude ] || mv "$H/.claude/.claude.json" "$LIVE_CC_DIR/.claude.json"
  live_exec "$CLAUDE_BIN" plugin marketplace add act101-ai/act101 >"$RUN/cc.txt" 2>&1 || true
  live_exec "$CLAUDE_BIN" plugin install act-lite@act101-marketplace >>"$RUN/cc.txt" 2>&1 || true
  run_zygo doctor >"$RUN/doctor.txt" 2>&1 || true
  LIVE_CC_DIR=
  IP="$H/$2/plugins/installed_plugins.json"
}

doctor_run doctor-default .claude
scrub "$RUN/doctor.txt" >"$FX/doctor-default.txt"
[ -e "$IP" ] && scrub "$IP" >"$FX/installed_plugins.json"
a_line=$(grep -cF "$WANT" "$RUN/doctor.txt" || true)
a_file=$(jq -r 'if has("version") and has("plugins") then "version+plugins" else "other: \(keys)" end' "$IP" 2>/dev/null || echo missing)
a_keys=$(jq -c '.plugins | keys' "$IP" 2>/dev/null || echo '[]')

doctor_run doctor-custom cc-config
scrub "$RUN/doctor.txt" >"$FX/doctor-custom-dir.txt"
b_line=$(grep -cF "$WANT" "$RUN/doctor.txt" || true)
b_file=$(jq -r 'if has("version") and has("plugins") then "version+plugins" else "other: \(keys)" end' "$IP" 2>/dev/null || echo missing)

if [ "$a_line" -ge 1 ] && [ "$b_line" -ge 1 ] && [ "$a_file" = version+plugins ] && [ "$b_file" = version+plugins ]; then r=pass; else r=fail; fi
result N35-D "$r" "default dir: doctor line $a_line, installed_plugins.json $a_file $a_keys; custom CLAUDE_CONFIG_DIR: doctor line $b_line, installed_plugins.json $b_file (form: claude plugin marketplace add / plugin install)"
# --- MK-P2 ---
live_run mk-p2
: >"$RUN/zygo.toml"
MKT="$RUN/probe-market"
SESS="$RUN/session-plugins/zygo"
mkdir -p "$MKT/.claude-plugin" "$MKT/plugins/act101/.claude-plugin" "$SESS/.claude-plugin"
echo '{"name":"probe-market","owner":{"name":"probe"},"plugins":[{"name":"act101","source":"./plugins/act101","description":"client-own probe"}]}' >"$MKT/.claude-plugin/marketplace.json"
echo '{"name":"act101","version":"1.0.0","description":"client-own probe"}' >"$MKT/plugins/act101/.claude-plugin/plugin.json"
echo '{"name":"zygo","version":"1.0.0","description":"session plugin folder probe"}' >"$SESS/.claude-plugin/plugin.json"
live_exec "$CLAUDE_BIN" plugin marketplace add "$MKT" >"$RUN/mkp2-add.txt" 2>&1 || true
live_exec "$CLAUDE_BIN" plugin install act101@probe-market >>"$RUN/mkp2-add.txt" 2>&1 || true
LIVE_VARS_SAVE=$LIVE_VARS LIVE_TIMEOUT_SAVE=$LIVE_TIMEOUT
LIVE_TIMEOUT=25   # the init event comes first; the request to the dead URL is not waited for
LIVE_VARS="ANTHROPIC_API_KEY=probe-not-a-key ANTHROPIC_BASE_URL=http://127.0.0.1:9"
live_exec "$CLAUDE_BIN" -p hi --plugin-dir "$SESS" --output-format stream-json --verbose </dev/null >"$RUN/mkp2-init.jsonl" 2>&1 || true
LIVE_VARS=$LIVE_VARS_SAVE LIVE_TIMEOUT=$LIVE_TIMEOUT_SAVE
loaded=$(grep -m1 '"subtype":"init"' "$RUN/mkp2-init.jsonl" | jq -r '[.plugins[]? | .source] | map(select(. == "zygo@inline" or . == "act101@probe-market")) | sort | join(",")' 2>/dev/null || true)
if [ "$loaded" = "act101@probe-market,zygo@inline" ]; then r=pass; else r=fail; fi
result MK-P2 "$r" "init event plugins: ${loaded:-none} (client-own act101 and the --plugin-dir folder)"
mkdir -p "$REPO_DIR/fixtures/zygo-marketplace"
jq -n --arg r "$r" --arg v "${LIVE_VER:-}" --arg l "$loaded" '{premise:"MK-P2",claim:"Claude Code loads a client-own plugin in a session that zygo starts with its session plugin folder",result:(if $r=="pass" then "loaded" else "not loaded" end),claude_version:$v,isolation:"HOME and CLAUDE_CONFIG_DIR set to scratch folders; placeholder key and a dead base URL",init_plugins:($l|split(","))}' >"$REPO_DIR/fixtures/zygo-marketplace/MK-P2.json.new" && mv "$REPO_DIR/fixtures/zygo-marketplace/MK-P2.json.new" "$REPO_DIR/fixtures/zygo-marketplace/MK-P2.json"
live_done "$FX"
