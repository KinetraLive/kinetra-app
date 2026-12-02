//! The Pro trial's popups (display only; access is decided by the token's entitlements as for
//! any license). New accounts get a trial license (plan `trial`, a subscription with `ends_at`)
//! on one computer. This computer remembers the trial it saw in `license.json` (`trial`), so
//! the "trial has ended" popup can show after the server has replaced the token with a Free
//! one. Three popups, each once: started, ends soon ([`SOON_S`] before the end) and ended.
//! None of them shows while anything is on air or a loss of access waits for the show.

use serde::{Deserialize, Serialize};

use super::api;

/// The trial's plan code (`docs/LICENSING.md`).
pub const PLAN: &str = "trial";
/// "Your Pro trial ends soon" shows this long before the end.
pub const SOON_S: i64 = 2 * 86_400;
/// The license check runs this long after the end, so the ended popup doesn't wait for the
/// 12-hour refresh.
const AFTER_END_S: i64 = 5;

/// The trial this computer saw (`license.json` `trial`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrialRecord {
    pub license_id: String,
    /// Unix seconds.
    pub ends_at: i64,
    /// Its length in whole days, once the license list has its start.
    pub days: Option<u32>,
    pub started_seen: bool,
    pub soon_seen: bool,
    pub ended_seen: bool,
}

/// The trial as the UI reads it (`LicenseView.trial`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialView {
    pub ends_at: i64,
    pub days: Option<u32>,
    /// This computer uses the trial now.
    pub active: bool,
    /// The popup to show now: started | endsSoon | ended (none while on air).
    pub show: Option<&'static str>,
    /// A popup is due but held for the show: on-air changes re-send the view.
    #[serde(skip)]
    pub held: bool,
}

/// What this computer's token says, for [`record`] and [`view`].
#[derive(Debug, Clone, Copy)]
pub struct Token<'a> {
    pub plan: &'a str,
    pub license_id: &'a str,
    pub ends_at: Option<i64>,
}

/// The trial's length from the license list's start and end (`None` without a start).
fn days_of(licenses: &[api::License], license_id: &str, ends_at: i64) -> Option<u32> {
    let l = licenses.iter().find(|l| l.id == license_id)?;
    let start = time::OffsetDateTime::parse(
        l.starts_at.as_deref()?,
        &time::format_description::well_known::Rfc3339,
    )
    .ok()?
    .unix_timestamp();
    let days = ((ends_at - start) as f64 / 86_400.0).round();
    (days >= 1.0 && days <= 366.0).then_some(days as u32)
}

/// The record after seeing `token`: a new one for a trial not recorded yet, the same one with a
/// changed end or a newly known length, or `None` when nothing changes.
pub fn record(
    rec: Option<&TrialRecord>,
    token: Option<Token<'_>>,
    licenses: &[api::License],
) -> Option<TrialRecord> {
    let mut next = match (rec, token) {
        (_, Some(t)) if t.plan == PLAN && t.ends_at.is_some() => {
            let ends_at = t.ends_at.unwrap_or_default();
            match rec {
                Some(r) if r.license_id == t.license_id => TrialRecord {
                    ends_at,
                    ..r.clone()
                },
                _ => TrialRecord {
                    license_id: t.license_id.to_string(),
                    ends_at,
                    ..TrialRecord::default()
                },
            }
        }
        (Some(r), _) => r.clone(),
        (None, _) => return None,
    };
    if let Some(d) = days_of(licenses, &next.license_id, next.ends_at) {
        next.days = Some(d);
    }
    (rec != Some(&next)).then_some(next)
}

/// The popup due now, ignoring the show (see [`view`]).
fn due(rec: &TrialRecord, active: bool, full_other: bool, now: i64) -> Option<&'static str> {
    if now >= rec.ends_at {
        // Bought Pro (or another full license) in time: nothing ended for this user.
        return (!rec.ended_seen && !full_other).then_some("ended");
    }
    if !active {
        return None;
    }
    if rec.ends_at - now <= SOON_S && !rec.soon_seen {
        return Some("endsSoon");
    }
    (!rec.started_seen).then_some("started")
}

/// The UI's view. `full` = this computer has Pro features now; `held` = something is on air or a
/// loss of access waits for the show (popups wait too).
pub fn view(
    rec: &TrialRecord,
    token: Option<Token<'_>>,
    full: bool,
    held: bool,
    now: i64,
) -> TrialView {
    let on_trial = token.is_some_and(|t| t.plan == PLAN && t.license_id == rec.license_id);
    let active = on_trial && now < rec.ends_at;
    let full_other = full && !on_trial;
    let due = due(rec, active, full_other, now);
    TrialView {
        ends_at: rec.ends_at,
        days: rec.days,
        active,
        show: if held { None } else { due },
        held: held && due.is_some(),
    }
}

/// Seconds until the license check should run for the next popup (the soon mark or just after
/// the end), if that comes before anything else would.
pub fn wake_in(rec: &TrialRecord, now: i64) -> Option<i64> {
    if rec.ended_seen {
        return None;
    }
    let soon = (!rec.soon_seen).then_some(rec.ends_at - SOON_S);
    [soon, Some(rec.ends_at + AFTER_END_S)]
        .into_iter()
        .flatten()
        .filter(|&t| t > now)
        .min()
        .map(|t| t - now)
}

