use signoff_board::{Error, Store, notifications::Alert};
use std::{
    ffi::{CString, c_char},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

unsafe extern "C" {
    fn sb_setup_notifications() -> bool;
    fn sb_notification_permission(request: bool) -> i32;
    fn sb_send_notification(title: *const c_char, body: *const c_char) -> bool;
}

pub struct Notifications {
    chinese: Arc<AtomicBool>,
    worker: Option<thread::Thread>,
}

impl Notifications {
    pub fn start(store: Store) -> std::io::Result<Self> {
        let chinese = Arc::new(AtomicBool::new(false));
        // SAFETY: called once from Tauri setup on the main thread, before creating the window.
        let worker = if unsafe { sb_setup_notifications() } {
            let locale = chinese.clone();
            let handle = thread::Builder::new()
                .name("board-notifications".into())
                .spawn(move || {
                    loop {
                        thread::park_timeout(Duration::from_secs(30));
                        if let Err(error) = store.deliver_notifications(|kind, count| {
                            send(kind, count, locale.load(Ordering::Relaxed))
                        }) {
                            eprintln!("Board notifications: {error}");
                        }
                    }
                })?;
            Some(handle.thread().clone())
        } else {
            None
        };
        Ok(Self { chinese, worker })
    }

    pub fn configure(
        &self,
        store: &Store,
        enabled: Option<bool>,
        locale: &str,
    ) -> signoff_board::Result<&'static str> {
        let Some(worker) = &self.worker else {
            return Ok("unavailable");
        };
        self.chinese.store(locale == "zh-CN", Ordering::Relaxed);
        if enabled == Some(true) && !permission(true)? {
            return Err(Error::Conflict(
                "Allow notifications for Signoff Board in System Settings.",
            ));
        }
        if !store.notification_settings(enabled)? {
            return Ok("off");
        }
        if enabled.is_none() && !permission(false)? {
            return Ok("blocked");
        }
        worker.unpark();
        Ok("on")
    }
}

fn permission(request: bool) -> signoff_board::Result<bool> {
    // SAFETY: native permission calls wait for the OS on a background thread only.
    match unsafe { sb_notification_permission(request) } {
        1 => Ok(true),
        0 => Ok(false),
        _ => Err(Error::Conflict("Could not check notification permissions.")),
    }
}

fn send(kind: Alert, count: i64, chinese: bool) -> signoff_board::Result<()> {
    if !permission(false)? {
        return Err(Error::Conflict(
            "Allow notifications for Signoff Board in System Settings.",
        ));
    }
    // Keep task names, evidence, and project details off the lock screen.
    let (title, body) = match (kind, chinese) {
        (Alert::Quiet, true) => (
            c"请检查 Agent 进度",
            format!("有 {count} 个任务已超过一小时没有更新。"),
        ),
        (Alert::Quiet, false) => (
            c"Check Agent progress",
            format!("Tasks without an update for an hour: {count}"),
        ),
        (Alert::Overdue, true) => (
            c"任务已逾期",
            format!("有 {count} 个未完成任务已过截止日期。"),
        ),
        (Alert::Unblocked, true) => (
            c"阻塞已解除",
            format!("有 {count} 个任务已没有未完成的前置任务。"),
        ),
        (Alert::Interrupted, true) => (
            c"Agent 任务中断",
            format!("有 {count} 个任务已退回或释放领取。"),
        ),
        (Alert::Overdue, false) => (
            c"Overdue tasks",
            format!("Unfinished tasks past their deadline: {count}"),
        ),
        (Alert::Unblocked, false) => (
            c"Tasks unblocked",
            format!("Tasks with no remaining prerequisites: {count}"),
        ),
        (Alert::Interrupted, false) => (
            c"Agent work interrupted",
            format!("Returned or released tasks: {count}"),
        ),
        (Alert::Due, true) => (c"今天到期", format!("有 {count} 个未完成任务今天到期。")),
        (Alert::Review, true) => (
            c"待人工验收",
            format!("Agent 已提交 {count} 个任务，请验收。"),
        ),
        (Alert::Defect, true) => (c"新缺陷", format!("有 {count} 条新缺陷待确认。")),
        (Alert::Due, false) => (c"Due today", format!("Unfinished tasks due today: {count}")),
        (Alert::Review, false) => (c"Human review", format!("New Agent submissions: {count}")),
        (Alert::Defect, false) => (
            c"New defects",
            format!("New reports awaiting confirmation: {count}"),
        ),
    };
    let body = CString::new(body).expect("fixed text and integer contain no NUL");
    // SAFETY: both NUL-terminated strings live until the native call returns and are copied there.
    if unsafe { sb_send_notification(title.as_ptr(), body.as_ptr()) } {
        Ok(())
    } else {
        Err(Error::Conflict("Could not deliver a macOS notification."))
    }
}
