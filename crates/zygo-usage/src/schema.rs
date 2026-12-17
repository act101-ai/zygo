use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS requests (
    ts INTEGER NOT NULL,
    session TEXT NOT NULL,
    token_label TEXT,
    agent TEXT NOT NULL,
    agent_version TEXT,
    agent_id TEXT,
    agent_type TEXT,
    request_class TEXT,
    compaction INTEGER NOT NULL,
    route TEXT NOT NULL,
    role_requested TEXT,
    role_served TEXT,
    model TEXT NOT NULL,
    provider TEXT NOT NULL,
    profile TEXT,
    passthrough INTEGER NOT NULL,
    status INTEGER NOT NULL,
    latency_ms INTEGER NOT NULL,
    input_tokens INTEGER NOT NULL,
    output_tokens INTEGER NOT NULL,
    cache_read_tokens INTEGER NOT NULL,
    cache_write_tokens INTEGER NOT NULL,
    estimated_usd REAL NOT NULL,
    adjustments TEXT NOT NULL,
    redactions TEXT NOT NULL,
    repo TEXT,
    work_item TEXT,
    plugin_set TEXT
);
CREATE TABLE IF NOT EXISTS trims (
    ts INTEGER NOT NULL,
    session TEXT NOT NULL,
    agent_id TEXT,
    tool TEXT NOT NULL,
    kind TEXT NOT NULL,
    stored_bytes INTEGER NOT NULL,
    view_bytes INTEGER NOT NULL,
    result_id TEXT,
    command TEXT,
    shaper TEXT
);
CREATE TABLE IF NOT EXISTS work_units (
    unit TEXT NOT NULL,
    round INTEGER NOT NULL,
    session TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    agent_type TEXT,
    began_at INTEGER NOT NULL,
    ended_at INTEGER,
    tool_calls INTEGER NOT NULL,
    failed_calls INTEGER NOT NULL,
    check_ran INTEGER NOT NULL,
    check_passed INTEGER NOT NULL,
    guard_events TEXT NOT NULL,
    levels TEXT NOT NULL,
    verdict TEXT,
    PRIMARY KEY (session, agent_id, unit, round, began_at)
);
CREATE INDEX IF NOT EXISTS requests_session_ts ON requests(session, ts);
CREATE INDEX IF NOT EXISTS requests_ts ON requests(ts);
CREATE INDEX IF NOT EXISTS trims_session ON trims(session);
CREATE INDEX IF NOT EXISTS trims_ts ON trims(ts);
CREATE INDEX IF NOT EXISTS work_units_session ON work_units(session);
CREATE TABLE IF NOT EXISTS sync_pending (session TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS upstream_errors (
    ts INTEGER NOT NULL,
    session TEXT NOT NULL,
    request_class TEXT,
    model TEXT NOT NULL,
    status INTEGER NOT NULL,
    error_type TEXT NOT NULL,
    error_message TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS upstream_errors_session_ts ON upstream_errors(session, ts);
CREATE INDEX IF NOT EXISTS upstream_errors_ts ON upstream_errors(ts);
CREATE TABLE IF NOT EXISTS readbacks (
    ts INTEGER NOT NULL,
    session TEXT NOT NULL,   -- the trim's session (O§6.4 key)
    read_in TEXT NOT NULL,   -- the reading session (carry context)
    result_id TEXT NOT NULL,
    tool TEXT NOT NULL,      -- result_view | result_search | result_tree
    bytes INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS readbacks_session ON readbacks(session);
CREATE INDEX IF NOT EXISTS readbacks_ts ON readbacks(ts);
CREATE TABLE IF NOT EXISTS tool_calls (
    ts INTEGER NOT NULL,
    session TEXT NOT NULL,
    module TEXT NOT NULL,      -- the module id
    tool TEXT NOT NULL,        -- the declared tool name
    ok INTEGER NOT NULL,       -- 0: an error reply or a tool failure
    latency_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS tool_calls_session ON tool_calls(session);
CREATE INDEX IF NOT EXISTS tool_calls_ts ON tool_calls(ts);
CREATE TABLE IF NOT EXISTS plugin_sets (
    set_id TEXT NOT NULL,      -- plugin_set_id of the set's rows
    plugin TEXT NOT NULL,
    version TEXT NOT NULL,
    digest TEXT NOT NULL,
    interface INTEGER NOT NULL, -- the zygo:host major the plugin is bound to
    ts INTEGER,                -- Unix seconds of the last write of the set; the prune keeps a set younger than its cutoff
    PRIMARY KEY (set_id, plugin)
);
CREATE TABLE IF NOT EXISTS plugin_sessions (
    session TEXT PRIMARY KEY,
    plugin_set TEXT NOT NULL,
    ts INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS plugin_faults (
    session TEXT NOT NULL,
    plugin TEXT NOT NULL,
    point TEXT NOT NULL,
    kind TEXT NOT NULL,
    count INTEGER NOT NULL,
    ts INTEGER,                -- Unix seconds of the last fault of the row; null in a row that no full open has dated
    PRIMARY KEY (session, plugin, point, kind)
);
CREATE TABLE IF NOT EXISTS untrimmed (
    ts INTEGER NOT NULL,
    session TEXT NOT NULL,
    agent_id TEXT,
    tool TEXT NOT NULL,
    kind TEXT NOT NULL,
    command TEXT,
    bytes INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS untrimmed_session ON untrimmed(session);
CREATE INDEX IF NOT EXISTS untrimmed_ts ON untrimmed(ts);
";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RedactionCount {
    pub id: String,
    pub count: u32,
}

/// One proxied request. Every timestamp is Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RequestRow {
    /// Unix seconds.
    pub ts: i64,
    pub session: String,
    pub token_label: Option<String>,
    pub agent: String,
    pub agent_version: Option<String>,
    pub agent_id: Option<String>,
    pub agent_type: Option<String>,
    pub request_class: Option<String>,
    pub compaction: bool,
    pub route: String,
    pub role_requested: Option<String>,
    pub role_served: Option<String>,
    pub model: String,
    pub provider: String,
    pub profile: Option<String>,
    pub passthrough: bool,
    pub status: u16,
    pub latency_ms: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub estimated_usd: f64,
    pub adjustments: Vec<String>,
    pub redactions: Vec<RedactionCount>,
    pub repo: Option<String>,
    pub work_item: Option<String>,
    /// The [`plugin_set_id`] of the plugins active for the request (PH§6.8); null for an old row or no recorded set.
    #[serde(default)]
    pub plugin_set: Option<String>,
}

/// One tool-output trim. Every timestamp is Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TrimRow {
    /// Unix seconds.
    pub ts: i64,
    pub session: String,
    pub agent_id: Option<String>,
    pub tool: String,
    pub kind: String,
    pub stored_bytes: u64,
    pub view_bytes: u64,
    /// The stored result's id (O§7.9).
    #[serde(default)]
    pub result_id: Option<String>,
    /// The O§7.2 command name; null for a tool other than Bash.
    #[serde(default)]
    pub command: Option<String>,
    /// The last step that changed the text (O§7.9).
    #[serde(default)]
    pub shaper: Option<String>,
}

/// One untrimmed tool-output observation (D11). Every timestamp is Unix seconds.
/// Privacy (`O-C2`): `command` holds only a closed-list command name (or `"other"`) for `Bash` (`None` for non-`Bash`),
/// never raw arguments, flags, paths, or output bytes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UntrimmedRow {
    /// Unix seconds.
    pub ts: i64,
    pub session: String,
    pub agent_id: Option<String>,
    pub tool: String,
    pub kind: String,
    pub command: Option<String>,
    pub bytes: u64,
}

/// One successful reply of `result_view`, `result_search` or `result_tree` (O§6.4). Every timestamp is Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReadbackRow {
    /// Unix seconds.
    pub ts: i64,
    /// The session whose hook stored the result (O§6.4 key).
    pub session: String,
    /// The reading session (the carry context).
    pub read_in: String,
    pub result_id: String,
    /// `result_view`, `result_search` or `result_tree`.
    pub tool: String,
    /// The reply's byte count.
    pub bytes: u64,
}

/// One `tools/call` of a tool that the module registry declares (HC§6.9). Metadata only: no tool input and no reply
/// (HC-C3). Every timestamp is Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolCallRow {
    /// Unix seconds.
    pub ts: i64,
    pub session: String,
    /// The module id.
    pub module: String,
    /// The declared tool name.
    pub tool: String,
    /// False for an error reply or a tool failure.
    pub ok: bool,
    /// Stored as given; the read clamps it to 0 to [`LATENCY_MS_CAP`] (HC§6.13 (1)).
    pub latency_ms: i64,
}

