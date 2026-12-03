//! Pre-read ordinary compact-row screens within the original listing cut.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const WORKERS: usize = 4;

pub(super) fn capture<'a>(
    batch: &'a [(String, Value)],
    live: &[Value],
    snapshot: &Snapshot,
    archived: &[Value],
    until: Instant,
) -> BTreeMap<&'a str, Vec<u8>> {
    let mut unclaimed: BTreeSet<_> = live.iter().map(|row| string(row, "name")).collect();
    let mut jobs = Vec::new();
    for (source, seed) in batch {
        let record = &seed["record"];
        if seed.get("damaged").is_some()
            || source.starts_with("dsh/")
            || source.starts_with("opencode/")
            || record["backend"] == "agy"
            || archive::equivalent(record, archived)
            || !matches(record, panes_of(snapshot, record))
            || !unclaimed.remove(terminal_name(record))
        {
            continue;
        }
        // A matched canonical row claims its terminal too, even though its
        // screen still belongs to the serial path.
        if record["_listing"]["live_public"] == true {
            jobs.push((source.as_str(), string(record, "pane")));
        }
    }
    if jobs.len() < 2 {
        return BTreeMap::new();
    }
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..jobs.len().min(WORKERS))
            .filter_map(|index| {
                let jobs = &jobs;
                std::thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        jobs.iter()
                            .skip(index)
                            .step_by(WORKERS)
                            .take_while(|_| Instant::now() < until)
                            .filter_map(|&(source, pane)| {
                                backend::current()
                                    .capture_until(
                                        pane,
                                        backend::Capture::Plain,
                                        until,
                                        kimi_tui_choice::PLAIN_SCREEN_LIMIT,
                                    )
                                    .ok()
                                    .map(|screen| (source, screen))
                            })
                            .collect::<Vec<_>>()
                    })
                    .ok()
            })
            .collect();
        // A failed worker leaves no screen for its rows. They use the normal
        // serial capture, or the original cut deadline refuses the projection.
        workers
            .into_iter()
            .filter_map(|worker| worker.join().ok())
            .flatten()
            .collect()
    })
}