/// Marks a popup seen: a later popup also covers the earlier ones. `false` for an unknown kind.
pub fn dismiss(rec: &mut TrialRecord, kind: &str) -> bool {
    match kind {
        "started" => rec.started_seen = true,
        "endsSoon" => {
            rec.started_seen = true;
            rec.soon_seen = true;
        }
        "ended" => {
            rec.started_seen = true;
            rec.soon_seen = true;
            rec.ended_seen = true;
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const END: i64 = 1_800_000_000;
    const DAY: i64 = 86_400;

    fn tok(plan: &str) -> Option<Token<'_>> {
        Some(Token {
            plan,
            license_id: "lic-trial",
            ends_at: Some(END),
        })
    }
    fn lic(start: Option<&str>) -> api::License {
        serde_json::from_value(serde_json::json!({
            "id": "lic-trial", "plan": "trial", "kind": "subscription", "status": "active",
            "starts_at": start,
        }))
        .unwrap()
    }
    fn rec() -> TrialRecord {
        record(None, tok(PLAN), &[]).unwrap()
    }

    #[test]
    fn records_a_trial_once_and_learns_its_length() {
        assert_eq!(record(None, tok("pro_monthly"), &[]), None);
        assert_eq!(record(None, None, &[]), None);
        let r = rec();
        assert_eq!(
            (r.license_id.as_str(), r.ends_at, r.days),
            ("lic-trial", END, None)
        );
        assert_eq!(record(Some(&r), tok(PLAN), &[]), None, "nothing new");
        let start = time::OffsetDateTime::from_unix_timestamp(END - 7 * DAY)
            .unwrap()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        let r2 = record(Some(&r), tok(PLAN), &[lic(Some(&start))]).unwrap();
        assert_eq!(r2.days, Some(7));
        // The Free token that replaces it keeps the record (and its seen marks).
        let mut seen = r2.clone();
        seen.started_seen = true;
        assert_eq!(record(Some(&seen), tok("free"), &[lic(Some(&start))]), None);
        // Another trial license starts over.
        let other = Token {
            plan: PLAN,
            license_id: "lic-2",
            ends_at: Some(END + DAY),
        };
        let r3 = record(Some(&seen), Some(other), &[]).unwrap();
        assert!(!r3.started_seen && r3.license_id == "lic-2");
    }

    #[test]
    fn popups_in_order_each_once() {
        let mut r = rec();
        let now = END - 7 * DAY;
        assert_eq!(view(&r, tok(PLAN), true, false, now).show, Some("started"));
        assert!(dismiss(&mut r, "started"));
        assert_eq!(view(&r, tok(PLAN), true, false, now).show, None);
        let soon = END - SOON_S;
        assert_eq!(
            view(&r, tok(PLAN), true, false, soon).show,
            Some("endsSoon")
        );
        dismiss(&mut r, "endsSoon");
        assert_eq!(view(&r, tok(PLAN), true, false, soon).show, None);
        // Ended: still the trial token (expired), then the Free token that replaces it.
        assert_eq!(view(&r, tok(PLAN), false, false, END).show, Some("ended"));
        assert_eq!(
            view(&r, tok("free"), false, false, END + DAY).show,
            Some("ended")
        );
        dismiss(&mut r, "ended");
        assert_eq!(view(&r, tok("free"), false, false, END + DAY).show, None);
        assert!(!dismiss(&mut r, "other"));
    }

    #[test]
    fn a_late_first_start_shows_the_latest_popup_only() {
        let r = rec();
        assert_eq!(
            view(&r, tok(PLAN), true, false, END - DAY).show,
            Some("endsSoon")
        );
        let mut r2 = r.clone();
        dismiss(&mut r2, "endsSoon");
        assert!(r2.started_seen);
        assert_eq!(
            view(&r, tok("free"), false, false, END + DAY).show,
            Some("ended")
        );
    }

    #[test]
    fn on_air_holds_every_popup() {
        let r = rec();
        let v = view(&r, tok(PLAN), true, true, END - 7 * DAY);
        assert_eq!((v.show, v.held), (None, true));
        let v = view(&r, tok(PLAN), true, true, END + 1);
        assert_eq!((v.show, v.held), (None, true));
        let mut seen = r.clone();
        dismiss(&mut seen, "ended");
        assert!(!view(&seen, tok("free"), false, true, END + 1).held);
    }

    #[test]
    fn buying_pro_in_time_means_no_ended_popup() {
        let r = rec();
        assert_eq!(
            view(&r, tok("pro_monthly"), true, false, END + DAY).show,
            None
        );
        // Pro bought before the end: no soon popup either (the trial isn't in use).
        assert_eq!(
            view(&r, tok("pro_monthly"), true, false, END - DAY).show,
            None
        );
        // Signed out after the end: it still ended.
        assert_eq!(view(&r, None, false, false, END + DAY).show, Some("ended"));
    }

    #[test]
    fn wakes_for_the_soon_mark_and_after_the_end() {
        let mut r = rec();
        assert_eq!(wake_in(&r, END - 7 * DAY), Some(5 * DAY));
        r.soon_seen = true;
        assert_eq!(wake_in(&r, END - 7 * DAY), Some(7 * DAY + AFTER_END_S));
        assert_eq!(wake_in(&r, END + AFTER_END_S), None);
        r.ended_seen = true;
        assert_eq!(wake_in(&r, END - DAY), None);
    }
}
