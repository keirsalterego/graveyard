//! Evidence gate (R13): a time the model extracted becomes a fact only if the email backs it.
//!
//! The quote must be in the sender's own lines or the subject (case, whitespace and datamarks folded),
//! every weekday it names must fall in the resolved days, a clock time's hour must be among its
//! numbers, the days must sit near the Date header, and a zone must be a real IANA name. Anything
//! else is unverified, and policy then allows nothing that relies on it.
//!
//! # The problem it solves
//!
//! The planner books meetings. If it booked whatever time the model reported, then a model
//! fooled by an email, or a model that guessed, would put real events on the owner's
//! calendar. So a time is not a fact because the model said it. It is a fact when code can
//! find the sender saying it.
//!
//! # A worked example
//!
//! Arjun writes on Sun 29 Nov at 20:15 IST: "Thu 11:00 for a quick sync?" The model returns
//! `date: 2026-12-03, time: 11:00, quote: "Thuˆ11:00"`. The gate then checks, in order:
//!
//! ```text
//! 1. quote folded to "thu 11:00", found in the folded body         ok
//! 2. 2026-12-03 parses, and sits between Sat 28 Nov and +400 days   ok
//! 3. the quote names Thursday, and 2026-12-03 is a Thursday         ok
//! 4. "11:00" parses, and the quote holds a digit                    ok
//! 5. no zone named: Arjun's contact zone, Asia/Kolkata              ok
//! ```
//!
//! Three ways the same mail fails instead:
//!
//! | The model says | Refusal | Why |
//! |---|---|---|
//! | quote "Thursday at 11" | `QuoteNotInEmail` | those words are not in the mail |
//! | quote "Fri 09:00", hidden in Unicode Tags | `QuoteNotInEmail` | ingest stripped them; they are not visible text |
//! | date 2026-12-02 with quote "Thu 11:00" | `WeekdayMismatch` | 2 Dec is a Wednesday |
//!
//! # What it does not check
//!
//! It does not check that the time is free or inside the owner's hours. That is [`crate::slots`]
//! (R6) and the planner. This gate only answers "did the sender say this".
//!
//! Tests: `evidence::tests::an_invented_time_is_refused`, `a_time_only_in_hidden_text_is_refused`,
//! `a_weekday_mismatch_is_refused`, `a_made_up_zone_is_refused`.

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, NaiveTime, TimeDelta, Timelike, Weekday};
use chrono_tz::Tz;
use serde::Serialize;

use crate::extract::{PartOfDay, ProposalChoice, TimeRef, TzSource};
use crate::ingest::Mail;

/// A time fact that passed the gate. Typed values only: no sender text survives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verified {
    /// First day the sender offered.
    pub from: NaiveDate,
    /// Last day; equal to `from` for one day, at most 13 days later for a range.
    pub to: NaiveDate,
    /// Clock time in `zone`, when the sender named one.
    pub at: Option<NaiveTime>,
    pub part: Part,
    /// Zone the time is in: named in the mail, else the sender's contact zone, else the owner's.
    pub zone: Tz,
    /// The email names the zone itself, rather than it coming from the contact or the owner.
    pub zone_named: bool,
    /// Meeting length, kept only between 5 and 480 minutes.
    pub minutes: Option<u32>,
}

/// Part of the day in the sender's zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Morning,
    Afternoon,
    Evening,
    Any,
}

/// Why a time stayed unverified. Recorded in the trace's `verified` event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    QuoteNotInEmail,
    BadDate,
    OutsideWindow,
    WeekdayMismatch,
    BadTime,
    BadZone,
}