/// The highest `latency_ms` that a read of `tool_calls` gives: one day. A stored value outside 0 to this cap (a row of
/// another program or a person) is clamped to the nearer limit (HC§6.13 (1)).
pub const LATENCY_MS_CAP: i64 = 86_400_000;

/// The call figures of one `(module, tool)` of `tool_calls` (HC§6.9), for the selected rows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallStats {
    pub module: String,
    pub tool: String,
    pub calls: u64,
    /// The rows with `ok = 0`.
    pub failed: u64,
    /// The median of the clamped latencies; for an even count, the lower middle value.
    pub median_ms: u64,
    pub max_ms: u64,
}

/// One agent's span on a work unit and round. Every timestamp is Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkUnitRow {
    pub unit: String,
    pub round: u32,
    pub session: String,
    pub agent_id: String,
    pub agent_type: Option<String>,
    /// Unix seconds.
    pub began_at: i64,
    /// Unix seconds.
    pub ended_at: Option<i64>,
    pub tool_calls: u32,
    pub failed_calls: u32,
    pub check_ran: bool,
    pub check_passed: bool,
    pub guard_events: BTreeMap<String, BTreeMap<String, u32>>,
    pub levels: BTreeMap<String, String>,
    pub verdict: Option<String>,
}

/// The upstream error of one passthrough request whose relayed upstream status is not 2xx (§14, FIX-10). No request
/// byte: `error_type` and `error_message` come from the upstream body only, scrubbed and capped.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UpstreamErrorRow {
    /// Unix seconds.
    pub ts: i64,
    pub session: String,
    pub request_class: Option<String>,
    pub model: String,
    pub status: u16,
    pub error_type: String,
    pub error_message: String,
}

