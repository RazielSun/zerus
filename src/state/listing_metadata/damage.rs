//! A malformed, completely read file is display evidence only, never a binding.
use super::*;
use serde::{Deserialize, Serialize};

pub(super) const LIMIT: usize = 16;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    kind: String,
    damaged: Issue,
    digest: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Issue {
    file: String,
    code: String,
}

pub(super) fn invalid_json(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<serde_json::Error>()
        .is_some_and(malformed)
}

pub(super) fn malformed(error: &serde_json::Error) -> bool {
    matches!(
        error.classify(),
        serde_json::error::Category::Syntax | serde_json::error::Category::Eof
    )
}

pub(super) fn encode(key: &Key) -> anyhow::Result<String> {
    key.validate()?;
    let damaged = Issue {
        file: key.0.clone(),
        code: "invalid_json".into(),
    };
    let digest = storage::label_key(&serde_json::to_string(&damaged)?);
    Ok(serde_json::to_string(&Envelope {
        kind: "damaged-binding-v1".into(),
        damaged,
        digest,
    })?)
}

pub(super) fn decode(key: &Key, value: Value) -> anyhow::Result<Value> {
    key.validate()?;
    let envelope: Envelope = serde_json::from_value(value)?;
    anyhow::ensure!(
        envelope.kind == "damaged-binding-v1"
            && envelope.damaged.file == key.0
            && envelope.damaged.code == "invalid_json"
            && envelope.digest == storage::label_key(&serde_json::to_string(&envelope.damaged)?),
        "Invalid damaged display evidence"
    );
    Ok(serde_json::to_value(envelope)?)
}

/// Optional observation around the existing canonical watch builder. It never
/// supplies records to an effect and never changes ordinary canonical readers.
pub(in crate::state) struct Capture {
    root: Directory,
    dirs: String,
    until: Instant,
    bytes: usize,
    files: usize,
    witnesses: Vec<(Key, String, Value)>,
    census_verified: bool,
}
impl Capture {
    pub(in crate::state) fn new(root: &Path, until: Instant) -> anyhow::Result<Self> {
        let root = checked(Directory::open(&crate::platform::canonical(root)?))?;
        let dirs = repair::directories_at(&root)?;
        Ok(Self {
            root,
            dirs,
            until,
            bytes: 0,
            files: 0,
            witnesses: Vec::new(),
            census_verified: false,
        })
    }
    pub(in crate::state) fn begin_records(&mut self) -> anyhow::Result<()> {
        self.dirs = repair::directories_at(&self.root)?;
        self.census_verified = false;
        Ok(())
    }
    pub(in crate::state) fn end_records(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(
            repair::directories_at(&self.root)? == self.dirs,
            "Session binding namespace changed during canonical display census"
        );
        self.census_verified = true;
        Ok(())
    }
    pub(in crate::state) fn observe(&mut self, relative: &Path) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.witnesses.len() < LIMIT,
            "Damaged session diagnostics exceed their bound"
        );
        let key = Key(relative
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Invalid damaged source"))?
            .replace('\\', "/"));
        key.validate()?;
        let (directory, file) = self.open(&key)?;
        let stamp = store::version(&file)?;
        checked(directory.verify())?;
        let observed = listing::selected_record(
            &self.root.path,
            &key.0,
            &json!({"native_stamp":stamp}),
            &mut self.bytes,
            &mut self.files,
            LIMIT,
            self.until,
        );
        match observed {
            Err(error) if invalid_json(&error) => {
                let issue = serde_json::from_str::<Value>(&encode(&key)?)?["damaged"].clone();
                self.witnesses.push((key, stamp, issue));
                Ok(())
            }
            Err(error) => Err(error),
            Ok(_) => anyhow::bail!("Session binding changed during damaged-source observation"),
        }
    }
    fn open(&self, key: &Key) -> anyhow::Result<(Directory, File)> {
        let mut directory = checked(Directory::open(&self.root.path))?;
        let path = Path::new(&key.0);
        for part in path.parent().unwrap().components() {
            directory = checked(directory.child(part.as_os_str().to_str().unwrap()))?;
        }
        let file = crate::platform::no_follow(std::fs::OpenOptions::new().read(true))
            .open(directory.path.join(path.file_name().unwrap()))?;
        anyhow::ensure!(
            file.metadata()?.is_file(),
            "Damaged source is not a regular file"
        );
        checked(directory.verify())?;
        Ok((directory, file))
    }
    pub(in crate::state) fn attach(&self, value: &mut Value) -> anyhow::Result<()> {
        if self.witnesses.is_empty() {
            return Ok(());
        }
        // Check the census under the original writer, before existing lifecycle
        // work may retire known bindings. Recheck issue objects at publication.
        anyhow::ensure!(
            self.census_verified,
            "Session display census was not verified"
        );
        for (key, stamp, _) in &self.witnesses {
            anyhow::ensure!(
                Instant::now() < self.until,
                "Damaged-source verification timed out"
            );
            let (directory, file) = self.open(key)?;
            anyhow::ensure!(
                store::version(&file)? == *stamp,
                "Damaged session binding changed before publication"
            );
            checked(directory.verify())?;
        }
        checked(self.root.verify())?;
        value["session_issues"] = json!(self
            .witnesses
            .iter()
            .map(|(_, _, issue)| issue)
            .collect::<Vec<_>>());
        for (_, _, issue) in &self.witnesses {
            eprintln!(
                "hgs: cannot read session binding {}: invalid JSON",
                string(issue, "file")
            );
        }
        Ok(())
    }
}
