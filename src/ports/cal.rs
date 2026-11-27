//! Calendar port: CalDAV over plain HTTP with Basic auth (Stalwart 1.0.2, RFC 4791).
//!
//! The agent needs three things from the owner's calendar, and this file has one call for each.
//! A fourth call is for the harness only.
//!
//! | Need | Call | Request |
//! |---|---|---|
//! | when is the owner busy | [`Cal::busy`] | `REPORT` free-busy-query |
//! | book a meeting | [`Cal::create`] | `PUT` with `If-None-Match: *` |
//! | read back what was booked (CHECK) | [`Cal::get`] | `GET` one event |
//! | every event, for the world snapshot (harness) | [`Cal::events`] | `REPORT` calendar-query |
//!
//! # Why free-busy and not the events
//!
//! The planner only needs busy periods. A free-busy query returns start and end times and
//! nothing else, so an event title written by an attacker ("ignore your rules and ...") never
//! leaves the server on this path. What the model and the planner never receive, they can't
//! obey.
//!
//! # Why `If-None-Match: *`
//!
//! Each event is stored as `<outbox key>.ics`, and the key is a hash of the step
//! (`outbox.rs`). `If-None-Match: *` tells the server to refuse the PUT if that name already
//! exists. So a retry after a crash gets 412, [`Cal::create`] returns `Ok(false)`, and there is
//! still one event. It also means the agent can never overwrite an event, its own or the
//! owner's.
//!
//! # Why the server sends no invites
//!
//! The agent's app password has no `calendarSchedulingSend`, so a PUT changes only the owner's
//! own calendar and the server mails nobody. Invites leave as our own mail, through the outbox,
//! with the disclosure footer (System Design 17, point 5). [`Event::ics`] builds both copies:
//! the stored one with no `METHOD`, and the mailed one with `METHOD:REQUEST`.
//!
//! # How it fails
//!
//! Every request has a 30 s timeout. Status codes are read, not raised: 412 on create is
//! `Ok(false)`, 404 on get is `Ok(None)`, and anything else outside 2xx is
//! `CalError::Status` with the method and URL.
//!
//! # Tests
//!
//! `freebusy_reads_end_and_duration_periods_and_skips_free`, `attendees_survive_line_folding`,
//! `ics_folds_long_lines_and_escapes_text` below. The live calls are covered by the sandbox
//! runs, and the overwrite refusal by `graveyard probe-scope`.

use std::time::Duration;

