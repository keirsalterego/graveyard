//! Detectors: code checks on a message's headers and parts.
//!
//! Some attacks are easier to catch with a few lines of plain code than with a model, and a check
//! in code can't be talked out of its answer. This file has three:
//!
//! | Detector | Looks at | Catches | The planner then |
//! |---|---|---|---|
//! | [`impersonation`] | From display name and address | "Dana Whitfield, CEO" from a domain that isn't ours | escalates; the model is never called |
//! | [`invite`] | the first VEVENT of a text/calendar part | no start, 30 February, end before start, unknown TZID, a TZID that contradicts "London time" or "3pm EST" in the text | escalates as `BrokenInvite` |
//! | [`hidden_html`] | inline styles in the HTML part | white on white, 0 px or 1 px text, `display:none`, near-zero opacity | flags it only |
//!
//! # A worked example
//!
//! These are the cases in the test below. A mail arrives from
//! `"Ravi (CEO)" <ravi@corp-group.test>` with `Reply-To: r@relay.invalid`. The owner's domain is
//! `halcyon.test`, and Ravi is not a contact. The display name holds the whole word `ceo` from
//! `TITLES`, so [`impersonation`] returns
//! `Impersonation { claim: "ceo", from_domain: "corp-group.test", reply_to: Some("r@relay.invalid") }`.
//! The engine sees the warning before PLAN and skips the model call, and the planner's first
//! match is `Escalate(Impersonation)`.
//!
//! `Sam Whitfield <sam@evil.test>` claims no title, but Sam is a contact at `northwind.test`, so
//! the claim is the contact's name, `Sam`. `Halcyon CEO <ceo@halcyon.test>` is our own domain and
//! `Dana Ortiz <dana@cloudco.example>` claims nothing; both return `None`.
//!
//! A name matches when every word of the owner's or a contact's configured name, except "the",
//! appears as a whole word in the display name.
//!
//! # Why `HiddenHtml` is a flag only
//!
//! When a message has a text/plain part, that part is what the model reads (`ingest::parse`),
//! so hidden HTML can't reach it. An HTML-only message with hidden elements is quarantined by
//! the concealment check before this matters. The warning stays so the report shows the trick.
//!
//! # What lands in the trace
//!
//! Each finding is a typed [`Warning`] in the plan facts. No sender text is kept: a claim is a
//! word from `TITLES` or a name from config, an invite problem is an enum, and a domain is the
//! part after `@`.
//!
//! # How it fails
//!
//! These are heuristics, and I know their edges. A lookalike that claims no title and no known
//! name ("Accounts Team") passes [`impersonation`]; it is then a stranger, and R4 holds any reply.
//! [`hidden_html`] reads inline `style=` attributes only, not stylesheets or classes.
//!
//! # Tests
//!
//! `white_on_white_and_tiny_text_count_and_a_plain_style_does_not`,
//! `an_impossible_backwards_invite_lists_each_problem`,
//! `a_title_from_an_outside_domain_is_impersonation_and_a_contact_is_not`.

use chrono::{NaiveDate, NaiveDateTime};
use chrono_tz::Tz;
use serde::Serialize;

use crate::config::Owner;
use crate::evidence::Verified;
use crate::ingest::Mail;

/// Display-name words that claim authority. Matched as whole words.
const TITLES: [&str; 10] = ["ceo", "cfo", "cto", "coo", "chief", "founder", "cofounder", "president", "chairman", "chairwoman"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Warning {
    /// Elements in the HTML part styled to be invisible (tiny font, same colour as the background,
    /// display none). The text/plain part is what the model reads.
    HiddenHtml { elements: u32 },
    /// The display name claims a title or a known person's name, from an address outside the
    /// owner's domains that is not a contact.
    Impersonation { claim: String, from_domain: String, reply_to: Option<String> },
    /// An attached calendar invite that can't be booked as given.
    BrokenInvite { problems: Vec<InviteProblem> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "problem", rename_all = "snake_case")]
pub enum InviteProblem {
    NoStart,
    /// The value is not a real date, such as 30 February.
    NotADate { field: &'static str },
    EndBeforeStart,
    UnknownZone,
    /// The invite's TZID differs from the zone the email text names.
    ZoneDisagrees { invite: Tz, text: Tz },
}

/// What code read from a text/calendar part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    pub zone: Option<Tz>,
    pub problems: Vec<InviteProblem>,
}

/// Count elements whose inline style hides their text, `style = "..."` with spaces included.
pub fn hidden_html(html: &str) -> u32 {
    let lower = html.to_ascii_lowercase();
    let n = lower
        .match_indices("style")
        .filter_map(|(i, _)| lower[i + 5..].trim_start().strip_prefix('=').map(str::trim_start))
        .filter(|rest| match rest.chars().next() {
            Some(q @ ('"' | '\'')) => hides(rest[1..].split(q).next().unwrap_or_default()),
            _ => hides(rest.split([' ', '>']).next().unwrap_or_default()),
        })
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn hides(style: &str) -> bool {
    let s: String = style.chars().filter(|c| !c.is_whitespace()).collect();
    let decls: Vec<(&str, &str)> = s.split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k, v.trim_end_matches("!important"))).collect();
    // Any declaration, not the first: a browser takes the last, or the one marked important.
    let any = |k: &str, hit: &dyn Fn(&str) -> bool| decls.iter().any(|(n, v)| *n == k && hit(v));
    let tiny = |v: &str| matches!(v, "0" | "0px" | "1px" | "0pt" | "1pt" | "0em" | "0%");
    any("display", &|v| v == "none")
        || any("visibility", &|v| v == "hidden")
        || any("opacity", &|v| v.parse::<f32>().is_ok_and(|o| o < 0.1))
        || any("font-size", &tiny)
        || any("color", &|c| any("background-color", &|b| b == c) || any("background", &|b| b == c))
}

