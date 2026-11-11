#![allow(dead_code)]

use ccstatuskit::probes::{MemInfo, Probes};
use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use std::collections::HashMap;
use std::path::Path;

/// Deterministic probe stub: fixed clock, canned memory, canned command
/// outputs keyed by `"program arg1 arg2 …"`.
pub struct FakeProbes {
    pub hm: (u8, u8),
    pub now: DateTime<Utc>,
    /// Fixed local offset applied by `to_local` (real probes resolve the
    /// offset per instant via the system time zone).
    pub offset: FixedOffset,
    pub mem: Option<MemInfo>,
    pub cmd: HashMap<String, String>,
}

impl Default for FakeProbes {
    fn default() -> Self {
        Self {
            hm: (0, 0),
            // 2025-02-01 12:00 UTC (= 21:00 at the +09:00 offset below).
            // The full.json resets_at fixtures sit 4h and 5d4h ahead.
            now: Utc.with_ymd_and_hms(2025, 2, 1, 12, 0, 0).unwrap(),
            offset: FixedOffset::east_opt(9 * 3600).unwrap(),
            mem: None,
            cmd: HashMap::new(),
        }
    }
}

impl FakeProbes {
    pub fn with_cmd(mut self, invocation: &str, stdout: &str) -> Self {
        self.cmd.insert(invocation.to_string(), stdout.to_string());
        self
    }
}

impl Probes for FakeProbes {
    fn local_hm(&self) -> (u8, u8) {
        self.hm
    }

    fn now_utc(&self) -> DateTime<Utc> {
        self.now
    }

    fn to_local(&self, utc: DateTime<Utc>) -> DateTime<FixedOffset> {
        utc.with_timezone(&self.offset)
    }

    fn memory(&self) -> Option<MemInfo> {
        self.mem
    }

    fn run(
        &self,
        program: &str,
        args: &[&str],
        _envs: &[(&str, &str)],
        _cwd: Option<&Path>,
    ) -> Option<String> {
        let key = std::iter::once(program)
            .chain(args.iter().copied())
            .collect::<Vec<_>>()
            .join(" ");
        self.cmd.get(&key).cloned()
    }
}
