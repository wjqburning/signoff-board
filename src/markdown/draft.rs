use super::{Event, checklist::ChecklistScope, document_events, html};
use std::ops::Range;

#[derive(serde::Serialize)]
pub struct DraftPreview {
    pub html: String,
    pub checklist: Vec<Option<MarkerEdit>>,
}

#[derive(serde::Serialize)]
pub struct MarkerEdit {
    pub offset: usize,
    pub checked: String,
    pub unchecked: String,
}

// Derive reversible edits from the exact same events that produce the disabled
// checkboxes. A quoted marker keeps its slot but never receives an edit.
pub fn draft_preview(source: &str) -> DraftPreview {
    let mut checklist = Vec::new();
    let mut scope = ChecklistScope::default();
    let mut cursor = Cursor::default();
    let events = document_events(source, |(event, range)| {
        let editable = scope.includes(event);
        if let Event::TaskListMarker(done) = event {
            let edit = if editable {
                cursor.marker(source, range.clone(), *done)
            } else {
                None
            };
            checklist.push(edit);
        }
    });
    let mut html = String::new();
    html::push_html(&mut html, events.into_iter());
    DraftPreview { html, checklist }
}

// Textarea ranges use UTF-16. Walk each span once, even for long lists.
#[derive(Default)]
struct Cursor {
    byte: usize,
    offset: usize,
}

impl Cursor {
    fn marker(&mut self, source: &str, range: Range<usize>, done: bool) -> Option<MarkerEdit> {
        let marker = source.get(range.clone())?.trim_start();
        if !matches!(marker.as_bytes(), [b'[', _, b']']) {
            return None;
        }
        let start = range.end - marker.len();
        self.offset += source.get(self.byte..start)?.encode_utf16().count();
        self.byte = start;

        // Restore the exact source (including uppercase X) when toggled back.
        let mut changed = marker.to_owned();
        changed.replace_range(1..2, if done { " " } else { "x" });
        let (checked, unchecked) = if done {
            (marker.to_owned(), changed)
        } else {
            (changed, marker.to_owned())
        };
        Some(MarkerEdit {
            offset: self.offset,
            checked,
            unchecked,
        })
    }
}
