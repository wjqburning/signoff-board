use rusqlite::Row;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Default, Serialize)]
pub(super) struct AgentPerformance {
    pub agent: String,
    pub completed: usize,
    pub approved_rounds: usize,
    pub reviewed_rounds: usize,
    pub pass_rate_pct: Option<f64>,
    pub rework_tasks: usize,
    pub returns: usize,
    pub retest_returns: usize,
    pub average_delivery_seconds: Option<i64>,
    pub timed_rounds: i64,
}

#[derive(Default)]
struct Rounds {
    counts: AgentPerformance,
    delivery_seconds: i64,
    last_completed: Option<i64>,
    last_returned: Option<i64>,
}

#[derive(Default)]
pub(super) struct Reviews(BTreeMap<String, Rounds>);

impl Reviews {
    pub fn record(&mut self, row: &Row<'_>, task: i64, approved: bool) -> rusqlite::Result<()> {
        let Some(agent) = row.get::<_, Option<String>>("submitted_by")? else {
            return Ok(()); // A manual fix can also be returned after retesting.
        };
        let rounds = self.0.entry(agent).or_default();
        let counts = &mut rounds.counts;
        let retest: bool = row.get("retest")?;
        counts.reviewed_rounds += usize::from(!retest);
        // The activity query groups all rounds of a task together. Keep only
        // the last task per outcome instead of retaining every submission.
        if approved {
            counts.completed += usize::from(rounds.last_completed.replace(task) != Some(task));
            counts.approved_rounds += 1;
            if let Some(seconds) = row.get::<_, Option<i64>>("delivery_seconds")? {
                rounds.delivery_seconds += seconds;
                counts.timed_rounds += 1;
            }
        } else {
            counts.rework_tasks += usize::from(rounds.last_returned.replace(task) != Some(task));
            counts.returns += 1;
            counts.retest_returns += usize::from(retest);
        }
        Ok(())
    }

    pub fn finish(self) -> Vec<AgentPerformance> {
        self.0
            .into_iter()
            .map(|(agent, rounds)| {
                let mut stats = rounds.counts;
                stats.agent = agent;
                if stats.reviewed_rounds > 0 {
                    let percent =
                        100.0 * stats.approved_rounds as f64 / stats.reviewed_rounds as f64;
                    stats.pass_rate_pct = Some((percent * 10.0).round() / 10.0);
                }
                if stats.timed_rounds > 0 {
                    stats.average_delivery_seconds = Some(
                        (rounds.delivery_seconds + stats.timed_rounds / 2) / stats.timed_rounds,
                    );
                }
                stats
            })
            .collect()
    }
}
