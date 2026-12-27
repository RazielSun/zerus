//! Telegram captions and progress use text plus UTF-16 entities. Keep the
//! original Markdown outside this module for the durable delivery cursor.
use super::{markdown, prefix, Part};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::Serialize;

// Keep a link, emphasis or code block intact when it straddles the limit.
// A caption may be empty: the ordinary text sender then gets the full reply.
pub(super) fn fit(source: &str, limit: usize) -> &str {
    let head = prefix(source, limit);
    if head.len() == source.len() || !(markdown(head) || head.contains('[')) {
        return head;
    }
    let context = prefix(source, 32768);
    for (event, range) in Parser::new_ext(context, Options::ENABLE_STRIKETHROUGH).into_offset_iter()
    {
        if range.start >= head.len() {
            break;
        }
        if range.end > head.len()
            && matches!(
                event,
                Event::Code(_)
                    | Event::Start(
                        Tag::Strong
                            | Tag::Emphasis
                            | Tag::Strikethrough
                            | Tag::CodeBlock(_)
                            | Tag::Link { .. }
                            | Tag::Image { .. }
                            | Tag::Heading { .. }
                    )
            )
        {
            return &source[..range.start];
        }
    }
    head
}

#[derive(Clone, Serialize)]
pub(super) struct Entity {
    #[serde(rename = "type")]
    kind: &'static str,
    offset: usize,
    length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

#[derive(Default)]
pub(super) struct Formatted {
    pub text: String,
    pub entities: Vec<Entity>,
    units: usize,
}

impl Formatted {
    fn push(&mut self, text: &str) {
        self.units += text.encode_utf16().count();
        self.text.push_str(text);
    }

    fn open(&self, kind: &'static str) -> Entity {
        Entity {
            kind,
            offset: self.units,
            length: 0,
            url: None,
        }
    }

    fn close(&mut self, mut span: Entity, outer: &[Entity]) {
        if self.units > span.offset && !outer.iter().any(|e| e.kind == span.kind) {
            span.length = self.units - span.offset;
            self.entities.push(span);
        }
    }

    // Telegram forbids code inside other formatting. Resume styles after code.
    fn code(&mut self, active: &mut [Entity], kind: &'static str, text: &str) {
        for (i, span) in active.iter().enumerate() {
            self.close(span.clone(), &active[..i]);
        }
        let code = self.open(kind);
        self.push(text);
        self.close(code, &[]);
        for span in active {
            span.offset = self.units;
        }
    }

    fn markdown(&mut self, source: &str) {
        let mut active = Vec::new();
        let mut events = Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH)
            .into_offset_iter()
            .peekable();
        let mut end = 0;
        while let Some((event, range)) = events.next() {
            // Preserve the source layout between blocks, including blank
            // lines and list markers. Only consume syntax we can render.
            let (kind, url) = match event {
                Event::Start(Tag::Strong | Tag::Heading { .. }) => ("bold", None),
                Event::Start(Tag::Emphasis) => ("italic", None),
                Event::Start(Tag::Strikethrough) => ("strikethrough", None),
                Event::Start(Tag::Link { dest_url, .. }) => {
                    let Some(url) = tauri::Url::parse(&dest_url)
                        .ok()
                        .filter(|url| matches!(url.scheme(), "https" | "http") && url.has_host())
                    else {
                        // Keep paths and unsupported schemes readable as literal text.
                        for (event, inner) in events.by_ref() {
                            if inner == range && event == Event::End(TagEnd::Link) {
                                break;
                            }
                        }
                        continue;
                    };
                    ("text_link", Some(String::from(url)))
                }
                Event::End(
                    TagEnd::Strong
                    | TagEnd::Emphasis
                    | TagEnd::Strikethrough
                    | TagEnd::Heading(_)
                    | TagEnd::Link,
                ) => {
                    if let Some(span) = active.pop() {
                        self.close(span, &active);
                    }
                    end = source[..range.end].trim_end_matches(['\r', '\n']).len();
                    continue;
                }
                Event::Code(code) => {
                    self.push(&source[end..range.start]);
                    if active.iter().any(|span| span.kind == "text_link") {
                        self.push(&code);
                    } else {
                        self.code(&mut active, "code", &code);
                    }
                    end = range.end;
                    continue;
                }
                Event::Start(Tag::CodeBlock(_)) => {
                    self.push(&source[end..range.start]);
                    let mut code = String::new();
                    for (event, _) in events.by_ref() {
                        match event {
                            Event::Text(text) => code.push_str(&text),
                            Event::End(TagEnd::CodeBlock) => break,
                            _ => {}
                        }
                    }
                    self.code(&mut active, "pre", code.strip_suffix('\n').unwrap_or(&code));
                    end = source[..range.end].trim_end_matches(['\r', '\n']).len();
                    continue;
                }
                Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                    let gap = &source[end..range.start];
                    self.push(gap.strip_suffix('\\').unwrap_or(gap));
                    self.push(&text);
                    end = range.end;
                    continue;
                }
                _ => continue,
            };
            self.push(&source[end..range.start]);
            let mut span = self.open(kind);
            span.url = url;
            active.push(span);
            end = events.peek().map_or(range.end, |(_, next)| next.start);
        }
        self.push(&source[end..]);
    }
}

