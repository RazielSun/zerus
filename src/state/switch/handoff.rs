//! One original Archive Switch allocation and its recovery evidence.
use super::*;
use serde::{Deserialize, Serialize};

const LIMIT: usize = 32 * 1024;

pub(in crate::state) struct Handoff {
    path: PathBuf,
    _guard: storage::Guard,
    attempt: Option<Attempt>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attempt {
    version: u8,
    pub source: Value,
    intent: Value,
    pub target: startup::Target,
    pub final_name: String,
    pub archive: String,
    pub frontier: Option<transfer::Frontier>,
    pub proof: Option<Proof>,
    pub pausing: bool,
    pub complete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exit: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Proof {
    pub ready: startup::Ready,
    pub terminal: String,
}

impl Handoff {
    pub(super) fn open(name: &str, run: &str, conversation: &str) -> Result<Self> {
        let key = storage::label_key(&json!([name, run, conversation]).to_string());
        let path = root().join("switch-handoffs").join(format!("{key}.json"));
        let guard = lock(Some(&path.with_extension("lock")))?;
        let attempt: Option<Attempt> = match storage::bounded_bytes(
            &path, LIMIT as u64, "Switch attempt is not a regular file", "Switch attempt exceeds its size limit",
        ) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes).map_err(|e| e.to_string())?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.to_string()),
        };
        if attempt.as_ref().is_some_and(|a| a.version != 1
            || a.source["name"] != name || a.source["run_id"] != run
            || a.source["conversation_id"] != conversation) {
            return Err("Switch attempt has a different source identity".into());
        }
        Ok(Self { path, _guard: guard, attempt })
    }

    pub(super) fn existing(&mut self, intent: &Value, scoped: bool) -> Result<bool> {
        let Some(attempt) = &mut self.attempt else { return Ok(false); };
        // Admission is durable before the only call that can spawn a terminal.
        if attempt.frontier.is_none() && attempt.proof.is_none() && !attempt.pausing && !attempt.complete {
            return Ok(false);
        }
        if attempt.retire_exit(&self.path).map_err(|error| attempt.pending(&error))? {
            return Ok(false);
        }
        if !scoped || &attempt.intent != intent {
            return Err(attempt.pending("Use the original Switch request with its run and conversation IDs"));
        }
        Ok(true)
    }

    pub(super) fn retired_run(&self) -> Option<&str> {
        self.attempt.as_ref().filter(|attempt| attempt.exit.is_some()).map(|attempt| attempt.target.run.as_str())
    }

    pub(in crate::state) fn reserve(&mut self, source: &Value, intent: &Value, final_name: &str,
        target: &startup::Target) -> Result<()> {
        if let Some(previous) = self.attempt.as_ref().filter(|attempt| attempt.exit.is_some()) {
            previous.check_retry_source()?;
        }
        self.attempt.insert(Attempt {
            version: 1,
            source: json!({"name":source["name"], "session_id":source["session_id"],
                "run_id":source["run_id"], "conversation_id":source["conversation_id"],
                "layout":source["layout"], "renamed_at":source["renamed_at"]}),
            intent: intent.clone(), target: target.clone(), final_name: final_name.into(),
            archive: uuid::Uuid::new_v4().to_string(), frontier: None, proof: None,
            pausing: false, complete: false, exit: None,
        }).save(&self.path)
    }

    pub(in crate::state) fn admit(&mut self, copy: &transfer::Copy) -> Result<()> {
        let attempt = self.attempt.as_mut().ok_or("Switch has no reserved attempt")?;
        attempt.frontier = Some(copy.source.clone());
        attempt.save(&self.path)
    }

    pub(super) fn run(&mut self) -> Result<i32> {
        let attempt = self.attempt.as_mut().ok_or("Switch has no recorded attempt")?;
        if !attempt.complete {
            if attempt.proof.is_none() {
                match attempt.target.observe() {
                    startup::Outcome::Ready(ready) => {
                        let terminal = attempt.target.recheck(&ready).and_then(|record| terminal_id(&record))
                            .map_err(|error| attempt.pending(&error))?;
                        attempt.proof = Some(Proof { ready: *ready, terminal });
                        attempt.save(&self.path)?;
                    }
                    startup::Outcome::Exited(exit) => {
                        let detail = format!("{} exited before Codex was ready ({exit})", attempt.target.name);
                        return Err(match attempt.retire_exit(&self.path) {
                            Ok(true) => format!("{detail}; original {} was kept. Run Switch again to retry.",
                                string(&attempt.source, "name")),
                            Ok(false) => attempt.pending(&detail),
                            Err(error) => attempt.pending(&format!("{detail}; {error}")),
                        });
                    }
                    startup::Outcome::Unknown => {
                        eprintln!("{}", attempt.pending(&format!("{} startup unconfirmed for run {}; check Terminal before trying again. Original {} was kept.",
                            attempt.target.name, attempt.target.run, string(&attempt.source, "name"))));
                        return Ok(zerus_client_core::actions::SWITCH_STARTUP_UNKNOWN);
                    }
                }
            }
            super::finish_archive(attempt, &self.path).map_err(|error| attempt.pending(&error))?;
        }
        println!("hgs: archived {} ({})", string(&attempt.source, "name"), attempt.archive);
        println!("hgs: switched {} to {} with its conversation", string(&attempt.source, "name"), attempt.final_name);
        Ok(0)
    }
}

