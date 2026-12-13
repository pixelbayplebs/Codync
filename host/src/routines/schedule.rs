//! Validated schedules. Calendar schedules retain their IANA time zone across restarts.
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use croner::Cron;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// This computer's IANA time zone (routines run on the host's clock in it): `TZ`, else the system's, else UTC.
pub fn local_zone() -> String {
    let valid = |z: &str| Tz::from_str(z).is_ok();
    if let Ok(tz) = std::env::var("TZ")
        && valid(tz.trim_start_matches(':'))
    {
        return tz.trim_start_matches(':').to_owned();
    }
    iana_time_zone::get_timezone().ok().filter(|z| valid(z)).unwrap_or_else(|| "UTC".into())
}

/// `at` (Unix milliseconds) on this computer's clock, with its zone: what a bot tells the user.
pub(super) fn local_time(at: i64) -> Option<String> {
    let zone = Tz::from_str(&local_zone()).ok()?;
    Some(DateTime::from_timestamp_millis(at)?.with_timezone(&zone).format("%Y-%m-%d %H:%M (%Z)").to_string())
}

/// The longest jitter a routine takes, in seconds.
pub const MAX_JITTER: u32 = 3600;

/// A random whole number in `0..=max`, for [`Trigger::jittered`].
pub fn roll(max: u32) -> u32 {
    if max == 0 {
        return 0;
    }
    // A failed OS random source only means no delay.
    getrandom::u32().map_or(0, |n| n % max.saturating_add(1))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Trigger {
    Interval {
        seconds: i64,
    },
    Once {
        at: i64,
    },
    Cron {
        expression: String,
        time_zone: String,
    },
    Webhook,
    Event {
        source: String,
        event: String,
        #[serde(default)]
        filters: std::collections::BTreeMap<String, String>,
    },
}

impl Trigger {
    pub fn validate(&self, now: i64) -> Result<()> {
        match self {
            Self::Interval { seconds } if !(1..=31_536_000).contains(seconds) => {
                bail!("interval must be between 1 second and 365 days")
            }
            Self::Once { at } if *at <= now => bail!("one-time trigger must be in the future"),
            Self::Cron { expression, time_zone } => {
                if expression.split_whitespace().count() != 5 {
                    bail!("use a five-field cron expression");
                }
                Cron::from_str(expression).context("invalid cron expression")?;
                time_zone.parse::<Tz>().context("invalid IANA time zone")?;
                self.next(now)?.context("schedule has no future occurrence")?;
            }
            Self::Event { source, event, filters } => {
                if !["slack", "github", "origin", "microsoftTeams", "linear", "sentry", "pagerduty", "email"]
                    .contains(&source.as_str())
                {
                    bail!("unsupported event source");
                }
                if event.is_empty()
                    || event.len() > 200
                    || filters.len() > 20
                    || filters.iter().any(|(k, v)| k.is_empty() || k.len() > 200 || v.len() > 4000)
                {
                    bail!("invalid event filter");
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn next(&self, after: i64) -> Result<Option<i64>> {
        Ok(match self {
            Self::Interval { seconds } => Some(
                after
                    .checked_add(seconds.checked_mul(1000).context("interval overflow")?)
                    .context("schedule overflow")?,
            ),
            Self::Once { at } => (*at > after).then_some(*at),
            Self::Cron { expression, time_zone } => {
                let zone = time_zone.parse::<Tz>().context("invalid time zone")?;
                let date = DateTime::<Utc>::from_timestamp_millis(after)
                    .context("invalid schedule timestamp")?
                    .with_timezone(&zone);
                Some(Cron::from_str(expression)?.find_next_occurrence(&date, false)?.timestamp_millis())
            }
            Self::Webhook | Self::Event { .. } => None,
        })
    }

    /// `at` delayed by `roll(jitter_seconds)` seconds when this is a cron trigger and the routine has a jitter, so
    /// routines on the same clock time don't all start at once. `roll(max)` gives a whole number in `0..=max`.
    pub fn jittered(&self, at: Option<i64>, jitter_seconds: u32, roll: &mut impl FnMut(u32) -> u32) -> Option<i64> {
        match (self, at) {
            (Self::Cron { .. }, Some(at)) if jitter_seconds > 0 => {
                Some(at.saturating_add(i64::from(roll(jitter_seconds)).saturating_mul(1000)))
            }
            _ => at,
        }
    }

    /// Skip missed intervals without moving the original cadence forward on each tick.
    pub fn advance(&self, due: i64, now: i64) -> Result<Option<i64>> {
        if let Self::Interval { seconds } = self {
            let step = seconds.checked_mul(1000).filter(|v| *v > 0).context("invalid interval")?;
            let elapsed = now.checked_sub(due).context("schedule overflow")?.max(0);
            let count = elapsed.checked_div(step).and_then(|n| n.checked_add(1)).context("schedule overflow")?;
            return Ok(Some(
                due.checked_add(count.checked_mul(step).context("schedule overflow")?).context("schedule overflow")?,
            ));
        }
        self.next(now)
    }

    pub fn description(&self) -> String {
        match self {
            Self::Interval { seconds } if seconds % 86400 == 0 => format!("Every {} days", seconds / 86400),
            Self::Interval { seconds } if seconds % 3600 == 0 => format!("Every {} hours", seconds / 3600),
            Self::Interval { seconds } if seconds % 60 == 0 => format!("Every {} minutes", seconds / 60),
            Self::Interval { seconds } => format!("Every {seconds} seconds"),
            Self::Once { at } => DateTime::from_timestamp_millis(*at)
                .map_or_else(|| "Once".into(), |d| format!("Once at {}", d.to_rfc3339())),
            Self::Cron { expression, time_zone } => {
                let phrase = calendar_phrase(expression).unwrap_or_else(|| {
                    Cron::from_str(expression)
                        .map_or_else(|_| expression.clone(), |cron| cron.describe().trim_end_matches('.').to_owned())
                });
                format!("{phrase} · {time_zone}")
            }
            Self::Webhook => "When a webhook fires".into(),
            Self::Event { source, event, .. } => format!("{source} · {event}"),
        }
    }

    pub fn matches(&self, payload: &serde_json::Value) -> bool {
        let Self::Event { source, event, filters } = self else { return false };
        payload["source"].as_str() == Some(source)
            && (event == "*" || payload["event"].as_str() == Some(event))
            && filters.iter().all(|(key, value)| {
                if key == "messageContains" {
                    payload["text"].as_str().is_some_and(|text| text.contains(value))
                } else {
                    payload[key].as_str() == Some(value)
                }
            })
    }
}

const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// The editor's calendar styles in fixed sentences the clients' catalogs translate
/// (`Every day at 09:00, 18:00`, `Every Monday at 09:00`). Anything else stays on croner's sentence.
fn calendar_phrase(expression: &str) -> Option<String> {
    let fields: Vec<&str> = expression.split_whitespace().collect();
    let [minute, hour, day, "*", weekday] = fields.as_slice() else { return None };
    let minute = minute.parse::<u8>().ok().filter(|minute| *minute <= 59)?;
    if [*hour, *day, *weekday] == ["*"; 3] {
        return Some(format!("Every hour at minute {minute}"));
    }
    let times = hour
        .split(',')
        .map(|hour| hour.parse::<u8>().ok().filter(|hour| *hour <= 23).map(|hour| format!("{hour:02}:{minute:02}")))
        .collect::<Option<Vec<_>>>()?
        .join(", ");
    match (*day, *weekday) {
        ("*", "*") => Some(format!("Every day at {times}")),
        ("*", "1-5") => Some(format!("Every weekday at {times}")),
        ("*", weekday) => Some(format!("Every {} at {times}", WEEKDAYS.get(weekday.parse::<usize>().ok()?)?)),
        (day, "*") => {
            let day = day.parse::<u8>().ok().filter(|day| (1..=31).contains(day))?;
            Some(format!("Every month on day {day} at {times}"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn taipei_sunday_afternoon_uses_correct_utc_time() {
        let t = Trigger::Cron { expression: "20 14 * * 0".into(), time_zone: "Asia/Taipei".into() };
        let now = DateTime::parse_from_rfc3339("2026-09-26T12:00:00Z").unwrap().timestamp_millis();
        let expected = DateTime::parse_from_rfc3339("2026-09-27T06:20:00Z").unwrap().timestamp_millis();
        assert_eq!(t.next(now).unwrap(), Some(expected));
    }
    #[test]
    fn calendar_presets_follow_clock_boundaries() {
        let now = DateTime::parse_from_rfc3339("2026-09-27T01:07:00Z").unwrap().timestamp_millis();
        for (expression, expected) in [
            ("*/15 * * * *", "2026-09-27T01:15:00Z"),
            ("37 * * * *", "2026-09-27T01:37:00Z"),
            ("0 9 * * 1,3,5", "2026-09-28T01:00:00Z"),
            ("0 9 31 * *", "2026-10-31T01:00:00Z"),
        ] {
            let trigger = Trigger::Cron { expression: expression.into(), time_zone: "Asia/Taipei".into() };
            trigger.validate(now).unwrap();
            let expected = DateTime::parse_from_rfc3339(expected).unwrap().timestamp_millis();
            assert_eq!(trigger.next(now).unwrap(), Some(expected), "{expression}");
        }
    }

    #[test]
    fn editor_styles_read_as_fixed_sentences() {
        let described = |expression: &str| {
            Trigger::Cron { expression: expression.into(), time_zone: "Europe/Rome".into() }.description()
        };
        assert_eq!(described("0 9 * * *"), "Every day at 09:00 · Europe/Rome");
        assert_eq!(described("0 9,18 * * *"), "Every day at 09:00, 18:00 · Europe/Rome");
        assert_eq!(described("0 09 * * *"), "Every day at 09:00 · Europe/Rome");
        assert_eq!(described("47 * * * *"), "Every hour at minute 47 · Europe/Rome");
        assert_eq!(described("30 8 * * 1-5"), "Every weekday at 08:30 · Europe/Rome");
        assert_eq!(described("0 9 * * 1"), "Every Monday at 09:00 · Europe/Rome");
        assert_eq!(described("0 9 * * 0"), "Every Sunday at 09:00 · Europe/Rome");
        assert_eq!(described("15 23 31 * *"), "Every month on day 31 at 23:15 · Europe/Rome");
        for other in ["*/15 * * * *", "0 9 * * 1,3", "0 9 1 6 *", "0 9 1 * 1"] {
            let text = described(other);
            assert!(text.ends_with(" · Europe/Rome") && !text.starts_with("Every day at"), "{text}");
        }
    }

    #[test]
    fn event_filters_require_all_fields() {
        let t = Trigger::Event {
            source: "github".into(),
            event: "pull_request.opened".into(),
            filters: [("repo".into(), "owner/repo".into())].into(),
        };
        assert!(t.matches(&serde_json::json!({"source":"github","event":"pull_request.opened","repo":"owner/repo"})));
        assert!(!t.matches(&serde_json::json!({"source":"github","event":"pull_request.opened","repo":"other/repo"})));
    }
    #[test]
    fn a_cron_run_is_delayed_by_the_roll_and_nothing_else_is() {
        let cron = Trigger::Cron { expression: "0 9 * * *".into(), time_zone: "UTC".into() };
        let mut asked = Vec::new();
        let mut roll = |max: u32| {
            asked.push(max);
            90
        };
        assert_eq!(cron.jittered(Some(1_000), 300, &mut roll), Some(91_000));
        assert_eq!(cron.jittered(None, 300, &mut roll), None);
        assert_eq!(cron.jittered(Some(1_000), 0, &mut roll), Some(1_000), "no jitter rolls nothing");
        assert_eq!(Trigger::Interval { seconds: 60 }.jittered(Some(1_000), 300, &mut roll), Some(1_000));
        assert_eq!(Trigger::Once { at: 5 }.jittered(Some(5), 300, &mut roll), Some(5));
        assert_eq!(asked, [300], "only a cron trigger with a jitter rolls, up to the jitter");
    }

    #[test]
    fn the_random_roll_stays_within_the_jitter() {
        assert_eq!(roll(0), 0);
        for _ in 0..200 {
            assert!(roll(5) <= 5);
        }
    }

    #[test]
    fn invalid_schedules_are_rejected() {
        assert!(Trigger::Interval { seconds: 0 }.validate(0).is_err());
        assert!(Trigger::Once { at: 0 }.validate(0).is_err());
        assert!(Trigger::Cron { expression: "* * * * *".into(), time_zone: "not-a-zone".into() }.validate(0).is_err());
    }
}
