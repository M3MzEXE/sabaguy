//! Scheduled tasks and proactive behavior.
//!
//! Tasks live in SQLite with a schedule (once / daily / weekly / interval).
//! A background loop checks for due tasks, notifies the UI, and optionally
//! runs an agent turn on its own.

use std::sync::Arc;

use chrono::{DateTime, Datelike, Duration, Local, NaiveTime, TimeZone, Utc};
use serde_json::json;

use crate::config::ProactiveConfig;
use crate::events::HarnessEvent;
use crate::harness::orchestrator::TurnRequest;
use crate::store::{ScheduledTask, TaskSchedule};
use crate::AppState;

fn parse_hhmm(time: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(time.trim(), "%H:%M").ok()
}

/// Compute the next occurrence strictly after `from`.
pub fn next_run(schedule: &TaskSchedule, from: DateTime<Local>) -> Option<DateTime<Utc>> {
    match schedule {
        TaskSchedule::Once { at } => {
            let parsed = DateTime::parse_from_rfc3339(at).ok()?;
            let when = parsed.with_timezone(&Utc);
            if when > Utc::now() {
                Some(when)
            } else {
                None
            }
        }
        TaskSchedule::Daily { time } => {
            let t = parse_hhmm(time)?;
            let mut date = from.date_naive();
            for _ in 0..3 {
                if let Some(local) = Local
                    .from_local_datetime(&date.and_time(t))
                    .earliest()
                {
                    if local > from {
                        return Some(local.with_timezone(&Utc));
                    }
                }
                date = date.succ_opt()?;
            }
            None
        }
        TaskSchedule::Weekly { weekday, time } => {
            let t = parse_hhmm(time)?;
            let target = (*weekday).min(6) as u32;
            let mut date = from.date_naive();
            for _ in 0..8 {
                if date.weekday().num_days_from_monday() == target {
                    if let Some(local) = Local.from_local_datetime(&date.and_time(t)).earliest() {
                        if local > from {
                            return Some(local.with_timezone(&Utc));
                        }
                    }
                }
                date = date.succ_opt()?;
            }
            None
        }
        TaskSchedule::Interval { minutes } => {
            Some((from + Duration::minutes((*minutes).max(1) as i64)).with_timezone(&Utc))
        }
    }
}

pub fn describe(schedule: &TaskSchedule) -> String {
    match schedule {
        TaskSchedule::Once { at } => format!("once at {at}"),
        TaskSchedule::Daily { time } => format!("daily at {time}"),
        TaskSchedule::Weekly { weekday, time } => {
            let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
            format!(
                "weekly on {} at {time}",
                days.get(*weekday as usize).copied().unwrap_or("Mon")
            )
        }
        TaskSchedule::Interval { minutes } => format!("every {minutes} min"),
    }
}

pub fn start(state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        loop {
            let cfg = state.config.read().proactive.clone();
            if cfg.enabled {
                let now = Utc::now().to_rfc3339();
                match state.store.due_tasks(&now) {
                    Ok(due) => {
                        for task in due {
                            // Advance the schedule immediately so the next tick
                            // cannot fire the same task twice.
                            let next = next_run(&task.schedule, Local::now())
                                .map(|d| d.to_rfc3339());
                            let _ = state.store.update_task_run(
                                task.id,
                                &Utc::now().to_rfc3339(),
                                next.as_deref(),
                            );
                            // Each task runs on its own so a long turn can't
                            // stall the scheduler or other tasks.
                            let state = state.clone();
                            let cfg = cfg.clone();
                            tauri::async_runtime::spawn(async move {
                                handle_due(&state, task, &cfg).await;
                            });
                        }
                    }
                    Err(e) => eprintln!("scheduler: {e}"),
                }
            }
            let tick = cfg.tick_seconds.clamp(5, 600);
            tokio::time::sleep(std::time::Duration::from_secs(tick)).await;
        }
    });
}

async fn handle_due(state: &Arc<AppState>, task: ScheduledTask, cfg: &ProactiveConfig) {
    state.bus.emit(HarnessEvent::new(
        "scheduled",
        json!({ "task": task, "autoRun": cfg.auto_run }),
    ));

    if !cfg.auto_run || !state.allow_auto_run(cfg.max_runs_per_hour) {
        return;
    }

    // If the thread was deleted, start a fresh one instead of resurrecting it.
    let mut conversation = task.conversation.clone();
    if !conversation.is_empty() {
        let exists = state
            .store
            .list_conversations()
            .map(|list| list.iter().any(|c| c.id == conversation))
            .unwrap_or(false);
        if !exists {
            conversation = String::new();
        }
    }
    if conversation.is_empty() {
        conversation = match state
            .store
            .create_conversation(&format!("⏰ {}", task.title))
        {
            Ok(id) => id,
            Err(e) => {
                eprintln!("scheduler: could not create conversation: {e}");
                return;
            }
        };
    }
    if state.orchestrator.is_running(&conversation) {
        return;
    }
    let request = TurnRequest {
        conversation,
        text: task.prompt.clone(),
        category: None,
        images: Vec::new(),
        model: None,
        regenerate: false,
        thinking: None,
        force_plan: false,
        audio: Vec::new(),
        call: false,
    };
    if let Err(e) = state.orchestrator.run_turn(state.clone(), request).await {
        eprintln!("scheduler: task '{}' failed: {e}", task.title);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn local(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(y, m, d, hh, mm, 0)
            .earliest()
            .unwrap()
    }

    #[test]
    fn daily_rolls_to_tomorrow_when_past() {
        let from = local(2026, 12, 12, 10, 0);
        let next = next_run(&TaskSchedule::Daily { time: "09:00".into() }, from).unwrap();
        let next_local = next.with_timezone(&Local);
        assert_eq!(next_local.date_naive(), from.date_naive().succ_opt().unwrap());
    }

    #[test]
    fn interval_adds_minutes() {
        let from = local(2026, 12, 12, 10, 0);
        let next = next_run(&TaskSchedule::Interval { minutes: 30 }, from).unwrap();
        assert_eq!(next, (from + Duration::minutes(30)).with_timezone(&Utc));
    }

    #[test]
    fn weekly_lands_on_requested_day() {
        // Dec 12 2026 is a Saturday (weekday 5, Monday-based).
        let from = local(2026, 12, 12, 10, 0);
        let next = next_run(&TaskSchedule::Weekly { weekday: 0, time: "08:30".into() }, from).unwrap();
        let next_local = next.with_timezone(&Local);
        assert_eq!(next_local.weekday().num_days_from_monday(), 0);
        assert!(next_local > from);
    }

    #[test]
    fn once_in_the_past_is_dropped() {
        let from = local(2026, 12, 12, 10, 0);
        let next = next_run(
            &TaskSchedule::Once { at: "2020-01-01T00:00:00Z".into() },
            from,
        );
        assert!(next.is_none());
    }
}