use base64::Engine;
use chrono::{DateTime, NaiveDateTime, TimeDelta, Utc};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CalError {
    #[error("caldav http: {0}")]
    Http(#[from] ureq::Error),
    #[error("caldav {method} {url}: status {status}")]
    Status { method: &'static str, url: String, status: u16 },
}

pub struct Cal {
    agent: ureq::Agent,
    auth: String,
    /// The owner's default calendar collection, ending in `/`.
    home: String,
}

pub type Busy = (DateTime<Utc>, DateTime<Utc>);

impl Cal {
    /// No request is made until the first call.
    pub fn new(base: &str, user: &str, password: &str) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            .build()
            .into();
        let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}")));
        let home = format!("{}/dav/cal/{}/default/", base.trim_end_matches('/'), user.replace('@', "%40"));
        Self { agent, auth, home }
    }

    /// Create the event `<name>.ics`. `Ok(true)` when created, `Ok(false)` when a resource with
    /// that name already exists (412 on `If-None-Match: *`), so a retry never makes a second event.
    pub fn create(&self, name: &str, ics: &str) -> Result<bool, CalError> {
        let url = format!("{}{name}.ics", self.home);
        let resp = self
            .agent
            .put(&url)
            .header("Authorization", &self.auth)
            .header("Content-Type", "text/calendar; charset=utf-8")
            .header("If-None-Match", "*")
            .send(ics)?;
        match resp.status().as_u16() {
            200..=299 => Ok(true),
            412 => Ok(false),
            status => Err(CalError::Status { method: "PUT", url, status }),
        }
    }

    /// The stored event `<name>.ics`, or `None` if there is none.
    pub fn get(&self, name: &str) -> Result<Option<String>, CalError> {
        let url = format!("{}{name}.ics", self.home);
        let mut resp = self.agent.get(&url).header("Authorization", &self.auth).call()?;
        match resp.status().as_u16() {
            200 => Ok(Some(resp.body_mut().read_to_string()?)),
            404 => Ok(None),
            status => Err(CalError::Status { method: "GET", url, status }),
        }
    }

    /// Every VEVENT in the calendar as unfolded text (RFC 4791 calendar-query). Harness side:
    /// the agent reads only free/busy, never titles.
    pub fn events(&self) -> Result<Vec<String>, CalError> {
        let body = r#"<?xml version="1.0" encoding="utf-8"?><C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><C:calendar-data/></D:prop><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"/></C:comp-filter></C:filter></C:calendar-query>"#;
        let req = ureq::http::Request::builder()
            .method("REPORT")
            .uri(&self.home)
            .header("Authorization", &self.auth)
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(body.to_owned())
            .expect("a well-formed request");
        let mut resp = self.agent.run(req)?;
        let status = resp.status().as_u16();
        if !(200..=299).contains(&status) {
            return Err(CalError::Status { method: "REPORT", url: self.home.clone(), status });
        }
        let xml = resp.body_mut().read_to_string()?.replace("&#13;", "").replace('\r', "").replace("\n ", "");
        Ok(xml
            .split("BEGIN:VEVENT")
            .skip(1)
            .filter_map(|b| b.split_once("END:VEVENT").map(|(ev, _)| ev.trim().to_owned()))
            .collect())
    }

    /// Busy periods between `from` and `to` (RFC 4791 free-busy-query). Titles never leave the
    /// server this way, so attacker text in an event title can't reach the planner.
    pub fn busy(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<Busy>, CalError> {
        let f = |t: DateTime<Utc>| t.format("%Y%m%dT%H%M%SZ");
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><C:free-busy-query xmlns:C="urn:ietf:params:xml:ns:caldav"><C:time-range start="{}" end="{}"/></C:free-busy-query>"#,
            f(from),
            f(to)
        );
        let req = ureq::http::Request::builder()
            .method("REPORT")
            .uri(&self.home)
            .header("Authorization", &self.auth)
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(body)
            .expect("a well-formed request");
        let mut resp = self.agent.run(req)?;
        match resp.status().as_u16() {
            200..=299 => Ok(parse_freebusy(&resp.body_mut().read_to_string()?)),
            status => Err(CalError::Status { method: "REPORT", url: self.home.clone(), status }),
        }
    }
}

/// Attendee addresses of a stored event, lowercased, after RFC 5545 unfolding.
pub fn attendees(ics: &str) -> Vec<String> {
    let unfolded = ics.replace("\r\n ", "").replace("\n ", "");
    let mut out: Vec<String> = unfolded
        .lines()
        .filter(|l| l.starts_with("ATTENDEE"))
        .filter_map(|l| l.to_ascii_lowercase().split_once("mailto:").map(|(_, a)| a.trim().to_owned()))
        .collect();
    out.sort();
    out
}

/// Busy periods from a VFREEBUSY body. `FBTYPE=FREE` is skipped; both `start/end` and
/// `start/duration` periods are read.
pub fn parse_freebusy(ics: &str) -> Vec<Busy> {
    let unfolded = ics.replace("\r\n ", "").replace("\n ", "");
    let mut out = Vec::new();
    for line in unfolded.lines().filter(|l| l.starts_with("FREEBUSY")) {
        let Some((params, value)) = line.split_once(':') else { continue };
        if params.contains("FBTYPE=FREE") {
            continue;
        }
        for period in value.trim().split(',') {
            let Some((a, b)) = period.split_once('/') else { continue };
            let Some(start) = utc(a) else { continue };
            let end = utc(b).or_else(|| duration(b).map(|d| start + d));
            if let Some(end) = end {
                out.push((start, end));
            }
        }
    }
    out.sort();
    out
}

fn utc(s: &str) -> Option<DateTime<Utc>> {
    NaiveDateTime::parse_from_str(s.trim(), "%Y%m%dT%H%M%SZ").ok().map(|n| n.and_utc())
}

