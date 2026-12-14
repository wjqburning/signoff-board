use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd, html};
use url::Url;

pub fn events(source: &str) -> Vec<Event<'_>> {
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

    parsed_events(source).collect()
}

fn parsed_events(source: &str) -> impl Iterator<Item = Event<'_>> {
    let mut linked = false;
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES;
    Parser::new_ext(source, options).filter_map(move |event| match event {
        // Descriptions can come from an Agent. Render raw HTML and image alt text
        // as text so the widget cannot execute HTML or fetch embedded images.
        Event::Html(value) | Event::InlineHtml(value) => Some(Event::Text(value)),
        Event::Start(Tag::HtmlBlock | Tag::Image { .. })
        | Event::End(TagEnd::HtmlBlock | TagEnd::Image) => None,
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let destination = web_link(&dest_url);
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

pub fn web_link(destination: &str) -> Option<String> {
    let url = Url::parse(destination).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then(|| url.to_string())
}
