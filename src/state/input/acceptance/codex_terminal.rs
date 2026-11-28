//! Capture the original Codex turn from the rollout while Send owns Root.
//! A later hook can only consume this witness, never supply a missing one.
use super::{codex_header, codex_turn, stamp, timestamp};
use crate::state::string;
use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const APPEND_LIMIT: u64 = 64 << 10;
const OBSERVE_FOR: Duration = Duration::from_millis(120);

pub(in crate::state::input) struct BeforeEnter {
    file: File,
    path: PathBuf,
    device: u64,
    inode: u64,
    offset: u64,
}

fn open(path: &Path) -> Option<File> {
    crate::platform::no_follow(OpenOptions::new().read(true))
        .open(path)
        .ok()
}

impl BeforeEnter {
    pub(in crate::state::input) fn capture(record: &Value) -> Option<Self> {
        let path = Path::new(string(record, "transcript"));
        let conversation = string(record, "conversation_id");
        if record["agent"] != "codex" || conversation.is_empty() || !path.is_absolute() {
            return None;
        }
        let mut file = open(path)?;
        let before @ (device, inode, offset, _) = stamp(&file)?;
        codex_header(&mut file, conversation)?;
        // The append starts at a complete row of the same held rollout.
        file.seek(SeekFrom::Start(offset.checked_sub(1)?)).ok()?;
        let mut last = [0];
        file.read_exact(&mut last).ok()?;
        if last != [b'\n'] || stamp(&file)? != before {
            return None;
        }
        Some(Self {
            file,
            path: path.into(),
            device,
            inode,
            offset,
        })
    }

    pub(in crate::state::input) fn turn_after(
        mut self,
        enter_at: f64,
        started: Instant,
    ) -> Option<Value> {
        let until = started + OBSERVE_FOR;
        while Instant::now() < until {
            if let Some(turn) = self.read_turn(enter_at)? {
                return (Instant::now() < until).then_some(turn);
            }
            let remaining = until.saturating_duration_since(Instant::now());
            std::thread::sleep(remaining.min(Duration::from_millis(5)));
        }
        None
    }

    // Some(None) means there is no complete new turn yet. An invalid or
    // replaced source abandons the witness immediately.
    fn read_turn(&mut self, enter_at: f64) -> Option<Option<Value>> {
        let current @ (device, inode, end, _) = stamp(&self.file)?;
        let len = end.checked_sub(self.offset)?;
        if (device, inode) != (self.device, self.inode) || len > APPEND_LIMIT {
            return None;
        }
        if len == 0 {
            return Some(None);
        }
        self.file.seek(SeekFrom::Start(self.offset)).ok()?;
        let mut append = vec![0; len as usize];
        self.file.read_exact(&mut append).ok()?;
        if stamp(&self.file)? != current {
            return Some(None);
        }
        for line in append.split_inclusive(|byte| *byte == b'\n') {
            if !line.ends_with(b"\n") {
                return Some(None);
            }
            let row: Value = serde_json::from_slice(line).ok()?;
            if row["type"] == "gap" {
                return None;
            }
            let payload = &row["payload"];
            if row["type"] == "event_msg"
                && matches!(string(payload, "type"), "task_started" | "turn_started")
            {
                // Never skip a possibly earlier turn or use a replaced path.
                return (timestamp(&row)? >= enter_at && stamp(&open(&self.path)?)? == current)
                    .then(|| codex_turn(payload))
                    .flatten()
                    .map(Some);
            }
        }
        Some(None)
    }
}