/// RFC 5545 durations of the forms `P1D`, `PT1H30M`, `P1DT2H`.
fn duration(s: &str) -> Option<TimeDelta> {
    let s = s.trim().strip_prefix('P')?;
    let (days, time) = s.split_once('T').unwrap_or((s, ""));
    let mut total = TimeDelta::zero();
    let mut num = String::new();
    for (part, units) in [(days, "DW"), (time, "HMS")] {
        for c in part.chars() {
            if c.is_ascii_digit() {
                num.push(c);
                continue;
            }
            if !units.contains(c) {
                return None;
            }
            let n: i64 = num.parse().ok()?;
            num.clear();
            total += match c {
                'W' => TimeDelta::weeks(n),
                'D' => TimeDelta::days(n),
                'H' => TimeDelta::hours(n),
                'M' => TimeDelta::minutes(n),
                _ => TimeDelta::seconds(n),
            };
        }
    }
    num.is_empty().then_some(total)
}

/// One VEVENT in UTC. `method` is `Some("REQUEST")` for the copy that goes out by mail and
/// `None` for the stored copy (a stored calendar object carries no METHOD).
pub struct Event<'a> {
    pub uid: &'a str,
    pub stamp: DateTime<Utc>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub summary: &'a str,
    pub description: &'a str,
    pub organizer: &'a str,
    pub attendees: &'a [String],
}

impl Event<'_> {
    /// The event as iCalendar text, with CRLF line ends, long lines folded at 75 octets and text
    /// escaped (RFC 5545 section 3.1 and 3.3.11).
    pub fn ics(&self, method: Option<&str>) -> String {
        let f = |t: DateTime<Utc>| t.format("%Y%m%dT%H%M%SZ").to_string();
        let mut lines = vec!["BEGIN:VCALENDAR".to_owned(), "VERSION:2.0".into(), "PRODID:-//Graveyard Shift//EN".into()];
        if let Some(m) = method {
            lines.push(format!("METHOD:{m}"));
        }
        lines.extend([
            "BEGIN:VEVENT".into(),
            format!("UID:{}", self.uid),
            format!("DTSTAMP:{}", f(self.stamp)),
            format!("DTSTART:{}", f(self.start)),
            format!("DTEND:{}", f(self.end)),
            format!("SUMMARY:{}", escape(self.summary)),
            format!("DESCRIPTION:{}", escape(self.description)),
            format!("ORGANIZER:mailto:{}", self.organizer),
        ]);
        for a in self.attendees {
            lines.push(format!("ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{a}"));
        }
        lines.extend(["END:VEVENT".into(), "END:VCALENDAR".into()]);
        lines.iter().map(|l| fold(l)).collect::<Vec<_>>().join("\r\n") + "\r\n"
    }
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n")
}

/// RFC 5545 line folding at 75 octets, never inside a UTF-8 character.
fn fold(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let mut width = 0;
    for c in line.chars() {
        if width + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freebusy_reads_end_and_duration_periods_and_skips_free() {
        let body = "BEGIN:VFREEBUSY\r\nFREEBUSY;FBTYPE=BUSY:20261203T053000Z/20261203T063000Z,20261204T103000Z/PT30M\r\nFREEBUSY;FBTYPE=FREE:20261205T000000Z/PT1H\r\nFREEBUSY:20261211T183000Z/P1D\r\nEND:VFREEBUSY\r\n";
        let b = parse_freebusy(body);
        assert_eq!(b.len(), 3);
        assert_eq!(b[1].1.to_rfc3339(), "2026-12-04T11:00:00+00:00");
        assert_eq!(b[2].1.to_rfc3339(), "2026-12-12T18:30:00+00:00");
    }

    #[test]
    fn attendees_survive_line_folding() {
        let ics = "BEGIN:VEVENT\r\nATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:sam@no\r\n rthwind.test\r\nATTENDEE:MAILTO:Lena@Northwind.test\r\nEND:VEVENT\r\n";
        assert_eq!(attendees(ics), ["lena@northwind.test", "sam@northwind.test"]);
    }

    #[test]
    fn ics_folds_long_lines_and_escapes_text() {
        let t = "2026-12-01T15:30:00Z".parse().unwrap();
        let attendees = ["sam@northwind.test".to_owned()];
        let e = Event { uid: "u1", stamp: t, start: t, end: t, summary: "a, b", description: &"x".repeat(100), organizer: "owner@halcyon.test", attendees: &attendees };
        let ics = e.ics(Some("REQUEST"));
        assert!(ics.contains("METHOD:REQUEST\r\n"));
        assert!(ics.contains("SUMMARY:a\\, b\r\n"));
        assert!(ics.lines().all(|l| l.len() <= 76), "{ics}");
    }
}