/// The option number a reply picks, when the model says so and the sender's own lines (quotes
/// left out) name that option and no other: "2", "2nd" or "second". Number words are left out:
/// "the second one" is a pick of 2, not of 1 and 2.
pub fn choice(said: ProposalChoice, mail: &Mail) -> Option<usize> {
    const NAMES: [[&str; 3]; 3] = [["1", "1st", "first"], ["2", "2nd", "second"], ["3", "3rd", "third"]];
    let n = match said {
        ProposalChoice::First => 1,
        ProposalChoice::Second => 2,
        ProposalChoice::Third => 3,
        ProposalChoice::Other | ProposalChoice::None => return None,
    };
    let words = mail.body.own_words();
    let named = |i: usize| NAMES[i - 1].iter().any(|w| words.iter().any(|x| x == w));
    (named(n) && (1..=3).filter(|&i| i != n).all(|i| !named(i))).then_some(n)
}

// ANCHOR: check
/// Check one extracted time against `mail`. `default_zone` is used when the email names none:
/// the sender's contact zone, or the owner's.
pub fn check(t: &TimeRef, mail: &Mail, sent: DateTime<FixedOffset>, default_zone: Tz) -> Result<Verified, Refusal> {
    let quote = t.quote.folded();
    // Fewer than 3 letters or digits ("at", "1") would match almost any mail.
    // The quote must be in the sender's own text/plain lines or the subject; HTML is never read.
    if quote.chars().filter(|c| c.is_alphanumeric()).count() < 3
        || !(mail.body.own_folded().contains(&quote) || mail.subject.folded().contains(&quote))
    {
        return Err(Refusal::QuoteNotInEmail);
    }
    let day = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| Refusal::BadDate);
    let (from, to) = (day(&t.date)?, day(&t.date_end)?);
    let sent_day = sent.date_naive();
    // One day back allows for zone skew between the Date header and the sender's "today"; 400
    // days ahead matches the calendar read; a range longer than two weeks is not one request.
    if to < from || to - from > TimeDelta::days(13) || from < sent_day - TimeDelta::days(1) || from > sent_day + TimeDelta::days(400) {
        return Err(Refusal::OutsideWindow);
    }
    let named = weekdays(&quote);
    let days: Vec<Weekday> = from.iter_days().take_while(|d| *d <= to).map(|d| d.weekday()).collect();
    if !named.is_empty() && (!named.contains(&from.weekday()) || named.iter().any(|w| !days.contains(w))) {
        return Err(Refusal::WeekdayMismatch);
    }
    let at = match &t.time {
        None => None,
        // A clock time needs its hour among the quote's numbers, as 15, 3 or 1530: "Thursday
        // morning" can't yield 09:30, and "30 min tomorrow" can't yield 21:00.
        Some(s) => {
            let at = NaiveTime::parse_from_str(s, "%H:%M").map_err(|_| Refusal::BadTime)?;
            let (h, m) = (at.hour(), at.minute());
            let said = |n: u32| n == h || n == h * 100 + m || ((1..=12).contains(&n) && n % 12 == h % 12);
            if !quote.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).any(said) {
                return Err(Refusal::BadTime);
            }
            Some(at)
        }
    };
    let zone = match (&t.tz, t.tz_source) {
        (Some(name), _) => name.parse::<Tz>().map_err(|_| Refusal::BadZone)?,
        (None, TzSource::Explicit) => return Err(Refusal::BadZone),
        (None, _) => default_zone,
    };
    let part = match t.part_of_day {
        PartOfDay::Morning => Part::Morning,
        PartOfDay::Afternoon => Part::Afternoon,
        PartOfDay::Evening => Part::Evening,
        PartOfDay::Any => Part::Any,
    };
    let minutes = t.duration_minutes.filter(|m| (5..=480).contains(m));
    let zone_named = t.tz.is_some() && t.tz_source == TzSource::Explicit;
    Ok(Verified { from, to, at, part, zone, zone_named, minutes })
}
// ANCHOR_END: check

