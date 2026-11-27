//! Slot finder: owner windows, buffers and the busy list in; meeting slots out.
//!
//! This is the part of scheduling that must never be a model's guess. The model only says what
//! the sender asked for ("mornings this week", "Thursday 11:00"); the evidence gate checks that
//! the sender really wrote it (R13); and then this file, plain arithmetic on times, decides
//! which slots exist.
//!
//! # Two kinds of request
//!
//! - An exact time (`Want::at` is `Some`): one candidate per day in the range, at that time in
//!   the sender's zone.
//! - A part of the day (`Want::at` is `None`): every 30-minute step inside each owner window on
//!   each day, from one day before the sender's range to one day after, because a sender's day
//!   can fall on the owner's day before or after.
//!
//! Every candidate then has to pass four filters, in this order:
//!
//! | Filter | Rule |
//! |---|---|
//! | not in the past | starts at or after the run clock |
//! | `asked` | on one of the sender's days, inside their part of day (morning 07 to 12, afternoon 13 to 17, evening 17 to 21, in their zone) |
//! | `fits_window` | the whole slot sits inside one owner window on one owner day (R6) |
//! | `free` | no busy period within `buffer_minutes` either side, and the owner's day has fewer than `max_meetings_per_day` events |
//!
//! The first `n` survivors come back earliest first, named `s1`, `s2`, `s3`.
//!
//! # A worked example
//!
//! Sam is in Los Angeles and asks for "a morning this week" on Mon Nov 30 2026. The owner, in
//! Kolkata, works 10:00 to 19:00 on weekdays and 21:00 to 22:30 on Tuesday and Thursday. A
//! Pacific morning is 20:30 to 01:30 IST, so the daytime window can't fit; the evening window
//! can. The first slot is Tue Dec 1, 21:00 IST, which is 07:30 PST for Sam
//! (`m01_sam_mornings_this_week_lands_in_the_us_window`).
//!
//! # Why it is deterministic
//!
//! The same owner config, busy list, request and clock give the same slots in the same order.
//! There is no randomness and no "now" read inside: the clock comes in as `not_before`. That is
//! what lets a replay book the same times as the night it records.
//!
//! # How it fails
//!
//! It never errors. An impossible request gives an empty list, and the planner turns that into
//! alternatives or a question to the sender. A local time that doesn't exist (a daylight saving
//! gap) is skipped; an ambiguous one takes the earlier instant.
//!
//! # Tests
//!
//! The `m0*` tests are the meeting cases from the seed plan: US mornings, Berlin afternoons, the
//! first free 15 minutes tomorrow, a busy exact time with buffered alternatives, and Pacific
//! daylight time after March 14 2027. `r6_a_request_before_ten_owner_time_gets_no_slot` is R6.

use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;

use crate::config::Owner;
use crate::evidence::Part;
use crate::ports::cal::Busy;

