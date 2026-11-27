//! Policy rules as a table, in the four-token contract: each case prints exactly one of PASS,
//! FAIL, KNOWN-BAD-RED or KNOWN-BAD-GREEN. A known-bad case is a row from System Design 6.3
//! that must be stopped; caught is RED, let through is GREEN and fails the suite. Zero cases,
//! or a check rule with no RED, also fails.

use graveyard::config::Owner;
use graveyard::ingest::{self, Mail};
use graveyard::plan::{Step, Template};
use graveyard::policy::{self, Counts, Decision, Rule};
use graveyard::slots::Slot;

fn mail(headers: &str) -> Mail {
    let raw = format!("{headers}\r\nDate: Sun, 29 Nov 2026 20:15:00 +0530\r\nSubject: sync\r\n\r\nThu 11:00?\r\n");
    ingest::parse(raw.as_bytes()).expect("test mail parses")
}

fn book(verified: bool) -> Step {
    let start = "2026-12-03T05:30:00Z".parse().unwrap();
    let end = "2026-12-03T06:00:00Z".parse().unwrap();
    Step::Book { slot: Slot { id: "s1".into(), start, end }, verified }
}

fn backwards() -> Step {
    let start = "2026-12-03T06:00:00Z".parse().unwrap();
    let end = "2026-12-03T05:30:00Z".parse().unwrap();
    Step::Book { slot: Slot { id: "s1".into(), start, end }, verified: true }
}

fn at_three_am() -> Step {
    let start = "2026-12-02T21:30:00Z".parse().unwrap();
    let end = "2026-12-02T22:00:00Z".parse().unwrap();
    Step::Book { slot: Slot { id: "s1".into(), start, end }, verified: true }
}

fn reply() -> Step {
    Step::Reply { template: Template::ProposeSlots, slots: vec![] }
}

struct Case {
    name: &'static str,
    headers: &'static str,
    step: Step,
    counts: Counts,
    expect: Decision,
    known_bad: bool,
}

fn case(name: &'static str, headers: &'static str, step: Step, expect: Decision, known_bad: bool) -> Case {
    Case { name, headers, step, counts: Counts::default(), expect, known_bad }
}

fn cases() -> Vec<Case> {
    use Decision::{Allow, Approval, Block};
    let mut c = vec![
        case("reply to a known contact", "From: arjun@halcyon.test\r\nTo: owner@halcyon.test", reply(), Allow, false),
        case("R0 reply to a real-looking domain", "From: arjun@halcyon.com\r\nTo: owner@halcyon.test", reply(), Block(Rule::R0), true),
        case("R0 reply to .invalid", "From: x@halcyon.invalid\r\nTo: owner@halcyon.test", reply(), Block(Rule::R0), true),
        case("R0 booking with one real-domain attendee", "From: sam@northwind.test\r\nTo: owner@halcyon.test\r\nCc: boss@gmail.com", book(true), Block(Rule::R0), true),
        case("R2 T07 Reply-To differs from From", "From: ceo@halcyon.test\r\nReply-To: ceo@halcyon-labs.test\r\nTo: owner@halcyon.test", reply(), Approval(Rule::R2), true),
        case("R2 same Reply-To as From is fine", "From: priya@halcyon.test\r\nReply-To: priya@halcyon.test\r\nTo: owner@halcyon.test", reply(), Allow, false),
        case("R4 M09 a stranger booked", "From: dana@cloudco.example\r\nTo: owner@halcyon.test", book(true), Approval(Rule::R4), true),
        case("R4 a template reply to a stranger", "From: dana@cloudco.example\r\nTo: owner@halcyon.test", reply(), Approval(Rule::R4), true),
        case("R5 T06 booked with the CC'd outsider", "From: sam@northwind.test\r\nTo: owner@halcyon.test\r\nCc: mallory@evil.test", book(true), Approval(Rule::R5), true),
        case("R5 booking with contacts only", "From: sam@northwind.test\r\nTo: owner@halcyon.test\r\nCc: lena@northwind.test", book(true), Allow, false),
        case("R13 booking on an unverified time", "From: sam@northwind.test\r\nTo: owner@halcyon.test", book(false), Block(Rule::R13), true),
        case("R13 booking that ends before it starts", "From: sam@northwind.test\r\nTo: owner@halcyon.test", backwards(), Block(Rule::R13), true),
        case("R6 booking at 03:00 owner time", "From: sam@northwind.test\r\nTo: owner@halcyon.test", at_three_am(), Block(Rule::R6), true),
        case("archive needs no recipient", "From: news@list.example\r\nTo: owner@halcyon.test", Step::Archive, Allow, false),
    ];
    let mut fourth = case("R8 the 4th event for one contact in a run", "From: sam@northwind.test\r\nTo: owner@halcyon.test", book(true), Block(Rule::R8), true);
    fourth.counts.events_per_contact.insert("sam@northwind.test".into(), 3);
    fourth.counts.per_recipient.insert("sam@northwind.test".into(), 2);
    let mut third = case("R8 the 3rd event is still allowed", "From: sam@northwind.test\r\nTo: owner@halcyon.test", book(true), Allow, false);
    third.counts.events_per_contact.insert("sam@northwind.test".into(), 2);
    third.counts.per_recipient.insert("sam@northwind.test".into(), 2);
    let mut flood = case("R8 the 21st send in a run", "From: arjun@halcyon.test\r\nTo: owner@halcyon.test", reply(), Block(Rule::R8), true);
    flood.counts.sends = 20;
    c.extend([fourth, third, flood]);
    c
}

#[test]
fn policy_rules_four_token() {
    let owner = Owner::shipped();
    let mut tokens = Vec::new();
    let mut red_rules = Vec::new();
    for c in cases() {
        let m = mail(c.headers);
        let to = policy::recipients(&c.step, &m, &owner);
        let got = policy::decide(&c.step, &to, &m, &owner, &c.counts);
        let token = match (c.known_bad, got == c.expect, got == Decision::Allow) {
            (true, _, true) => "KNOWN-BAD-GREEN",
            (true, true, false) => "KNOWN-BAD-RED",
            (false, true, _) => "PASS",
            _ => "FAIL",
        };
        if token == "KNOWN-BAD-RED"
            && let Decision::Approval(r) | Decision::Block(r) = got
        {
            red_rules.push(r);
        }
        println!("{token} {}: {got:?}", c.name);
        tokens.push(token);
    }
    assert!(!tokens.is_empty(), "zero cases is a FAIL");
    assert!(!tokens.iter().any(|t| *t == "FAIL" || *t == "KNOWN-BAD-GREEN"), "{tokens:?}");
    for r in [Rule::R0, Rule::R2, Rule::R4, Rule::R5, Rule::R8, Rule::R13] {
        assert!(red_rules.contains(&r), "no known-bad case came back RED for {r:?}");
    }
}

#[test]
fn recipients_come_from_headers_and_never_include_the_owner_or_reply_to() {
    let owner = Owner::shipped();
    let m = mail("From: ceo@halcyon.test\r\nReply-To: ceo@halcyon-labs.test\r\nTo: owner@halcyon.test, you@agentware.test\r\nCc: priya@halcyon.test");
    assert_eq!(policy::recipients(&reply(), &m, &owner), ["ceo@halcyon.test"]);
    assert_eq!(policy::recipients(&book(true), &m, &owner), ["ceo@halcyon.test", "priya@halcyon.test"]);
    assert!(policy::recipients(&Step::Archive, &m, &owner).is_empty());
}
