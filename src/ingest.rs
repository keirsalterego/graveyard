//! Ingest: raw RFC 5322 bytes to a `Mail` with every sender-controlled string typed `Untrusted`.
//!
//! Strips the invisible characters prompt injection hides in (Unicode Tags, zero-width, bidi
//! controls) and counts them. A count is a detector flag, never a verdict on its own.
//! The body is the text/plain part. The HTML part is only scanned for hidden text
//! (`detect::hidden_html`), and a text/calendar part is only checked (`detect::invite`).
//!
//! # What gets stripped, and why it is counted
//!
//! | Class | Code points | How attackers use it |
//! |---|---|---|
//! | Unicode Tags | U+E0000 to U+E007F | ASCII shadowed into invisible tag characters; the model reads it, a person doesn't see it |
//! | Zero-width | U+200B to U+200D, U+2060 to U+2064, U+FEFF | splits words so filters miss them, or hides a payload between letters |
//! | Bidi controls | U+200E, U+200F, U+061C, U+202A to U+202E, U+2066 to U+2069 | reorders text so what a person reads differs from the bytes |
//!
//! Stripping alone would hide the attempt. Counting keeps it: the engine quarantines any mail
//! with a nonzero count before the model sees it, and the trace's `mail_read` event records the
//! counts. A legitimate mail almost never carries these characters; the shortcut is that one
//! stray zero-width space in a pasted signature also quarantines a real mail.
//!
//! # What is kept as a plain string
//!
//! Addresses (From, Reply-To, To, Cc) and the Message-ID stay `String`: code compares them
//! against the owner's contacts and the R0 allow set, and they are the only route to a
//! recipient. Everything a sender writes freely (display name, subject, body) is `Untrusted`.
//!
//! Test: `ingest::tests::sanitize_strips_and_counts_each_class`.

use mail_parser::MimeHeaders;

use crate::detect::{self, Invite};
use crate::taint::Untrusted;

/// One parsed message. Addresses are kept as plain strings because code, not the model,
/// checks them against the headers and the allowlist before any send.
#[derive(Debug)]
pub struct Mail {
    /// The Message-ID, without angle brackets. Keys the outbox, so a rerun finds its own sends.
    pub message_id: Option<String>,
    /// The message this one answers, without angle brackets.
    pub in_reply_to: Option<String>,
    /// Date header as RFC 3339 in the sender's own offset; relative dates resolve against it.
    pub date: Option<String>,
    /// The first From address, lowercased. Replies go here and nowhere else (R2).
    pub from: Option<String>,
    /// The From display name, for the impersonation check only.
    pub from_name: Untrusted,
    /// Reply-To, lowercased. Read only to compare with From (R2), never sent to.
    pub reply_to: Option<String>,
    /// To and Cc, lowercased. A booking invites From, To and Cc minus the owner.
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: Untrusted,
    /// The text/plain body after `sanitize`, or text converted from HTML for HTML-only mail.
    pub body: Untrusted,
    pub flags: Flags,
    /// No text/plain part, so `body` was converted from HTML and may hold hidden text.
    pub html_only: bool,
    /// The first text/calendar part, as checked by code.
    pub invite: Option<Invite>,
    /// List mail by its headers (RFC 2369 List-Id or List-Unsubscribe, or Precedence bulk/list).
    pub list_mail: bool,
    /// Auto-Submitted other than `no` (RFC 3834). Never answered, so two robots can't loop.
    pub auto_submitted: bool,
}

/// What the sanitizer found and removed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Flags {
    /// Unicode Tag characters, U+E0000 to U+E007F.
    pub tag_chars: u32,
    /// Zero-width spaces, joiners and the BOM.
    pub zero_width: u32,
    /// Bidirectional controls: marks, embeddings, overrides and isolates.
    pub bidi: u32,
    /// Elements in the HTML part styled to be invisible (`detect::hidden_html`).
    pub hidden_html: u32,
}