impl Attempt {
    fn check_retry_source(&self) -> Result<()> {
        let source = storage::current_of(&self.source)?.ok_or("The original Switch source is unavailable")?;
        session_action::Scope::for_record(&self.source).check(&source)?;
        if source["renamed_at"] != self.source["renamed_at"] || self.archived_body()?.is_some()
            || archive::contains_selected(&source)?
        {
            return Err("The original was archived or renamed; a fresh Switch was refused".into());
        }
        Ok(())
    }

    fn retire_exit(&mut self, path: &Path) -> Result<bool> {
        if self.pausing || self.complete || (self.exit.is_none() && self.target.exit_record().is_none()) {
            return Ok(false);
        }
        let _guard = lock(None)?;
        self.check_retry_source()?;
        let Some((record, exit)) = self.target.exit_record() else {
            if self.exit.is_some() && self.target.present()? {
                return Err("The retired target's identity changed; review its saved binding".into());
            }
            return Ok(self.exit.is_some());
        };
        if terminal_live(&live()?, &record)? || supervisor::owned_pending(&record)
            || !attempts::identities_gone(&record) || processes::any_live(&record, None)
            || terminating::pending(&record)
        {
            return Ok(false);
        }
        if self.exit.is_none() {
            self.exit = Some(exit);
            self.save(path)?;
        }
        attempts::retire_switch_target(&record)?;
        Ok(true)
    }

    pub(super) fn save(&self, path: &Path) -> Result<()> {
        let value = serde_json::to_string(self).map_err(|e| e.to_string())?;
        if value.len() > LIMIT { return Err("Switch attempt exceeds its size limit".into()); }
        atomic(path, &value)
    }

    pub(super) fn archived_body(&self) -> Result<Option<Value>> {
        match std::fs::symlink_metadata(archive::path(&self.archive)?) {
            Ok(_) => archive::read_archive(string(&self.source, "name"), &self.archive).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn pending(&self, reason: &str) -> String {
        let terminal = self.proof.as_ref().map(|p| format!(" terminal {}", p.terminal)).unwrap_or_default();
        let archive = self.archived_body().ok().flatten().filter(|body| {
            session_action::Scope::for_record(&self.source).check_base(body).is_ok()
        }).map(|_| format!(", original archive {}", self.archive)).unwrap_or_default();
        format!("{reason}; Switch pending for staged target {}{terminal}{archive}. Nothing will be repeated automatically.", self.target.name)
    }
}

impl Proof {
    pub(super) fn recheck(&self, target: &startup::Target) -> Result<Value> {
        let record = target.recheck(&self.ready)?;
        if terminal_id(&record)? != self.terminal {
            return Err("The staged Codex terminal identity changed".into());
        }
        Ok(record)
    }
}

fn terminal_id(record: &Value) -> Result<String> {
    backend::current().pane_info(
        backend::Target::Pane(string(record, "pane")), &[backend::PaneField::SessionId],
    ).map(|info| info.value().to_owned())
}
