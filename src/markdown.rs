use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd, html};
use url::Url;

#[cfg(any(feature = "desktop", feature = "mcp"))]
mod checklist;
#[cfg(any(feature = "desktop", feature = "mcp"))]
mod draft;
#[cfg(any(feature = "desktop", feature = "mcp"))]
pub(crate) use checklist::{ProgressChecklist, progress_html};
#[cfg(any(feature = "desktop", feature = "mcp"))]
pub use draft::{DraftPreview, draft_preview};

pub(crate) fn numbered_criteria(criteria: &[String]) -> String {
    criteria
        .iter()
        .enumerate()
        .map(|(i, text)| format!("{}. {}", i + 1, text.replace('\n', "\n    ")))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn events(source: &str) -> Vec<Event<'_>> {
    document_events(source, |_| {})
}

fn document_events<'a>(
    source: &'a str,
    observe: impl FnMut(&(Event<'a>, std::ops::Range<usize>)),
) -> Vec<Event<'a>> {
    // Artifact references often consist of just a URL, without Markdown delimiters.
    let trimmed = source.trim();
    if !trimmed.contains(char::is_whitespace)
        && let Some(destination) = web_link(trimmed)
    {
        return vec![
            Event::Start(Tag::Paragraph),
            Event::Start(Tag::Link {
                link_type: LinkType::Autolink,
                dest_url: destination.into(),
                title: "".into(),
                id: "".into(),
            }),
            Event::Text(trimmed.into()),
            Event::End(TagEnd::Link),
            Event::End(TagEnd::Paragraph),
        ];
    }

    sanitized(
        Parser::new_ext(
            source,
            options() | Options::ENABLE_GFM | Options::ENABLE_FOOTNOTES,
        )
        .into_offset_iter()
        .inspect(observe)
        .map(|(event, _)| event),
    )
    .collect()
}

fn parsed_events(source: &str) -> impl Iterator<Item = Event<'_>> {
    // Excerpts and inline text have no alert headings. Keep the literal label there.
    sanitized(Parser::new_ext(source, options()))
}

fn options() -> Options {
    Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES
}

fn sanitized<'a>(events: impl Iterator<Item = Event<'a>>) -> impl Iterator<Item = Event<'a>> {
    // Never emit user-supplied ids into the shared document.
    let mut notes = std::collections::HashMap::new();
    let mut note_id = move |name: pulldown_cmark::CowStr<'a>| {
        let next = notes.len() + 1;
        format!(
            "sb-note-{}",
            notes.entry(name.to_lowercase()).or_insert(next)
        )
        .into()
    };
    let mut linked = false;
    events.filter_map(move |event| match event {
        Event::FootnoteReference(name) => Some(Event::FootnoteReference(note_id(name))),
        Event::Start(Tag::FootnoteDefinition(name)) => {
            Some(Event::Start(Tag::FootnoteDefinition(note_id(name))))
        }
        // Never execute embedded HTML or fetch remote images from submitted records.
        Event::Html(value) | Event::InlineHtml(value) => Some(Event::Text(value)),
        Event::Start(Tag::HtmlBlock | Tag::Image { .. })
        | Event::End(TagEnd::HtmlBlock | TagEnd::Image) => None,
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let destination = web_link(&dest_url)
                .or_else(|| record_link(&dest_url).map(|_| dest_url.to_string()));
            linked = destination.is_some();
            destination.map(|url| {
                Event::Start(Tag::Link {
                    link_type,
                    dest_url: url.into(),
                    title,
                    id,
                })
            })
        }
        Event::End(TagEnd::Link) => std::mem::take(&mut linked).then_some(event),
        // Retain line breaks in existing plain-text descriptions and progress notes.
        Event::SoftBreak => Some(Event::HardBreak),
        _ => Some(event),
    })
}

// Compact rows and quotes must stay plain text even when the source includes links.
pub(crate) fn excerpt(source: &str, limit: usize) -> String {
    let mut text = String::new();
    for event in parsed_events(source) {
        match event {
            Event::Text(value) | Event::Code(value) => text.push_str(&value),
            Event::TaskListMarker(done) => text.push_str(if done { "☑ " } else { "☐ " }),
            Event::HardBreak
            | Event::Rule
            | Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::TableCell
                | TagEnd::CodeBlock,
            ) => text.push(' '),
            _ => {}
        }
        if text.len() > 4 * limit {
            break;
        }
    }
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(limit)
        .collect()
}

pub fn to_html(source: &str) -> String {
    let mut result = String::new();
    html::push_html(&mut result, events(source).into_iter());
    result
}

pub fn to_inline_html(source: &str) -> String {
    let mut result = String::new();
    for (index, line) in source.lines().flat_map(|line| line.split('\r')).enumerate() {
        if index > 0 {
            result.push_str("<br />\n");
        }
        // A non-breaking space forces a paragraph while preserving the whitespace
        // context for a leading emphasis delimiter. List markers stay literal.
        let paragraph = format!("\u{a0}{line}");
        let start = result.len();
        html::push_html(
            &mut result,
            parsed_events(&paragraph).filter(|event| {
                !matches!(
                    event,
                    Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph)
                )
            }),
        );
        if result[start..].starts_with('\u{a0}') {
            result.replace_range(start..start + '\u{a0}'.len_utf8(), "");
        }
    }
    result
}

pub(crate) enum Record {
    Task,
    Defect,
    Attachment,
}

pub(crate) fn record_link(destination: &str) -> Option<(Record, i64)> {
    let (kind, raw) = destination.strip_prefix("signoff://")?.split_once('/')?;
    let id: i64 = raw.parse().ok()?;
    let kind = match kind {
        "task" => Record::Task,
        "defect" => Record::Defect,
        "attachment" => Record::Attachment,
        _ => return None,
    };
    (id > 0 && id.to_string() == raw).then_some((kind, id))
}

pub fn web_link(destination: &str) -> Option<String> {
    let url = Url::parse(destination).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then(|| url.to_string())
}
