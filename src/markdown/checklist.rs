use super::{Event, Tag, TagEnd, events, html};

// Quotes, footnotes and examples are neither progress nor editable checklist items.
#[derive(Default)]
pub(super) struct ChecklistScope {
    excluded: usize,
}

impl ChecklistScope {
    pub(super) fn includes(&mut self, event: &Event<'_>) -> bool {
        match event {
            Event::Start(Tag::BlockQuote(_) | Tag::FootnoteDefinition(_) | Tag::CodeBlock(_)) => {
                self.excluded += 1
            }
            Event::End(TagEnd::BlockQuote(_) | TagEnd::FootnoteDefinition | TagEnd::CodeBlock) => {
                self.excluded -= 1
            }
            _ => return self.excluded == 0,
        }
        false
    }
}

#[derive(serde::Serialize)]
pub(crate) struct ProgressChecklist {
    completed: usize,
    total: usize,
    unfinished_html: String,
}

pub(crate) fn progress_html(source: &str) -> (String, Option<ProgressChecklist>) {
    let events = events(source);
    let mut full = String::new();
    let mut filtered = Vec::new();
    let mut branches = Vec::new();
    let mut scope = ChecklistScope::default();
    let (mut completed, mut remaining) = (0, 0);

    // Keep a list or item only when it contains an open checkbox. This also
    // retains checked parents and plain list headings for unfinished children.
    for event in &events {
        if !scope.includes(event) {
            continue;
        }
        match event {
            Event::Start(Tag::List(_) | Tag::Item) => {
                branches.push((filtered.len(), remaining));
                filtered.push(event);
            }
            Event::End(TagEnd::List(_) | TagEnd::Item) => {
                let (start, before) = branches.pop().expect("balanced Markdown list events");
                if remaining == before {
                    filtered.truncate(start);
                } else {
                    filtered.push(event);
                }
            }
            _ if branches.is_empty() => continue,
            _ => {
                match event {
                    Event::TaskListMarker(true) => completed += 1,
                    Event::TaskListMarker(false) => remaining += 1,
                    _ => {}
                }
                filtered.push(event);
            }
        }
    }

    let total = completed + remaining;
    let checklist = (total > 0).then(|| {
        let mut unfinished_html = String::new();
        html::push_html(&mut unfinished_html, filtered.into_iter().cloned());
        ProgressChecklist {
            completed,
            total,
            unfinished_html,
        }
    });
    html::push_html(&mut full, events.into_iter());
    (full, checklist)
}
