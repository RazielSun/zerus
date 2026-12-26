//! Only public final replies enter here. Use Markdown source ranges so code,
//! ordinary prose and web URLs never turn into reads on the session computer.
use super::activity::{Host, Identity};
use super::{Attachment, Result, FILE_READ};
use crate::session_files::media::{kind, Kind};
use pulldown_cmark::{Event, Options, Parser, Tag};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;
use zerus_client_core::{
    attachments::{self, MAX_ATTACHMENT_BYTES},
    paths::Style,
    session_file_reference, Exit, Invocation,
};

// Same bounds as Activity's markdown.ts and media.ts.
const MAX_SOURCE: usize = 200_000;
const MAX_FILES: usize = 12;

#[derive(Clone, Debug, Serialize)]
pub(super) struct Reference {
    pub path: String,
    document: bool,
}

fn reference(href: &str, title: &str) -> Option<Reference> {
    let drive = href.strip_prefix("file:///").unwrap_or(href);
    let style = if matches!(drive.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
    {
        Style::Windows
    } else {
        Style::Posix
    };
    let target = session_file_reference::parse(href, style);
    if !target.valid() || target.path.ends_with(['/', '\\']) {
        return None;
    }
    let document = !matches!(kind(&target.path), Kind::Image | Kind::Animation);
    if document && (title != "attachment" || !target.location.is_empty()) {
        return None;
    }
    Some(Reference {
        path: target.path,
        document,
    })
}

pub(super) fn extract(text: &str) -> Option<(String, Vec<Reference>)> {
    if !text.contains('[') || text.encode_utf16().count() > MAX_SOURCE {
        return None;
    }
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut files: Vec<Reference> = Vec::new();
    let mut out = String::new();
    let mut end = 0;
    let mut labels = Vec::new();
    let mut events = Parser::new_ext(text, options).into_offset_iter().peekable();
    while let Some((event, range)) = events.next() {
        let Event::Start(
            Tag::Image {
                dest_url, title, ..
            }
            | Tag::Link {
                dest_url, title, ..
            },
        ) = event
        else {
            continue;
        };
        let Some(file) = reference(&dest_url, &title) else {
            continue;
        };
        if !files.iter().any(|old| old.path == file.path) {
            if files.len() == MAX_FILES {
                break;
            }
            files.push(file);
        }
        let mut label = String::new();
        while events
            .peek()
            .is_some_and(|(_, inner)| inner.end <= range.end)
        {
            if let Some((Event::Text(part) | Event::Code(part), _)) = events.next() {
                label.push_str(&part);
            }
        }
        out.push_str(&text[end..range.start]);
        let before = text[..range.start].trim_end_matches([' ', '\t']);
        let after = text[range.end..].trim_start_matches([' ', '\t', '\r']);
        if (before.is_empty() || before.ends_with('\n'))
            && (after.is_empty() || after.starts_with('\n'))
        {
            if !label.is_empty() && label != dest_url.as_ref() {
                labels.push(label);
            }
        } else {
            out.push_str(&label);
        }
        end = range.end;
    }
    if files.is_empty() {
        return None;
    }
    out.push_str(&text[end..]);
    let caption = if out.trim().is_empty() {
        labels.join("\n")
    } else {
        out.trim().to_owned()
    };
    Some((caption, files))
}

pub(super) fn digest(file: &Attachment) -> String {
    format!("{:x}", Sha256::digest(&file.bytes))
}

impl Host {
    pub(super) fn read_reply_file(
        &self,
        id: &Identity,
        run: &str,
        file: &Reference,
    ) -> Result<Attachment> {
        let row = self.current(id)?;
        if row.run_id.as_deref() != Some(run) {
            return Err(super::activity::GAP);
        }
        let inv = invocation(id, &row.name, run, file);
        let exit = zerus_client_core::run_limited(
            &zerus_client_core::default_hgs(),
            &inv,
            &[],
            zerus_client_core::reads::ATTACHMENT_LIMIT,
        )
        .map_err(|_| FILE_READ)?;
        if self.current(id)?.run_id != row.run_id {
            return Err(super::activity::GAP);
        }
        let Exit::Code {
            code: 0, stdout, ..
        } = exit
        else {
            return Err(FILE_READ);
        };
        decode(
            &stdout,
            id,
            &row.name,
            run,
            file,
            inv.request_id.as_deref().ok_or(FILE_READ)?,
        )
    }
}

fn invocation(id: &Identity, name: &str, run: &str, file: &Reference) -> Invocation {
    let s = &id.selection;
    let mut args = Vec::new();
    if !s.computer.is_empty() {
        args.push(format!("@{}", s.computer));
    }
    args.extend(["file-read".into(), name.into(), "--json".into()]);
    zerus_client_core::worktrees::guard(&mut args, &id.machine);
    let request = uuid::Uuid::new_v4().to_string();
    let mut body = json!({
        "request_id": request,
        "expected_run_id": run,
        "expected_conversation_id": s.conversation,
        "path": file.path,
    });
    if file.document {
        // Older CLIs reject the extra field, never downgrade to an unrestricted read.
        body["reply_document"] = Value::Bool(true);
    }
    Invocation {
        args,
        stdin: Some(body.to_string().into_bytes()),
        timeout: Duration::from_secs(30),
        request_id: Some(request),
    }
}

pub(super) fn decode(
    bytes: &[u8],
    id: &Identity,
    name: &str,
    run: &str,
    file: &Reference,
    request: &str,
) -> Result<Attachment> {
    let mut response: Value = serde_json::from_slice(bytes).map_err(|_| FILE_READ)?;
    if response["request_id"] != request
        || response["name"] != name
        || response["run_id"] != run
        || response["conversation_id"] != id.selection.conversation
        || response["requested_path"] != file.path
        || !response["archive_id"].is_null()
        || !response["agent_id"].is_null()
        || !response["bytes"]
            .as_u64()
            .is_some_and(|n| (1..=MAX_ATTACHMENT_BYTES as u64).contains(&n))
    {
        return Err(FILE_READ);
    }
    let mut attachment: Attachment = serde_json::from_value(json!({
        "name": response["file_name"].take(),
        "mime": "",
        "data_base64": response["data_base64"].take(),
    }))
    .map_err(|_| FILE_READ)?;
    if response["bytes"] != attachment.bytes.len() || response["sha256"] != digest(&attachment) {
        return Err(FILE_READ);
    }
    attachment.mime = attachments::sniff(&attachment.bytes);
    if !file.document
        && (!matches!(
            attachment.mime.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/bmp" | "image/gif"
        ) || attachments::image::dimensions(&attachment.bytes).is_none())
    {
        return Err(FILE_READ);
    }
    Ok(attachment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messaging::Selection;

    #[test]
    fn uses_activity_picture_links_and_keeps_prose() {
        let text = "Before [home](/work/shots/home.png) and ![after](after.webp).\n\n- [spinner](assets/spin.gif)\n\n> [home](/work/shots/home.png#again)\n\n| shot |\n| --- |\n| [table](t/cell.jpg) |";
        let (caption, files) = extract(text).unwrap();
        assert_eq!(
            files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            [
                "/work/shots/home.png",
                "after.webp",
                "assets/spin.gif",
                "t/cell.jpg"
            ]
        );
        assert!(caption.starts_with("Before home and after."));
        assert!(!caption.contains("/work"));
        assert_eq!(
            extract("![my screenshot](file:///tmp/one%20two.PNG)")
                .unwrap()
                .0,
            "my screenshot"
        );
        let (caption, files) =
            extract("Скриншот\n\n![](<folder/a b.jpg>)\n[Download](out.zip \"attachment\")")
                .unwrap();
        assert_eq!(caption, "Скриншот");
        assert_eq!(files[0].path, "folder/a b.jpg");
        assert!(files[1].document);
        assert_eq!(
            reference("file:///C:/work/screen.bmp:12", "").unwrap().path,
            "C:/work/screen.bmp"
        );
    }

    #[test]
    fn keeps_examples_web_links_and_normal_file_references_as_text() {
        for text in [
            "![photo](https://example.com/image.jpg)",
            "[code](src/main.rs:12)",
            "[report](a.pdf)",
            "/tmp/screen.png",
            "[a](//example.com/a.png)",
            "[x](file://host/a.png)",
            "`![example](example.png)`",
            "```markdown\n![example](example.png)\n```",
            "    ![example](example.png)",
            "[example](data:image/png;base64,abc)",
            "[s](zerus://session?other.png)",
        ] {
            assert!(extract(text).is_none(), "{text}");
        }
        let many = (0..20)
            .map(|i| format!("![{i}](img-{i}.png)\n"))
            .collect::<String>();
        assert_eq!(extract(&many).unwrap().1.len(), MAX_FILES);
    }

    #[test]
    fn machine_guarded_file_read_checks_identity_content_and_size() {
        let id = Identity {
            machine: "machine".into(),
            launch: None,
            selection: Selection {
                computer: "peer".into(),
                session: "s".into(),
                run: "old".into(),
                conversation: "c".into(),
            },
        };
        let file = reference("shots/screen.png", "").unwrap();
        let inv = invocation(&id, "fixture", "run", &file);
        assert_eq!(
            inv.args,
            [
                "@peer",
                "--expect-machine",
                "machine",
                "file-read",
                "fixture",
                "--json"
            ]
        );
        let input: Value = serde_json::from_slice(inv.stdin.as_ref().unwrap()).unwrap();
        assert_eq!(input["expected_run_id"], "run");
        assert_eq!(input["expected_conversation_id"], "c");
        assert_eq!(input["path"], file.path);
        let request = inv.request_id.unwrap();
        let png = Attachment {
            name: "screen.png".into(),
            mime: "image/png".into(),
            bytes: b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01"
                .to_vec()
                .into(),
            reference: String::new(),
        };
        let reply = json!({"request_id":request,"name":"fixture","conversation_id":"c","run_id":"run",
            "requested_path":file.path,"file_name":"screen.png","sha256":digest(&png),
            "bytes":png.bytes.len(),"data_base64":json!(png)["data_base64"]});
        let read = |r: &Value| {
            decode(
                &serde_json::to_vec(r).unwrap(),
                &id,
                "fixture",
                "run",
                &file,
                &request,
            )
        };
        assert_eq!(read(&reply), Ok(png));
        for key in [
            "request_id",
            "name",
            "run_id",
            "conversation_id",
            "requested_path",
            "sha256",
            "bytes",
            "data_base64",
        ] {
            let mut other = reply.clone();
            other[key] = json!("wrong");
            assert_eq!(read(&other), Err(FILE_READ), "{key}");
        }
        let mut other = reply;
        other["bytes"] = json!(4);
        other["sha256"] = json!(format!("{:x}", Sha256::digest(b"text")));
        other["data_base64"] = json!("dGV4dA==");
        assert_eq!(read(&other), Err(FILE_READ));
    }
}