/// One plugin of a plugin set (PH§6.8). Metadata only (PH-C3).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PluginSetRow {
    pub plugin: String,
    pub version: String,
    pub digest: String,
    /// The `zygo:host` interface major the plugin is bound to.
    pub interface: u32,
}

/// The id of a plugin set: the lowercase hex SHA-256 of the sorted rows, each field length-prefixed. The order of
/// `rows` does not change the id.
pub fn plugin_set_id(rows: &[PluginSetRow]) -> String {
    let mut sorted: Vec<&PluginSetRow> = rows.iter().collect();
    sorted.sort();
    let mut buf = Vec::new();
    buf.extend_from_slice(b"zygo-plugin-set-1\n");
    for r in sorted {
        for field in [r.plugin.as_bytes(), r.version.as_bytes(), r.digest.as_bytes()] {
            buf.extend_from_slice(&(field.len() as u64).to_be_bytes());
            buf.extend_from_slice(field);
        }
        buf.extend_from_slice(&r.interface.to_be_bytes());
    }
    sha256(&buf).iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of `data` as lowercase hex: the form of the file hashes of the plugin store manifest. The plugin host
/// checks store bytes with it (PH-7), as it may not add a hash dependency.
pub fn sha256_hex(data: &[u8]) -> String {
    sha256(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 (FIPS 180-4). The crate has no hash dependency; the set id needs a stable, collision-resistant hash.
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be,
        0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
        0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85,
        0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
        0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
        0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::sha256;

    fn hex(b: [u8; 32]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(hex(sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            hex(sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(hex(sha256(&[b'a'; 1000])), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }
}