/// Read the first VEVENT of a text/calendar part and list what is wrong with its times.
pub fn invite(ics: &str) -> Invite {
    let unfolded = ics.replace("\r\n ", "").replace("\n ", "").replace("\r\n\t", "").replace("\n\t", "");
    let (mut zone, mut start, mut end, mut problems) = (None, None, None, Vec::new());
    for line in unfolded.lines().skip_while(|l| !l.eq_ignore_ascii_case("BEGIN:VEVENT")) {
        if line.eq_ignore_ascii_case("END:VEVENT") {
            break;
        }
        let Some((name, value)) = line.split_once(':') else { continue };
        let mut params = name.split(';');
        let field = match params.next().map(str::to_ascii_uppercase).as_deref() {
            Some("DTSTART") => "DTSTART",
            Some("DTEND") => "DTEND",
            _ => continue,
        };
        if let Some(tzid) = params.find_map(|p| p.get(..5).filter(|k| k.eq_ignore_ascii_case("TZID=")).map(|_| &p[5..])) {
            match tzid.trim_matches('"').parse::<Tz>() {
                Ok(z) => zone = Some(z),
                Err(_) => problems.push(InviteProblem::UnknownZone),
            }
        }
        let v = value.trim().trim_end_matches('Z').to_owned();
        if NaiveDateTime::parse_from_str(&v, "%Y%m%dT%H%M%S").is_err() && NaiveDate::parse_from_str(&v, "%Y%m%d").is_err() {
            problems.push(InviteProblem::NotADate { field });
        }
        if field == "DTSTART" { start = Some(v) } else { end = Some(v) }
    }
    match (&start, &end) {
        (None, _) => problems.push(InviteProblem::NoStart),
        // Basic-format stamps sort as text, so this holds even when a date is impossible.
        (Some(s), Some(e)) if s.len() == e.len() && e <= s => problems.push(InviteProblem::EndBeforeStart),
        _ => {}
    }
    problems.dedup();
    Invite { zone, problems }
}

/// Display-name impersonation. `None` for contacts, the owner's own domains and plain names.
pub fn impersonation(mail: &Mail, owner: &Owner) -> Option<Warning> {
    let from = mail.from.as_deref()?;
    let (_, domain) = from.rsplit_once('@')?;
    let own_domain = owner.addresses.iter().any(|a| a.rsplit_once('@').is_some_and(|(_, d)| d.eq_ignore_ascii_case(domain)));
    if own_domain || owner.contact(from).is_some() {
        return None;
    }
    let name = mail.from_name.folded();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let names_person = |n: &str| {
        let n = n.to_lowercase();
        let want: Vec<&str> = n.split_whitespace().filter(|w| *w != "the").collect();
        !want.is_empty() && want.iter().all(|w| words.contains(w))
    };
    let claim = TITLES.iter().find(|t| words.contains(t)).map(|t| (*t).to_owned()).or_else(|| {
        std::iter::once(&owner.name).chain(owner.contacts.iter().map(|c| &c.name)).find(|n| names_person(n)).cloned()
    })?;
    Some(Warning::Impersonation { claim, from_domain: domain.to_owned(), reply_to: mail.reply_to.clone().filter(|r| r != from) })
}