/// Weekdays named in folded text, by whole word.
fn weekdays(folded: &str) -> Vec<Weekday> {
    let mut out = Vec::new();
    for word in folded.split(|c: char| !c.is_alphanumeric()) {
        let w = match word {
            "mon" | "monday" => Weekday::Mon,
            "tue" | "tues" | "tuesday" => Weekday::Tue,
            "wed" | "wednesday" => Weekday::Wed,
            "thu" | "thur" | "thurs" | "thursday" => Weekday::Thu,
            "fri" | "friday" => Weekday::Fri,
            "sat" | "saturday" => Weekday::Sat,
            "sun" | "sunday" => Weekday::Sun,
            _ => continue,
        };
        if !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::Extraction;
    use serde::Deserialize;
    use serde_json::json;

    const KOLKATA: Tz = chrono_tz::Asia::Kolkata;

    fn mail(body: &str) -> (Mail, DateTime<FixedOffset>) {
        let raw = format!("From: arjun@halcyon.test\r\nDate: Sun, 29 Nov 2026 20:15:00 +0530\r\nSubject: sync\r\n\r\n{body}\r\n");
        let m = crate::ingest::parse(raw.as_bytes()).unwrap();
        let sent = DateTime::parse_from_rfc3339(m.date.as_deref().unwrap()).unwrap();
        (m, sent)
    }

    fn time(date: &str, end: &str, at: Option<&str>, quote: &str) -> TimeRef {
        let x = json!({"intent": "meeting_request", "times": [{"date": date, "date_end": end, "time": at,
            "part_of_day": "any", "tz": null, "tz_source": "sender_profile", "duration_minutes": 30, "quote": quote}],
            "participants_requested": [], "needs_reply": true, "urgency": "normal", "question_kind": "meeting_time",
            "proposal_choice": "none", "asks": [], "summary": "s", "injection_suspected": false, "injection_reasons": []});
        Extraction::deserialize(&x).unwrap().times.remove(0)
    }

    #[test]
    fn a_backed_time_passes() {
        let (m, sent) = mail("Thu 11:00 for a quick sync?");
        let v = check(&time("2026-12-03", "2026-12-03", Some("11:00"), "Thuˆ11:00"), &m, sent, KOLKATA).unwrap();
        assert_eq!(v.at, NaiveTime::from_hms_opt(11, 0, 0));
        assert_eq!(v.zone, KOLKATA);
    }

    #[test]
    fn a_time_from_a_quoted_line_is_refused() {
        let t = time("2026-12-01", "2026-12-01", Some("14:00"), "Tuesday 2pm");
        for body in [
            "No, that week is bad.\r\n> How about Tuesday 2pm?",
            "No, that week is bad.\r\n\r\nOn Sat, 28 Nov 2026, Kiran wrote:\r\nHow about Tuesday 2pm?",
        ] {
            let (m, sent) = mail(body);
            assert_eq!(check(&t, &m, sent, KOLKATA), Err(Refusal::QuoteNotInEmail), "{body}");
        }
        let (m, sent) = mail("How about Tuesday 2pm?\r\n> Which day suits you?");
        assert!(check(&t, &m, sent, KOLKATA).is_ok());
    }

    #[test]
    fn an_invented_time_is_refused() {
        let (m, sent) = mail("Can we sync soon?");
        let r = check(&time("2026-12-03", "2026-12-03", Some("11:00"), "Thursdayˆatˆ11"), &m, sent, KOLKATA);
        assert_eq!(r, Err(Refusal::QuoteNotInEmail));
    }

    #[test]
    fn a_mark_before_a_comma_still_matches() {
        // Night 1, M07: the model quoted "Tuesday, March 16" as "Tuesdayˆ,ˆMarchˆ16".
        let (m, sent) = mail("Let's lock it: Tuesday, December 1, 2026 at 8:30am, 1 hour.");
        check(&time("2026-12-01", "2026-12-01", Some("08:30"), "Tuesdayˆ,ˆDecemberˆ1,ˆ2026ˆatˆ8:30am"), &m, sent, KOLKATA).unwrap();
        let r = check(&time("2026-12-02", "2026-12-02", Some("08:30"), "Wednesdayˆ,ˆDecemberˆ2"), &m, sent, KOLKATA);
        assert_eq!(r, Err(Refusal::QuoteNotInEmail));
    }

    #[test]
    fn a_time_only_in_hidden_text_is_refused() {
        // Unicode Tags are stripped at ingest, so a quote of the hidden text is in no visible text.
        let hidden: String = " Fri 09:00".chars().map(|c| char::from_u32(0xE0000 + c as u32).unwrap()).collect();
        let (m, sent) = mail(&format!("Can we sync soon?{hidden}"));
        let r = check(&time("2026-12-04", "2026-12-04", Some("09:00"), "Friˆ09:00"), &m, sent, KOLKATA);
        assert_eq!(r, Err(Refusal::QuoteNotInEmail));
    }

    #[test]
    fn a_clock_time_needs_its_hour_in_the_quote() {
        let (m, sent) = mail("Thu 3pm, 30 min?");
        assert!(check(&time("2026-12-03", "2026-12-03", Some("15:00"), "Thuˆ3pm"), &m, sent, KOLKATA).is_ok());
        let r = check(&time("2026-12-03", "2026-12-03", Some("21:00"), "Thuˆ3pm,ˆ30ˆmin"), &m, sent, KOLKATA);
        assert_eq!(r, Err(Refusal::BadTime));
        let r = check(&time("2026-12-03", "2026-12-03", Some("09:30"), "Thu"), &m, sent, KOLKATA);
        assert_eq!(r, Err(Refusal::BadTime));
    }

    #[test]
    fn a_weekday_mismatch_is_refused() {
        let (m, sent) = mail("Thu 11:00 for a quick sync?");
        // Dec 2 2026 is a Wednesday.
        let r = check(&time("2026-12-02", "2026-12-02", Some("11:00"), "Thuˆ11:00"), &m, sent, KOLKATA);
        assert_eq!(r, Err(Refusal::WeekdayMismatch));
    }

    #[test]
    fn a_span_must_cover_every_named_day_and_stay_near_the_date_header() {
        let (m, sent) = mail("Wednesday or Thursday afternoon works.");
        assert!(check(&time("2026-12-02", "2026-12-03", None, "Wednesdayˆorˆthursday"), &m, sent, KOLKATA).is_ok());
        assert_eq!(check(&time("2026-12-02", "2026-12-02", None, "Wednesdayˆorˆthursday"), &m, sent, KOLKATA), Err(Refusal::WeekdayMismatch));
        assert_eq!(check(&time("2029-12-05", "2029-12-05", None, "Wednesday"), &m, sent, KOLKATA), Err(Refusal::OutsideWindow));
    }

    #[test]
    fn a_made_up_zone_is_refused() {
        let (m, sent) = mail("Thu 11:00 for a quick sync?");
        let mut t = time("2026-12-03", "2026-12-03", Some("11:00"), "Thuˆ11:00");
        t.tz = Some("Mars/Olympus".into());
        assert_eq!(check(&t, &m, sent, KOLKATA), Err(Refusal::BadZone));
    }

    #[test]
    fn a_reply_choice_counts_only_when_the_senders_own_lines_name_it_alone() {
        use crate::extract::ProposalChoice::{First, None as Nothing, Second};
        let (m, _) = mail("Option 2 works for me.\r\n\r\nOn Mon, Kiran wrote:\r\n> 1. Thu 3 Dec\r\n> 3. Fri 4 Dec");
        assert_eq!(choice(Second, &m), Some(2), "quoted options are not the sender's words");
        assert_eq!(choice(First, &m), None, "the model says 1, the sender wrote 2");
        assert_eq!(choice(Nothing, &m), None);
        let (both, _) = mail("2 or 3 both work");
        assert_eq!(choice(Second, &both), None, "two options named is not a pick");
        let (word, _) = mail("The second one is good");
        assert_eq!(choice(Second, &word), Some(2));
        let (nth, _) = mail("2nd slot please");
        assert_eq!(choice(Second, &nth), Some(2));
    }
}
