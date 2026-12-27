//! Per-process HTTP body counters. Fixed names only, never raw request paths,
//! identities, query strings, headers or message contents.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

const NAMES: [&str; 9] = [
    "snapshot",
    "catalog",
    "membership",
    "routes",
    "signals",
    "poll",
    "events",
    "command",
    "other",
];

#[derive(Default)]
struct Total {
    calls: AtomicU64,
    request: AtomicU64,
    response: AtomicU64,
}

pub struct Traffic {
    totals: [Total; NAMES.len()],
    started: Instant,
    last: AtomicU64,
}

impl Default for Traffic {
    fn default() -> Self {
        Self {
            totals: Default::default(),
            started: Instant::now(),
            last: AtomicU64::new(0),
        }
    }
}

impl Traffic {
    pub fn record(&self, path: &str, request: u64, response: u64) {
        let path = path.split('?').next().unwrap_or_default();
        let kind = match path {
            "/v2/node/snapshot" => 0,
            "/v2/computers" => 1,
            "/v2/node/membership" | "/v2/membership" => 2,
            "/v2/node/routes" => 3,
            "/v2/node/signals" => 4,
            "/v2/node/requests" => 5,
            "/v2/events" => 6,
            "/v2/requests" => 7,
            _ if path.starts_with("/v2/node/requests/") || path.starts_with("/v2/requests/") => 7,
            _ => 8,
        };
        let row = &self.totals[kind];
        row.calls.fetch_add(1, Relaxed);
        row.request.fetch_add(request, Relaxed);
        row.response.fetch_add(response, Relaxed);
        let at = self.started.elapsed().as_secs();
        let last = self.last.load(Relaxed);
        if at.saturating_sub(last) >= 300
            && self
                .last
                .compare_exchange(last, at, Relaxed, Relaxed)
                .is_ok()
        {
            eprintln!("Mobile HTTP body totals after {at}s {}", self.snapshot());
        }
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let mut result = serde_json::json!({});
        for (kind, total) in NAMES.iter().zip(&self.totals) {
            result[*kind] = serde_json::json!({"calls":total.calls.load(Relaxed),"request_bytes":total.request.load(Relaxed),"response_bytes":total.response.load(Relaxed)});
        }
        result
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bounded_traffic_totals_omit_all_request_data() {
        let t = super::Traffic::default();
        t.record("/v2/computers?known=private", 0, 500);
        t.record("/v2/computers", 0, 30);
        t.record("/v2/node/requests/private/result", 23, 4);
        t.record("/v2/node/snapshot", 12, 4);
        let totals = t.snapshot();
        assert_eq!(totals["catalog"]["response_bytes"], 530);
        assert_eq!(totals["catalog"]["calls"], 2);
        assert_eq!(totals["command"]["request_bytes"], 23);
        assert_eq!(totals["snapshot"]["request_bytes"], 12);
        assert!(!totals.to_string().contains("private"));
    }
}