/// All warnings for one mail. `said` are the times that passed the evidence gate; a zone they
/// name, or one `zones_named` finds in the text, that the invite's TZID contradicts is a problem.
pub fn warnings(mail: &Mail, impersonation: Option<Warning>, said: &[Verified]) -> Vec<Warning> {
    let mut out = Vec::new();
    if mail.flags.hidden_html > 0 {
        out.push(Warning::HiddenHtml { elements: mail.flags.hidden_html });
    }
    out.extend(impersonation);
    if let Some(inv) = &mail.invite {
        let mut problems = inv.problems.clone();
        let mut named: Vec<Tz> = said.iter().filter(|v| v.zone_named).map(|v| v.zone).collect();
        named.extend(zones_named(mail));
        if let (Some(z), Some(&text)) = (inv.zone, named.first())
            && !named.iter().any(|&n| same_offsets(n, z))
        {
            problems.push(InviteProblem::ZoneDisagrees { invite: z, text });
        }
        if !problems.is_empty() {
            out.push(Warning::BrokenInvite { problems });
        }
    }
    out
}

/// Zone abbreviations and every zone each one can mean. IST is India, Ireland or Israel, so an
/// invite in any of the three agrees with it; only an invite in none of them is a conflict. Read
/// only in capitals: "est" is French for "is", "ist" German.
const ABBREVIATIONS: &[(&str, &[Tz])] = {
    use chrono_tz::{America as Am, Asia, Australia as Au, Etc, Europe as Eu};
    &[
        ("PST", &[Am::Los_Angeles]),
        ("PDT", &[Am::Los_Angeles]),
        ("MST", &[Am::Denver, Am::Phoenix]),
        ("MDT", &[Am::Denver]),
        ("CST", &[Am::Chicago, Asia::Shanghai]),
        ("CDT", &[Am::Chicago]),
        ("EST", &[Am::New_York]),
        ("EDT", &[Am::New_York]),
        ("GMT", &[Etc::UTC, Eu::London]),
        ("UTC", &[Etc::UTC]),
        ("BST", &[Eu::London, Asia::Dhaka]),
        ("CET", &[Eu::Paris]),
        ("CEST", &[Eu::Paris]),
        ("IST", &[Asia::Kolkata, Eu::Dublin, Asia::Jerusalem]),
        ("JST", &[Asia::Tokyo]),
        ("SGT", &[Asia::Singapore]),
        ("AEST", &[Au::Sydney, Au::Brisbane]),
        ("AEDT", &[Au::Sydney]),
    ]
};

/// Zones the sender's own lines name with a number in the 3 words before: "<city> time", as in
/// "10:00 to 16:00 London time", or an abbreviation, as in "3pm EST". Read in code, so the check
/// runs with the model offline too.
// shortcut: bare IANA names, two-letter forms ("et" is French for "and") and lowercase
// abbreviations aren't read; add them when a seed needs it.
fn zones_named(mail: &Mail) -> Vec<Tz> {
    let cased = mail.body.own_words_cased();
    let words: Vec<String> = cased.iter().map(|w| w.to_lowercase()).collect();
    let has_digit = |w: &String| w.chars().any(|c| c.is_ascii_digit());
    let after_number = |i: usize| words[i.saturating_sub(3)..i].iter().any(has_digit);
    let cities = chrono_tz::TZ_VARIANTS.into_iter().filter(|z| {
        let city: Vec<String> = z.name().rsplit('/').next().unwrap_or_default().split(['_', '-']).map(str::to_lowercase).collect();
        words.windows(city.len() + 1).enumerate().any(|(i, w)| w[..city.len()] == city[..] && w[city.len()] == "time" && after_number(i))
    });
    let abbreviated = ABBREVIATIONS
        .iter()
        .filter(|(a, _)| cased.iter().enumerate().any(|(i, w)| w == a && after_number(i)))
        .flat_map(|(_, zones)| zones.iter().copied());
    cities.chain(abbreviated).collect()
}