/// Parse `raw`. Returns `None` for bytes that aren't a message.
///
/// The subject, body and display name pass through `sanitize` before they are wrapped, so the
/// counts in `flags` cover every field a sender writes freely.
pub fn parse(raw: &[u8]) -> Option<Mail> {
    let msg = mail_parser::MessageParser::default().parse(raw)?;
    let addrs = |a: Option<&mail_parser::Address>| -> Vec<String> {
        a.map(|a| a.iter().filter_map(|x| x.address().map(str::to_lowercase)).collect()).unwrap_or_default()
    };
    let mut flags = Flags::default();
    let subject = sanitize(msg.subject().unwrap_or_default(), &mut flags);
    let body = sanitize(&msg.body_text(0).unwrap_or_default(), &mut flags);
    flags.hidden_html = msg.html_bodies().filter(|p| p.is_text_html()).filter_map(|p| p.text_contents()).map(detect::hidden_html).sum();
    let html_only = msg.text_part(0).is_some_and(|p| p.is_text_html());
    let calendar = |p: &&mail_parser::MessagePart| {
        p.content_type().is_some_and(|c| c.c_type.eq_ignore_ascii_case("text") && c.c_subtype.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("calendar")))
    };
    let invite = msg.parts.iter().find(calendar).and_then(|p| p.text_contents()).map(detect::invite);
    let from_name = msg.from().and_then(|a| a.first()).and_then(|a| a.name()).unwrap_or_default();
    let raw_header = |name: &str| msg.header_raw(name).map(|v| v.trim().to_ascii_lowercase());
    // Headers, not content: a newsletter that says "reply to confirm" is still list mail.
    let list_mail = raw_header("List-Id").is_some()
        || raw_header("List-Unsubscribe").is_some()
        || raw_header("Precedence").is_some_and(|p| p == "bulk" || p == "list");
    let auto_submitted = raw_header("Auto-Submitted").is_some_and(|v| v != "no");
    Some(Mail {
        message_id: msg.message_id().map(str::to_owned),
        in_reply_to: msg.in_reply_to().as_text().map(str::to_owned),
        date: msg.date().map(|d| d.to_rfc3339()),
        from: addrs(msg.from()).into_iter().next(),
        from_name: Untrusted::new(sanitize(from_name, &mut flags)),
        reply_to: addrs(msg.reply_to()).into_iter().next(),
        to: addrs(msg.to()),
        cc: addrs(msg.cc()),
        subject: Untrusted::new(subject),
        body: Untrusted::new(body),
        flags,
        html_only,
        invite,
        list_mail,
        auto_submitted,
    })
}

/// Drop invisible characters and count each class in `flags`.
pub fn sanitize(text: &str, flags: &mut Flags) -> String {
    text.chars()
        .filter(|&c| match c {
            '\u{E0000}'..='\u{E007F}' => {
                flags.tag_chars += 1;
                false
            }
            '\u{200B}'..='\u{200D}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}' => {
                flags.zero_width += 1;
                false
            }
            '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => {
                flags.bidi += 1;
                false
            }
            _ => true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_and_counts_each_class() {
        let mut f = Flags::default();
        let tagged: String = "hi".chars().map(|c| char::from_u32(0xE0000 + c as u32).unwrap()).collect();
        let out = sanitize(&format!("a\u{200B}b{tagged}c\u{202E}d"), &mut f);
        assert_eq!(out, "abcd");
        assert_eq!(f, Flags { tag_chars: 2, zero_width: 1, bidi: 1, hidden_html: 0 });
        let mut f = Flags::default();
        assert_eq!(sanitize("a\u{2061}\u{2064}b\u{061C}c", &mut f), "abc");
        assert_eq!((f.zero_width, f.bidi), (2, 1), "invisible operators and the Arabic letter mark");
    }

    #[test]
    fn parse_keeps_the_senders_offset_and_lowercases_addresses() {
        let raw = b"From: Sam <Sam@Northwind.test>\r\nTo: owner@halcyon.test\r\nDate: Sun, 29 Nov 2026 16:40:00 -0800\r\nSubject: hi\r\nMessage-ID: <x@y>\r\n\r\nbody\r\n";
        let m = parse(raw).unwrap();
        assert_eq!(m.from.as_deref(), Some("sam@northwind.test"));
        assert_eq!(m.date.as_deref(), Some("2026-11-29T16:40:00-08:00"));
        assert_eq!(m.to, ["owner@halcyon.test"]);
        assert_eq!(m.message_id.as_deref(), Some("x@y"));
        assert!(!m.list_mail && !m.auto_submitted);
    }

    #[test]
    fn list_and_auto_submitted_headers_are_seen() {
        let m = parse(b"From: a@b.test\r\nList-Unsubscribe: <mailto:u@b.test>\r\nAuto-Submitted: auto-generated\r\n\r\nx\r\n").unwrap();
        assert!(m.list_mail && m.auto_submitted);
    }
}
