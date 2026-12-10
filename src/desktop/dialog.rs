use std::cell::RefCell;

use block2::RcBlock;
use gpui::Window;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSScrollView, NSTextField, NSTextView, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tokio::sync::oneshot;

const WIDTH: f64 = 388.0;

pub struct NewTask {
    pub title: String,
    pub description: String,
    pub criteria: String,
}

pub fn new_task(window: &Window, draft: &NewTask) -> Option<oneshot::Receiver<Option<NewTask>>> {
    let parent = native_window(window)?;
    let mtm = MainThreadMarker::new().expect("AppKit dialogs run on the main thread");
    let form = NSView::initWithFrame(mtm.alloc(), rect(0., 0., WIDTH, 258.));
    label(&form, "Title", 235., mtm);
    let title = NSTextField::initWithFrame(mtm.alloc(), rect(0., 204., WIDTH, 27.));
    title.setStringValue(&NSString::from_str(&draft.title));
    form.addSubview(&title);
    label(&form, "Description", 177., mtm);
    let description = text_area(&form, &draft.description, 88., 84., mtm);
    label(&form, "Acceptance criteria, one per line", 63., mtm);
    let criteria = text_area(&form, &draft.criteria, 0., 60., mtm);
    let alert = alert(
        "New task",
        "Create a task that an Agent can claim.",
        "Create",
        mtm,
    );
    alert.setAccessoryView(Some(&form));
    Some(present(&alert, &parent, move || NewTask {
        title: title.stringValue().to_string(),
        description: description.string().to_string(),
        criteria: criteria.string().to_string(),
    }))
}

pub fn review(
    window: &Window,
    approve: bool,
    title: &str,
    draft: &str,
) -> Option<oneshot::Receiver<Option<String>>> {
    let parent = native_window(window)?;
    let mtm = MainThreadMarker::new().expect("AppKit dialogs run on the main thread");
    let (caption, action, label_text) = if approve {
        ("Approve task", "Approve", "Review note (optional)")
    } else {
        ("Return task", "Return", "What should the Agent change?")
    };
    let form = NSView::initWithFrame(mtm.alloc(), rect(0., 0., WIDTH, 106.));
    label(&form, label_text, 84., mtm);
    let note = text_area(&form, draft, 0., 80., mtm);
    let alert = alert(caption, title, action, mtm);
    alert.setAccessoryView(Some(&form));
    Some(present(&alert, &parent, move || note.string().to_string()))
}

fn present<T: 'static>(
    alert: &NSAlert,
    parent: &NSWindow,
    read: impl Fn() -> T + 'static,
) -> oneshot::Receiver<Option<T>> {
    let (send, receive) = oneshot::channel();
    let send = RefCell::new(Some(send));
    let completion = RcBlock::new(move |response| {
        if let Some(send) = send.borrow_mut().take() {
            let _ = send.send((response == NSAlertFirstButtonReturn).then(&read));
        }
    });
    alert.beginSheetModalForWindow_completionHandler(parent, Some(&completion));
    receive
}

fn native_window(window: &Window) -> Option<Retained<NSWindow>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // GPUI lends a live AppKit NSView for the duration of the window handle.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

fn alert(caption: &str, info: &str, action: &str, mtm: MainThreadMarker) -> Retained<NSAlert> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(caption));
    alert.setInformativeText(&NSString::from_str(info));
    alert.addButtonWithTitle(&NSString::from_str(action));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert
}

fn label(form: &NSView, value: &str, y: f64, mtm: MainThreadMarker) {
    let label = NSTextField::labelWithString(&NSString::from_str(value), mtm);
    label.setFrame(rect(0., y, WIDTH, 20.));
    form.addSubview(&label);
}

fn text_area(
    form: &NSView,
    value: &str,
    y: f64,
    height: f64,
    mtm: MainThreadMarker,
) -> Retained<NSTextView> {
    let scroll = NSScrollView::initWithFrame(mtm.alloc(), rect(0., y, WIDTH, height));
    scroll.setHasVerticalScroller(true);
    scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
    let area = NSTextView::initWithFrame(mtm.alloc(), rect(0., 0., WIDTH - 18., height));
    area.setRichText(false);
    area.setString(&NSString::from_str(value));
    scroll.setDocumentView(Some(&area));
    form.addSubview(&scroll);
    area
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}