pub(super) fn render(part: Part<'_>) -> Formatted {
    let formatted = format_part(part, true);
    // Expanding tabs in indented blocks can grow a message that already
    // fits exactly. Empty markup also must not produce an empty send.
    if formatted.units > part.text.encode_utf16().count()
        || (formatted.text.trim().is_empty() && !part.text.trim().is_empty())
    {
        return plain(part);
    }
    formatted
}

pub(super) fn plain(part: Part<'_>) -> Formatted {
    format_part(part, false)
}

fn format_part(part: Part<'_>, rich: bool) -> Formatted {
    let mut out = Formatted::default();
    let mut source = part.text;
    if part.heading {
        let (heading, rest) = source.split_once('\n').unwrap_or((source, ""));
        let label = heading.strip_prefix("👤 ").unwrap_or(heading);
        out.push(&heading[..heading.len() - label.len()]);
        let bold = out.open("bold");
        out.push(label);
        out.close(bold, &[]);
        if heading.len() != source.len() {
            out.push("\n");
        }
        source = rest;
    }
    if rich && markdown(source) {
        out.markdown(source);
    } else {
        out.push(source);
    }
    out.entities
        .sort_by_key(|e| (e.offset, std::cmp::Reverse(e.length)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn progress_uses_italics_only_for_explicit_emphasis_outside_code() {
        let out = render(Part {
            text: "A _D `a_b` **B**_\n\n```rust\n*x*\n```\n🚀",
            heading: false,
            update: true,
        });
        assert_eq!(out.text, "A D a_b B\n\n*x*\n🚀");
        assert_eq!(
            json!(out.entities),
            json!([
                {"type":"italic","offset":2,"length":2},
                {"type":"code","offset":4,"length":3},
                {"type":"italic","offset":7,"length":2},
                {"type":"bold","offset":8,"length":1},
                {"type":"pre","offset":11,"length":3}
            ])
        );
    }

    #[test]
    fn headings_lists_and_nested_styles_keep_their_layout() {
        let out = render("# Result\n\n- **a *b***\n- ~~old~~\n\n`a_b`".into());
        assert_eq!(out.text, "Result\n\n- a b\n- old\n\na_b");
        assert_eq!(
            json!(out.entities),
            json!([
                {"type":"bold","offset":0,"length":6},
                {"type":"bold","offset":10,"length":3},
                {"type":"italic","offset":12,"length":1},
                {"type":"strikethrough","offset":16,"length":3},
                {"type":"code","offset":21,"length":3}
            ])
        );
    }

    #[test]
    fn only_web_links_become_text_links_and_no_images_are_requested() {
        let out = render(
            "[`site`](https://example.test/a) [path](a.rs) ![img](file:///a) [x](tg://user?id=1)"
                .into(),
        );
        assert_eq!(
            out.text,
            "site [path](a.rs) ![img](file:///a) [x](tg://user?id=1)"
        );
        assert_eq!(
            json!(out.entities),
            json!([
                {"type":"text_link","offset":0,"length":4,"url":"https://example.test/a"}
            ])
        );
    }

    #[test]
    fn source_boundaries_keep_partial_markdown_in_the_next_message() {
        for limit in [1024, 4096] {
            let start = "🚀".repeat(limit / 2 - 2);
            for span in [
                "**bold**",
                "`code`",
                "[long label](https://example.test)",
                "_test_",
            ] {
                let source = format!("{start}{span}");
                let first = fit(&source, limit);
                assert_eq!(first, start);
                assert_eq!(&source[first.len()..], span);
            }
        }
        let block = format!("```rust\n{}\n```", "a".repeat(1200));
        assert_eq!(fit(&block, 1024), "");
    }
}