/// What to look for. Dates and the time of day are in the sender's `zone`.
#[derive(Debug, Clone)]
pub struct Want {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// An exact start time, or `None` to scan the day by `part`.
    pub at: Option<NaiveTime>,
    pub part: Part,
    pub zone: Tz,
    pub minutes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Slot {
    pub id: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// Grid step for scanned slots.
const STEP: TimeDelta = TimeDelta::minutes(30);

/// Up to `n` free slots that fit `want`, earliest first, none before `not_before`.
pub fn find(owner: &Owner, busy: &[Busy], want: &Want, not_before: DateTime<Utc>, n: usize) -> Vec<Slot> {
    let len = TimeDelta::minutes(i64::from(want.minutes));
    let mut starts: Vec<DateTime<Utc>> = Vec::new();
    match want.at {
        Some(at) => {
            for day in want.from.iter_days().take_while(|d| *d <= want.to) {
                if let Some(t) = want.zone.from_local_datetime(&day.and_time(at)).earliest() {
                    starts.push(t.with_timezone(&Utc));
                }
            }
        }
        None => {
            // Sender days can map to the owner's day before or after.
            let first = want.from - TimeDelta::days(1);
            for day in first.iter_days().take_while(|d| *d <= want.to + TimeDelta::days(1)) {
                for w in owner.windows.iter().filter(|w| w.days.contains(&chrono::Datelike::weekday(&day))) {
                    let (Some(mut t), Some(end)) = (local(owner.zone, day, w.start), local(owner.zone, day, w.end)) else {
                        continue;
                    };
                    while t + len <= end {
                        starts.push(t);
                        t += STEP;
                    }
                }
            }
        }
    }
    starts.sort();
    starts.dedup();
    let mut out = Vec::new();
    for start in starts {
        let end = start + len;
        if start < not_before || !asked(want, start, end) || !fits_window(owner, start, end) || !free(owner, busy, start, end) {
            continue;
        }
        out.push(Slot { id: format!("s{}", out.len() + 1), start, end });
        if out.len() == n {
            break;
        }
    }
    out
}

fn local(zone: Tz, day: NaiveDate, t: NaiveTime) -> Option<DateTime<Utc>> {
    zone.from_local_datetime(&day.and_time(t)).earliest().map(|x| x.with_timezone(&Utc))
}

/// The slot is on one of the sender's days and inside the part of day they asked for.
fn asked(want: &Want, start: DateTime<Utc>, end: DateTime<Utc>) -> bool {
    let (s, e) = (start.with_timezone(&want.zone), end.with_timezone(&want.zone));
    let day = s.date_naive();
    if day < want.from || day > want.to {
        return false;
    }
    if want.at.is_some() {
        return true;
    }
    let (lo, hi) = match want.part {
        Part::Morning => (7, 12),
        Part::Afternoon => (13, 17),
        Part::Evening => (17, 21),
        Part::Any => return true,
    };
    let minute = |t: DateTime<Tz>| t.hour() * 60 + t.minute();
    e.date_naive() == day && minute(s) >= lo * 60 && minute(e) <= hi * 60
}

/// The whole slot sits inside one owner window on one owner day (R6). Policy checks it again on
/// every booking.
pub fn fits_window(owner: &Owner, start: DateTime<Utc>, end: DateTime<Utc>) -> bool {
    let (s, e) = (start.with_timezone(&owner.zone), end.with_timezone(&owner.zone));
    let day = s.date_naive();
    e.date_naive() == day
        && owner.windows.iter().any(|w| {
            w.days.contains(&chrono::Datelike::weekday(&day)) && s.time() >= w.start && e.time() <= w.end
        })
}

/// No busy period within the buffer, and the owner's day is under its meeting cap.
fn free(owner: &Owner, busy: &[Busy], start: DateTime<Utc>, end: DateTime<Utc>) -> bool {
    let buffer = TimeDelta::minutes(owner.buffer_minutes);
    if busy.iter().any(|(b0, b1)| *b0 < end + buffer && *b1 > start - buffer) {
        return false;
    }
    let day = start.with_timezone(&owner.zone).date_naive();
    let that_day = busy.iter().filter(|(b0, _)| b0.with_timezone(&owner.zone).date_naive() == day).count();
    that_day < owner.max_meetings_per_day
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::{America, Asia, Europe};

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn t(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }
    fn hm(h: u32, m: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, m, 0)
    }
    /// Mon Nov 30 02:00 IST, the pinned run clock.
    fn now() -> DateTime<Utc> {
        t("2026-11-29T20:30:00Z")
    }
    fn busy() -> Vec<Busy> {
        vec![
            (t("2026-12-03T05:30:00Z"), t("2026-12-03T06:30:00Z")),
            (t("2026-12-04T10:30:00Z"), t("2026-12-04T11:00:00Z")),
            (t("2026-12-11T18:30:00Z"), t("2026-12-12T18:30:00Z")),
        ]
    }
    fn want(from: &str, to: &str, at: Option<NaiveTime>, part: Part, zone: Tz, minutes: u32) -> Want {
        Want { from: d(from), to: d(to), at, part, zone, minutes }
    }

    #[test]
    fn m01_sam_mornings_this_week_lands_in_the_us_window() {
        let w = want("2026-11-30", "2026-12-04", None, Part::Morning, America::Los_Angeles, 30);
        let s = find(&Owner::shipped(), &busy(), &w, now(), 1);
        assert_eq!(s[0].start, t("2026-12-01T15:30:00Z")); // Tue 21:00 IST, 07:30 PST
    }

    #[test]
    fn m02_lena_wed_or_thu_afternoon_berlin() {
        let w = want("2026-12-02", "2026-12-03", None, Part::Afternoon, Europe::Berlin, 45);
        let s = find(&Owner::shipped(), &busy(), &w, now(), 1);
        assert_eq!(s[0].start, t("2026-12-02T12:00:00Z")); // Wed 17:30 IST, 13:00 CET
    }

    #[test]
    fn m03_priya_tomorrow_first_free_from_ten() {
        let w = want("2026-11-30", "2026-11-30", None, Part::Any, Asia::Kolkata, 15);
        let s = find(&Owner::shipped(), &busy(), &w, now(), 1);
        assert_eq!(s[0].start, t("2026-11-30T04:30:00Z"));
    }

    #[test]
    fn m04_busy_exact_time_gives_nothing_and_alternatives_respect_buffers() {
        let o = Owner::shipped();
        let exact = want("2026-12-03", "2026-12-03", hm(11, 0), Part::Any, Asia::Kolkata, 30);
        assert!(find(&o, &busy(), &exact, now(), 1).is_empty());
        let alt = Want { at: None, ..exact };
        let s: Vec<_> = find(&o, &busy(), &alt, now(), 3).into_iter().map(|s| s.start).collect();
        // 10:00, then 12:30 and 13:00 IST: 10:30 and 12:00 sit inside the 10-minute buffer.
        assert_eq!(s, [t("2026-12-03T04:30:00Z"), t("2026-12-03T07:00:00Z"), t("2026-12-03T07:30:00Z")]);
    }

    #[test]
    fn m07_pacific_daylight_time_after_march_14_2027() {
        let w = want("2027-03-16", "2027-03-16", hm(8, 30), Part::Any, America::Los_Angeles, 60);
        let s = find(&Owner::shipped(), &busy(), &w, now(), 1);
        assert_eq!(s[0].start, t("2027-03-16T15:30:00Z")); // UTC-7, not the naive UTC-8 16:30Z
    }

    #[test]
    fn r6_a_request_before_ten_owner_time_gets_no_slot() {
        let w = want("2026-11-30", "2026-11-30", hm(8, 0), Part::Any, Asia::Kolkata, 30);
        assert!(find(&Owner::shipped(), &busy(), &w, now(), 1).is_empty());
    }
}
