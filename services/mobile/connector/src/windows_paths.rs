//! Drive-rooted Windows paths cross the mobile boundary as /C:/folder.
//! Only known path fields are translated. Labels, Git refs and request IDs
//! are never rewritten. Keep the existing request and receipt comparison.
use crate::execute::Failure;
use crate::native::{Call, Native};
use crate::runtime::Connector;
use serde_json::{json, Value};

fn invalid() -> Failure {
    Failure::text("Choose a local Windows drive folder without links or device names")
}

fn component(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !name.is_empty()
        && name == name.trim()
        && !name.ends_with('.')
        && !name
            .chars()
            .any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c))
        && !matches!(
            stem.as_str(),
            "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
        )
        && !matches!(
            port,
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        )
}

pub(crate) fn native_path(path: &str) -> Result<String, Failure> {
    let drive = path.strip_prefix('/').ok_or_else(invalid)?;
    if !matches!(drive.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
        || path.len() > 4096
    {
        return Err(invalid());
    }
    if drive.len() == 2 {
        return Ok(format!("{drive}\\"));
    }
    if drive.as_bytes()[2] != b'/' || !drive[3..].split('/').all(component) {
        return Err(invalid());
    }
    Ok(drive.replace('/', "\\"))
}

fn wire(value: &mut Value) -> Result<(), Failure> {
    if value.is_null() || value.as_str() == Some("") {
        return Ok(());
    }
    let raw = value.as_str().ok_or_else(invalid)?;
    if !matches!(raw.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic()) {
        return Err(invalid());
    }
    let path = format!("/{}", raw.replace('\\', "/"));
    let path = if raw.len() == 3 { &path[..3] } else { &path };
    native_path(path)?;
    *value = json!(path);
    Ok(())
}

/// Native file-read keeps its Windows spelling. Only the mobile receipt
/// uses slash-rooted paths. Do not change the original requested_path.
pub(crate) fn document_path(result: &mut Value) -> Result<(), Failure> {
    let path = result.get_mut("path").ok_or_else(invalid)?;
    let raw = path.as_str().ok_or_else(invalid)?;
    let drive = raw.strip_prefix('/').unwrap_or(raw);
    if !matches!(drive.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic())
        || !drive[3..].split(['\\', '/']).all(component)
    {
        return Err(invalid());
    }
    *path = json!(format!("/{}", drive.replace('\\', "/")));
    Ok(())
}

fn project(result: &mut Value) -> Result<(), Failure> {
    if result.get("parent").and_then(Value::as_str) == Some("/") {
        result["parent"] = result["path"].clone();
    }
    for key in [
        "path",
        "requested_path",
        "root",
        "common_dir",
        "selected_root",
        "parent",
        "home",
    ] {
        if let Some(value) = result.get_mut(key) {
            wire(value)?;
        }
    }
    for key in ["directories", "worktrees"] {
        if let Some(rows) = result.get_mut(key).and_then(Value::as_array_mut) {
            for row in rows {
                wire(row.get_mut("path").ok_or_else(invalid)?)?;
            }
        }
    }
    Ok(())
}

impl<N: Native + 'static> Connector<N> {
    /// Called only by the fixed folder, Git status and worktree routes.
    /// Convert positional fields by index so a branch named like an option
    /// cannot change which arguments are interpreted as paths.
    pub(crate) async fn folder_call(&self, mut call: Call) -> Result<Value, Failure> {
        if !self.flags.get().windows_gateway {
            return self.call(call).await;
        }
        let args = &mut call.argv;
        match (args[0].as_str(), args.len()) {
            ("dirs", 2) => {
                if args[1] != "~" {
                    args[1] = native_path(&args[1])?;
                }
                args.insert(1, "--mobile".into());
            }
            ("dirs", 5) if args[1] == "--create" => {
                args[2] = native_path(&args[2])?;
                args.insert(1, "--mobile".into());
            }
            ("git-status", 4) | ("worktrees", 5) => args[2] = native_path(&args[2])?,
            ("worktrees", 16) if args[1] == "create" => {
                for index in [3, 5, 11] {
                    args[index] = native_path(&args[index])?;
                }
            }
            _ => return Err(invalid()),
        }
        let mut result = self.call(call).await?;
        project(&mut result)?;
        Ok(result)
    }
}

#[test]
fn drive_paths_preserve_names_and_refuse_ambiguous_forms() {
    for name in ["/C:", "/C:/notes/a b", "/d:/one/проект"] {
        let mut path = json!(native_path(name).unwrap());
        wire(&mut path).unwrap();
        assert_eq!(path, name);
    }
    for name in [
        "/home/user",
        "//host/share",
        "/C:/a:b",
        "/C:cwd",
        "/C:/..",
        "/C:/Lpt¹.tmp",
        "/D:/AUX",
        "/C:/bad.",
        "/C:/x\\y",
        "/C://double",
    ] {
        assert!(native_path(name).is_err(), "{name}");
    }
}
