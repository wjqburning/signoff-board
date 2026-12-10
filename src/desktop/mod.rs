mod dialog;

use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, SharedString, Stateful, Task as UiTask,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use signoff_board::{Decision, Lane, Status, Store, TaskDetail, Verification};

const BACK: u32 = 0xf7f6f1;
const SURFACE: u32 = 0xffffff;
const INK: u32 = 0x202b27;
const MUTED: u32 = 0x4b6056;
const LINE: u32 = 0xd8e0d8;
const GREEN: u32 = 0x24594a;
const GREEN_TINT: u32 = 0xe7f0e9;
const ERROR: u32 = 0x9b3a28;

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::local()?;
    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1260.), px(780.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(680.), px(490.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Signoff Board".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let open = cx.open_window(options, |_, cx| cx.new(|cx| Board::new(store, cx)));
        cx.spawn(async move |cx| {
            if let Err(error) = open.await {
                eprintln!("Could not open Signoff Board: {error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
    Ok(())
}

struct Board {
    store: Store,
    lanes: Vec<Lane>,
    detail: Option<TaskDetail>,
    error: Option<String>,
    draft: dialog::NewTask,
    review_draft: Option<(i64, i64, Decision, String)>,
    refreshing: bool,
    revision: u64,
    _poll: UiTask<()>,
}

impl Board {
    fn new(store: Store, cx: &mut Context<Self>) -> Self {
        let _poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                if this
                    .update(cx, |view, cx| {
                        // Preserve a lane that the user has explicitly paged through.
                        if view.detail.is_none()
                            && view.lanes.iter().all(|lane| lane.page.items.len() <= 50)
                        {
                            view.refresh(false, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut board = Self {
            store,
            lanes: Vec::new(),
            detail: None,
            error: None,
            draft: dialog::NewTask {
                title: String::new(),
                description: String::new(),
                criteria: String::new(),
            },
            review_draft: None,
            refreshing: false,
            revision: 0,
            _poll,
        };
        board.refresh(true, cx);
        board
    }

    fn refresh(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.refreshing && !manual {
            return;
        }
        self.refreshing = true;
        self.revision += 1;
        let revision = self.revision;
        let store = self.store.clone();
        let selected = self.detail.as_ref().map(|detail| detail.task.id);
        let scan = cx.background_executor().spawn(async move {
            let lanes = store.board()?;
            let detail = selected.map(|id| store.detail(id, None)).transpose()?;
            Ok::<_, signoff_board::Error>((lanes, detail))
        });
        cx.spawn(async move |this, cx| {
            let result = scan.await;
            let _ = this.update(cx, |view, cx| {
                if revision != view.revision {
                    return;
                }
                view.refreshing = false;
                match result {
                    Ok((lanes, detail)) => {
                        view.lanes = lanes;
                        if manual {
                            view.error = None;
                        }
                        if view.detail.as_ref().map(|item| item.task.id) == selected {
                            view.detail = detail;
                        }
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        if manual {
            cx.notify();
        }
    }

    fn next_lane_page(&mut self, status: Status, cx: &mut Context<Self>) {
        let Some(lane) = self.lanes.iter_mut().find(|lane| lane.status == status) else {
            return;
        };
        let Some(cursor) = lane.page.next_before_id else {
            return;
        };
        match self.store.list(status, Some(cursor)) {
            Ok(page) => {
                lane.page.items.extend(page.items);
                lane.page.next_before_id = page.next_before_id;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn select(&mut self, id: i64, cx: &mut Context<Self>) {
        match self.store.detail(id, None) {
            Ok(detail) => {
                self.detail = Some(detail);
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn more_events(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &mut self.detail else {
            return;
        };
        let Some(cursor) = detail.events.next_before_id else {
            return;
        };
        match self.store.detail(detail.task.id, Some(cursor)) {
            Ok(page) => {
                detail.events.items.extend(page.events.items);
                detail.events.next_before_id = page.events.next_before_id;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn begin_create(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(sheet) = dialog::new_task(window, &self.draft) else {
            self.error = Some("Could not open the new task sheet.".into());
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Ok(Some(draft)) = sheet.await {
                let _ = this.update(cx, |view, cx| view.create(draft, cx));
            }
        })
        .detach();
    }

    fn create(&mut self, draft: dialog::NewTask, cx: &mut Context<Self>) {
        let criteria = draft
            .criteria
            .lines()
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect();
        match self
            .store
            .create(&draft.title, &draft.description, criteria)
        {
            Ok(task) => {
                self.draft = dialog::NewTask {
                    title: String::new(),
                    description: String::new(),
                    criteria: String::new(),
                };
                self.select(task.id, cx);
                self.refresh(true, cx);
            }
            Err(error) => {
                self.draft = draft;
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }

    fn begin_review(&mut self, decision: Decision, window: &Window, cx: &mut Context<Self>) {
        let Some(detail) = &self.detail else { return };
        let Some(verification) = &detail.latest_verification else {
            return;
        };
        let (id, verification_id) = (detail.task.id, verification.id);
        let prior = self
            .review_draft
            .as_ref()
            .filter(|draft| (draft.0, draft.1, draft.2) == (id, verification_id, decision))
            .map_or("", |draft| draft.3.as_str());
        let Some(sheet) = dialog::review(
            window,
            decision == Decision::Approve,
            &detail.task.title,
            prior,
        ) else {
            self.error = Some("Could not open the review sheet.".into());
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Ok(Some(note)) = sheet.await {
                let _ = this.update(cx, |view, cx| {
                    view.review(id, verification_id, decision, note, cx)
                });
            }
        })
        .detach();
    }

    fn review(
        &mut self,
        id: i64,
        verification_id: i64,
        decision: Decision,
        note: String,
        cx: &mut Context<Self>,
    ) {
        match self.store.review(id, verification_id, decision, &note) {
            Ok(_) => {
                self.review_draft = None;
                self.select(id, cx);
                self.refresh(true, cx);
            }
            Err(error) => {
                self.review_draft = Some((id, verification_id, decision, note));
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let refresh_title = if self.refreshing {
            "Refreshing…"
        } else {
            "Refresh"
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BACK))
            .text_color(rgb(INK))
            .text_sm()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .px_6()
                    .py_4()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Signoff Board"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                button("refresh", refresh_title, false)
                                    .on_click(cx.listener(|view, _, _, cx| view.refresh(true, cx))),
                            )
                            .child(button("create", "New task", true).on_click(
                                cx.listener(|view, _, window, cx| view.begin_create(window, cx)),
                            )),
                    ),
            )
            .when_some(self.error.clone(), |root, message| {
                root.child(
                    div()
                        .px_6()
                        .py_2()
                        .bg(rgb(0xf9ece5))
                        .text_color(rgb(ERROR))
                        .child(message),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("horizontal-board")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_x_scroll()
                            .child(
                                div()
                                    .flex()
                                    .h_full()
                                    .min_w(px(800.))
                                    .gap_3()
                                    .p_4()
                                    .children(self.lanes.iter().map(|lane| render_lane(lane, cx))),
                            ),
                    )
                    .when_some(self.detail.as_ref(), |root, detail| {
                        root.child(render_detail(detail, cx))
                    }),
            )
    }
}

fn render_lane(lane: &Lane, cx: &mut Context<Board>) -> Div {
    let status = lane.status;
    let color = match status {
        Status::Ready => 0x667d72,
        Status::InProgress => 0x376b9c,
        Status::InReview => 0x987020,
        Status::Done => 0x387d59,
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(180.))
        .h_full()
        .rounded_lg()
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(0xf1f3ed))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .p_3()
                .border_b_1()
                .border_color(rgb(LINE))
                .child(div().size(px(8.)).rounded_full().bg(rgb(color)))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(status.label()),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("lane-{}", status.label())))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .when(lane.page.items.is_empty(), |items| {
                    items.child(div().text_color(rgb(MUTED)).p_2().child("No tasks"))
                })
                .children(lane.page.items.iter().map(|task| {
                    let id = task.id;
                    let caption = task
                        .agent
                        .as_ref()
                        .map_or_else(|| format!("#{id}"), |agent| format!("#{id} · {agent}"));
                    div()
                        .id(SharedString::from(format!("task-{id}")))
                        .cursor_pointer()
                        .rounded_md()
                        .p_3()
                        .bg(rgb(SURFACE))
                        .border_1()
                        .border_color(rgb(LINE))
                        .hover(|style| style.border_color(rgb(GREEN)))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(task.title.clone()),
                        )
                        .child(div().mt_1().text_xs().text_color(rgb(MUTED)).child(caption))
                        .on_click(cx.listener(move |view, _, _, cx| view.select(id, cx)))
                }))
                .when(lane.page.next_before_id.is_some(), |root| {
                    root.child(
                        button(
                            SharedString::from(format!("older-{}", status.label())),
                            "Older tasks",
                            false,
                        )
                        .on_click(
                            cx.listener(move |view, _, _, cx| view.next_lane_page(status, cx)),
                        ),
                    )
                }),
        )
}

fn render_detail(detail: &TaskDetail, cx: &mut Context<Board>) -> Div {
    let task = &detail.task;
    let close = button("close-detail", "Close", false).on_click(cx.listener(|view, _, _, cx| {
        view.detail = None;
        cx.notify();
    }));
    div()
        .w(px(365.))
        .flex_shrink_0()
        .border_l_1()
        .border_color(rgb(LINE))
        .bg(rgb(SURFACE))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .p_4()
                .gap_2()
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                    "#{} · {}",
                    task.id,
                    task.status.label()
                )))
                .child(close),
        )
        .child(
            div()
                .id("detail-content")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_4()
                .px_4()
                .pb_4()
                .child(
                    div()
                        .text_xl()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(task.title.clone()),
                )
                .when(!task.description.is_empty(), |root| {
                    root.child(div().child(task.description.clone()))
                })
                .child(section("Acceptance criteria").children(
                    task.criteria.iter().enumerate().map(|(index, criterion)| {
                        div().child(format!("{}. {criterion}", index + 1))
                    }),
                ))
                .when_some(detail.latest_verification.as_ref(), |root, event| {
                    root.child(
                        section("Latest Agent verification")
                            .child(div().child(event.note.clone()))
                            .when_some(event.verification.as_ref(), |part, result| {
                                part.child(verification(result))
                            }),
                    )
                })
                .when(task.status == Status::InReview, |root| {
                    root.child(
                        div()
                            .flex()
                            .gap_2()
                            .child(review_button("approve", Decision::Approve, cx))
                            .child(review_button("return", Decision::Return, cx)),
                    )
                })
                .child(
                    section("Activity").children(detail.events.items.iter().map(|event| {
                        div()
                            .border_t_1()
                            .border_color(rgb(LINE))
                            .pt_2()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(event.label().to_owned()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(format!("{} · {}", event.actor, event.created_at)),
                            )
                            .when(!event.note.is_empty(), |item| {
                                item.child(div().child(event.note.clone()))
                            })
                            .when_some(
                                event
                                    .verification
                                    .as_ref()
                                    .filter(|_| Some(event.id) != task.latest_verification_id),
                                |item, result| item.child(verification(result)),
                            )
                    })),
                )
                .when(detail.events.next_before_id.is_some(), |root| {
                    root.child(
                        button("older-events", "Older activity", false)
                            .on_click(cx.listener(|view, _, _, cx| view.more_events(cx))),
                    )
                }),
        )
}

fn section(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
}

fn verification(result: &Verification) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded_md()
        .bg(rgb(0xf1f3ed))
        .children(result.checks.iter().map(|check| {
            let (label, color) = if check.passed {
                ("Pass", GREEN)
            } else {
                ("Fail", ERROR)
            };
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_color(rgb(color))
                        .child(format!("{} · {label}", check.criterion)),
                )
                .child(div().child(check.evidence.clone()))
        }))
        .children(result.references.iter().map(|reference| {
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(reference.clone())
        }))
        .into_any_element()
}

fn button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
) -> Stateful<Div> {
    let (fg, bg, border) = if primary {
        (SURFACE, GREEN, GREEN)
    } else {
        (INK, SURFACE, LINE)
    };
    div()
        .id(id)
        .cursor_pointer()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .hover(|style| {
            if primary {
                style.bg(rgb(0x1a483b))
            } else {
                style.bg(rgb(GREEN_TINT))
            }
        })
        .child(label.into())
}

fn review_button(id: &'static str, decision: Decision, cx: &mut Context<Board>) -> Stateful<Div> {
    button(id, decision.to_string(), decision == Decision::Approve).on_click(
        cx.listener(move |view, _: &ClickEvent, window, cx| {
            view.begin_review(decision, window, cx)
        }),
    )
}