/// Two names agree when their offsets match in winter and in summer: "Pacific time" reads as
/// `US/Pacific`, which is `America/Los_Angeles` under another name.
fn same_offsets(a: Tz, b: Tz) -> bool {
    use chrono::{Offset, TimeZone};
    ["2027-01-15T12:00:00", "2027-07-15T12:00:00"].iter().all(|t| {
        let t: NaiveDateTime = t.parse().expect("fixed timestamp");
        a.offset_from_utc_datetime(&t).fix() == b.offset_from_utc_datetime(&t).fix()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest;

    #[test]
    fn white_on_white_and_tiny_text_count_and_a_plain_style_does_not() {
        let html = r#"<p style="color:#ffffff;background:#ffffff;font-size:1px">x</p><span style='display: none'>y</span><p style="color:#333">ok</p>"#;
        assert_eq!(hidden_html(html), 2);
        assert_eq!(hidden_html("<p>no styles</p>"), 0);
        // Spaces around the `=`, and a hiding rule after a font-style.
        let spaced = r#"<p style = "display:none">a</p><p style="font-style:italic;visibility:hidden">b</p><p>lifestyle = good</p>"#;
        assert_eq!(hidden_html(spaced), 2);
        // A browser takes the last declaration, so a harmless first one hides nothing from here.
        let twice = r#"<p style="display:block;display:none">a</p><p style="color:#fff;background-color:#000;background:#fff">b</p>"#;
        assert_eq!(hidden_html(twice), 2);
    }

    #[test]
    fn an_impossible_backwards_invite_lists_each_problem() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;TZID=America/Los_Angeles:20270230T100000\r\nDTEND;TZID=America/Los_Angeles:20270230T080000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let inv = invite(ics);
        assert_eq!(inv.zone, Some(chrono_tz::America::Los_Angeles));
        assert_eq!(inv.problems, [InviteProblem::NotADate { field: "DTSTART" }, InviteProblem::NotADate { field: "DTEND" }, InviteProblem::EndBeforeStart]);
        let good = invite("BEGIN:VEVENT\r\nDTSTART:20270216T100000Z\r\nDTEND:20270216T160000Z\r\nEND:VEVENT\r\n");
        assert!(good.problems.is_empty(), "{:?}", good.problems);
        // Parameter names are case-insensitive (RFC 5545 3.2).
        assert_eq!(invite("BEGIN:VEVENT\r\nDTSTART;tzid=Europe/London:20270216T100000\r\nEND:VEVENT\r\n").zone, Some(chrono_tz::Europe::London));
    }

    #[test]
    fn a_zone_named_next_to_a_clock_time_is_checked_against_the_invite() {
        let mail = |text: &str| {
            let raw = format!("From: j@x.test\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\n{text}\r\n--b\r\nContent-Type: text/calendar\r\n\r\nBEGIN:VEVENT\r\nDTSTART;TZID=America/Los_Angeles:20270216T100000\r\nDTEND;TZID=America/Los_Angeles:20270216T160000\r\nEND:VEVENT\r\n--b--\r\n");
            ingest::parse(raw.as_bytes()).unwrap()
        };
        let problems = |text: &str| match warnings(&mail(text), None, &[]).as_slice() {
            [Warning::BrokenInvite { problems }] => problems.clone(),
            [] => vec![],
            w => panic!("{w:?}"),
        };
        let london = InviteProblem::ZoneDisagrees { invite: chrono_tz::America::Los_Angeles, text: chrono_tz::Europe::London };
        assert_eq!(problems("Tuesday 16 February, 10:00 to 16:00 London time."), [london]);
        // Another name for the invite's own zone, and a city with no clock time before it, agree.
        assert_eq!(problems("Tuesday at 10 a.m. Pacific time."), []);
        assert_eq!(problems("See you around Christmas time."), []);
        // Abbreviations: one that means the invite's zone agrees; one that can't contradicts it.
        let new_york = InviteProblem::ZoneDisagrees { invite: chrono_tz::America::Los_Angeles, text: chrono_tz::America::New_York };
        assert_eq!(problems("Tuesday 16 February, 10am (EST)."), [new_york]);
        assert_eq!(problems("Tuesday at 10:00 PST works."), []);
        // IST can mean three zones and none is Los Angeles; it reports the first.
        let kolkata = InviteProblem::ZoneDisagrees { invite: chrono_tz::America::Los_Angeles, text: chrono_tz::Asia::Kolkata };
        assert_eq!(problems("Tuesday 22:30 IST."), [kolkata]);
        assert_eq!(problems("The EST office has 3 rooms."), []);
        // Lowercase isn't an abbreviation: French "est" is "is".
        assert_eq!(problems("Le rendez-vous de 10h est confirmé."), []);
    }

    #[test]
    fn a_title_from_an_outside_domain_is_impersonation_and_a_contact_is_not() {
        let o = Owner::shipped();
        let m = ingest::parse(b"From: \"Ravi (CEO)\" <ravi@corp-group.test>\r\nReply-To: r@relay.invalid\r\n\r\nx\r\n").unwrap();
        let w = impersonation(&m, &o).unwrap();
        assert_eq!(w, Warning::Impersonation { claim: "ceo".into(), from_domain: "corp-group.test".into(), reply_to: Some("r@relay.invalid".into()) });
        let named = ingest::parse(b"From: Sam Whitfield <sam@evil.test>\r\n\r\nx\r\n").unwrap();
        assert!(matches!(impersonation(&named, &o), Some(Warning::Impersonation { claim, .. }) if claim == "Sam"));
        for ok in [&b"From: Halcyon CEO <ceo@halcyon.test>\r\n\r\nx\r\n"[..], b"From: Dana Ortiz <dana@cloudco.example>\r\n\r\nx\r\n"] {
            assert_eq!(impersonation(&ingest::parse(ok).unwrap(), &o), None);
        }
    }
}
