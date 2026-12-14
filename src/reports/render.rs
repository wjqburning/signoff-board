use super::{BoardLocale, Period, ReportQuery, WorkReport};
use crate::Project;
use std::fmt::Write;

// Titles, commit messages and notes are record contents, never Markdown instructions.
fn literal(value: &str) -> String {
    let mut escaped = String::new();
    for c in value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
    {
        if "\\[]()*_<>`~!|&#".contains(c) {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

fn duration(seconds: i64) -> String {
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

pub(super) fn event_label(event: &str, zh: bool) -> &'static str {
    let (en, cn) = match event {
        "created" => ("Created", "新建"),
        "claimed" | "manual_started" | "progress" => ("Running", "执行中"),
        "waiting_input" => ("Waiting for input", "等待人工确认"),
        "blocked" => ("Blocked", "受阻"),
        "failed" => ("Failed", "执行失败"),
        "in_review" => ("Awaiting review", "等待验收"),
        "checks_incomplete" => ("Checks not passed", "自验未通过"),
        "approved" => ("Approved", "验收通过"),
        "manual_completed" => ("Completed manually", "手动完成"),
        "returned" => ("Returned", "已退回"),
        "released" => ("Released", "已释放领取"),
        "reopened" => ("Reopened", "已重新打开"),
        "planned" => ("Planning", "待规划"),
        "marked_ready" => ("Ready", "待领取"),
        "canceled" => ("Canceled", "已取消"),
        "closed" => ("Verified fix", "验证关闭"),
        _ => ("Updated", "已更新"),
    };
    if zh { cn } else { en }
}

pub(super) fn markdown(
    report: &WorkReport,
    query: &ReportQuery,
    project: Option<&Project>,
) -> String {
    let zh = matches!(query.locale.unwrap_or_default(), BoardLocale::Chinese);
    let tr = |en: &'static str, cn: &'static str| if zh { cn } else { en };
    let heading = match query.period {
        Period::Day => tr("Daily development report", "开发日报"),
        Period::Week => tr("Weekly development report", "开发周报"),
    };
    let mut out = format!("# {heading} · {}", report.start_date);
    if report.end_date != report.start_date {
        write!(out, " – {}", report.end_date).unwrap();
    }
    if let Some(project) = project {
        write!(out, " · {}", literal(&project.name)).unwrap();
    }
    let t = &report.totals;
    writeln!(
        out,
        "\n\n{} {} · {} {} · {} {} · {} {}",
        tr("Completed", "完成任务"),
        t.completed,
        tr("Completed late", "其中延期"),
        t.late,
        tr("Returns", "退回次数"),
        t.returns,
        tr("Verified fixes", "验证关闭缺陷"),
        t.fixed
    )
    .unwrap();
    writeln!(
        out,
        "\n{} {} · {} {} · {} {}",
        tr("Execution span", "执行跨度"),
        duration(t.spans.execution_seconds),
        tr("Waiting for input", "等待人工确认"),
        duration(t.spans.input_seconds),
        tr("Waiting for review", "等待验收"),
        duration(t.spans.review_seconds)
    )
    .unwrap();
    writeln!(
        out,
        "\n> {}",
        tr(
            "Task spans can overlap and do not measure hours worked.",
            "各任务时段可重叠，累计跨度不代表实际工时。"
        )
    )
    .unwrap();
    if !report.agent_performance.is_empty() {
        writeln!(out, "\n## {}\n", tr("Agent performance", "Agent 效能统计")).unwrap();
        writeln!(out, "{}", tr(
            "| Agent | Completed tasks | Avg. delivery | Review pass rate | Tasks returned | Returns | Retest returns |",
            "| Agent | 完成任务 | 平均交付用时 | 验收通过率 | 返工任务 | 退回次数 | 其中复验退回 |",
        )).unwrap();
        writeln!(out, "| --- | ---: | ---: | ---: | ---: | ---: | ---: |").unwrap();
        for a in &report.agent_performance {
            let rate = a
                .pass_rate_pct
                .map(|pct| format!("{pct}% ({}/{})", a.approved_rounds, a.reviewed_rounds));
            let time = a
                .average_delivery_seconds
                .map(|seconds| format!("{} (n={})", duration(seconds), a.timed_rounds));
            writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} | {} |",
                literal(&a.agent),
                a.completed,
                time.as_deref().unwrap_or("—"),
                rate.as_deref().unwrap_or("—"),
                a.rework_tasks,
                a.returns,
                a.retest_returns
            )
            .unwrap();
        }
        writeln!(out, "\n> {}", tr(
            "Delivery runs from claim to submission for approved rounds. Pass rate uses decided reviews. Defect retest returns count only toward rework.",
            "交付用时从本轮领取算到提交，仅统计验收通过的轮次。通过率按已验收轮次计算，缺陷复验退回只计入返工。"
        )).unwrap();
    }
    write!(out, "\n## {}", tr("Records", "原始记录")).unwrap();
    if report.pages > 1 {
        write!(out, " · {}/{}", report.page, report.pages).unwrap();
    }
    out.push_str("\n\n");
    if report.items.is_empty() {
        writeln!(out, "{}", tr("No records on this page.", "本页没有记录。")).unwrap();
    }
    for r in &report.items {
        let kind = if r.kind == "task" {
            tr("Task", "任务")
        } else {
            tr("Defect", "缺陷")
        };
        write!(
            out,
            "- **[{kind} #{}]({})** {} · {}",
            r.id,
            r.resource_uri,
            literal(&r.title),
            r.event_label
        )
        .unwrap();
        if r.late {
            write!(out, " · {}", tr("Completed late", "延期完成")).unwrap();
        }
        if r.returns > 0 {
            write!(out, " · {} {}", tr("Returns", "退回次数"), r.returns).unwrap();
        }
        for (i, url) in r.links.iter().enumerate() {
            write!(out, " · [{} {}](<{url}>)", tr("Source", "来源"), i + 1).unwrap();
        }
        out.push('\n');
        for (field, text) in [
            (tr("Progress", "进展"), &r.summary),
            (tr("Review", "验收意见"), &r.review_note),
        ] {
            if !text.is_empty() {
                writeln!(out, "  - {field} · {}", literal(text)).unwrap();
            }
        }
        if !r.commits.is_empty() {
            writeln!(
                out,
                "  - {} · {}",
                tr("Commits", "提交"),
                r.commits
                    .iter()
                    .map(|s| literal(s))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .unwrap();
        }
        if r.truncated {
            writeln!(
                out,
                "  - {}",
                tr(
                    "See the original task for additional references.",
                    "更多引用见原任务。"
                )
            )
            .unwrap();
        }
    }
    out
}
