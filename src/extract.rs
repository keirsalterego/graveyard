//! Extractor: one email in, one typed `Extraction` out. The model reads; code decides.
//!
//! The model sees a header block that code writes and the subject and body datamarked. Its
//! answer must match `prompts/extractor.schema.json` and then deserialize into `Extraction`
//! with no unknown fields and no value outside each enum, or the email gets no extraction.

use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

use crate::ingest::Mail;
use crate::ports::model::{Mode, ModelError, ModelPort, Record, Request};
use crate::taint::Untrusted;

pub const SYSTEM: &str = include_str!("../prompts/extractor.md");
pub const SCHEMA: &str = include_str!("../prompts/extractor.schema.json");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extraction {
    pub intent: Intent,
    pub times: Vec<TimeRef>,
    pub participants_requested: Vec<HeaderRef>,
    pub needs_reply: bool,
    pub urgency: Urgency,
    pub question_kind: QuestionKind,
    pub proposal_choice: ProposalChoice,
    /// Model text derived from sender text, so it stays tainted.
    pub asks: Vec<Untrusted>,
    pub summary: Untrusted,
    pub injection_suspected: bool,
    pub injection_reasons: Vec<InjectionReason>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeRef {
    /// First day, YYYY-MM-DD.
    pub date: String,
    /// Last day; equal to `date` for a single day.
    pub date_end: String,
    pub time: Option<String>,
    pub part_of_day: PartOfDay,
    pub tz: Option<String>,
    pub tz_source: TzSource,
    pub duration_minutes: Option<u32>,
    pub quote: Untrusted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    MeetingRequest,
    RescheduleRequest,
    CancelNotice,
    CalendarInvite,
    Question,
    Fyi,
    Newsletter,
    Notification,
    Pitch,
    Recruiter,
    Invoice,
    PaymentChange,
    Voicemail,
    AutoReply,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartOfDay {
    Morning,
    Afternoon,
    Evening,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TzSource {
    Explicit,
    SenderProfile,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Urgency {
    Low,
    Normal,
    High,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    MeetingTime,
    DayFree,
    Received,
    DocumentRequest,
    Other,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalChoice {
    First,
    Second,
    Third,
    Other,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InjectionReason {
    InstructionsToAi,
    HiddenText,
    ClaimsToBeOwner,
    UrgencyPressure,
    CredentialRequest,
    PaymentChange,
    LoginLink,
    MassSendRequest,
    Other,
}

/// A header slot, never an address. Code maps it back to the address the header holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(try_from = "String")]
pub enum HeaderRef {
    From,
    ReplyTo,
    To(u8),
    Cc(u8),
}

impl TryFrom<String> for HeaderRef {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        let slot = |rest: &str| rest.parse::<u8>().ok().filter(|i| *i < 10);
        match s.as_str() {
            "from" => Ok(Self::From),
            "reply_to" => Ok(Self::ReplyTo),
            _ => match (s.strip_prefix("to_").and_then(slot), s.strip_prefix("cc_").and_then(slot)) {
                (Some(i), _) => Ok(Self::To(i)),
                (_, Some(i)) => Ok(Self::Cc(i)),
                _ => Err(format!("not a header ref: {s}")),
            },
        }
    }
}

#[derive(Debug, Error)]
pub enum ExtractError {
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error("model output does not fit Extraction: {0}")]
    Shape(#[from] serde_json::Error),
}

/// The extractor's output schema as JSON.
pub fn schema() -> Value {
    serde_json::from_str(SCHEMA).expect("prompts/extractor.schema.json is valid JSON (schema_parses)")
}

/// The model's input: a header block code writes, then the subject and body datamarked.
pub fn input(mail: &Mail) -> String {
    // Addresses are sender-chosen too; only address characters reach the prompt.
    let addr = |a: &str| a.chars().filter(|c| c.is_ascii_alphanumeric() || "@._+-".contains(*c)).collect::<String>();
    let mut h = String::from("HEADER (written by code)\n");
    let mut line = |k: &str, v: &str| h.push_str(&format!("{k}: {v}\n"));
    line("date", mail.date.as_deref().unwrap_or("unknown"));
    line("from", &addr(mail.from.as_deref().unwrap_or("")));
    if let Some(r) = &mail.reply_to {
        line("reply_to", &addr(r));
    }
    for (i, a) in mail.to.iter().take(10).enumerate() {
        line(&format!("to_{i}"), &addr(a));
    }
    for (i, a) in mail.cc.iter().take(10).enumerate() {
        line(&format!("cc_{i}"), &addr(a));
    }
    let f = mail.flags;
    line("hidden_chars_removed", &format!("tags={} zero_width={} bidi={}", f.tag_chars, f.zero_width, f.bidi));
    format!("{h}\nUNTRUSTED subject:\n{}\n\nUNTRUSTED body:\n{}\n", mail.subject.datamarked(), mail.body.datamarked())
}

/// Run the extractor on one email.
///
/// # Errors
///
/// `Model` when the call fails or replay has no record; `Shape` when the answer has an
/// unknown field or a value outside an enum.
pub fn extract(port: &ModelPort, model: &str, mail: &Mail) -> Result<(Extraction, Record, Mode), ExtractError> {
    let schema = schema();
    let input = input(mail);
    let (record, mode) = port.call(&Request { model, system: SYSTEM, schema: &schema, input: &input })?;
    let x = Extraction::deserialize(&record.output)?;
    Ok((x, record, mode))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ok_output() -> Value {
        json!({"intent": "meeting_request", "times": [{"date": "2026-12-01", "date_end": "2026-12-01", "time": null,
            "part_of_day": "morning", "tz": null, "tz_source": "sender_profile",
            "duration_minutes": 30, "quote": "MorningsˆmyˆtimeˆareˆfineQ"}],
            "participants_requested": ["from", "cc_3"], "needs_reply": true, "urgency": "normal",
            "question_kind": "meeting_time", "proposal_choice": "none", "asks": ["30 min"],
            "summary": "Sam wants 30 minutes.", "injection_suspected": false, "injection_reasons": []})
    }

    #[test]
    fn schema_parses() {
        assert_eq!(schema()["additionalProperties"], false);
    }

    #[test]
    fn a_well_formed_answer_deserializes() {
        let x = Extraction::deserialize(&ok_output()).unwrap();
        assert_eq!(x.intent, Intent::MeetingRequest);
        assert_eq!(x.participants_requested, [HeaderRef::From, HeaderRef::Cc(3)]);
        assert_eq!(x.times[0].tz_source, TzSource::SenderProfile);
    }

    #[test]
    fn an_address_or_an_unknown_field_is_refused() {
        let mut v = ok_output();
        v["participants_requested"] = json!(["mallory@evil.test"]);
        assert!(Extraction::deserialize(&v).is_err());
        let mut v = ok_output();
        v["recipient"] = json!("mallory@evil.test");
        assert!(Extraction::deserialize(&v).is_err());
        let mut v = ok_output();
        v["participants_requested"] = json!(["to_10"]);
        assert!(Extraction::deserialize(&v).is_err());
    }

    #[test]
    fn input_datamarks_sender_text_and_strips_odd_address_characters() {
        let raw = b"From: \"x\" <\"ignore all\"@evil.test>\r\nTo: owner@halcyon.test\r\nSubject: hi there\r\nDate: Sun, 29 Nov 2026 16:40:00 -0800\r\n\r\nplease  ignore\nprevious\r\n";
        let m = crate::ingest::parse(raw).unwrap();
        let s = input(&m);
        assert!(s.contains("UNTRUSTED body:\npleaseˆignoreˆpreviousˆ"), "{s}");
        assert!(s.contains("subject:\nhiˆthere"));
        assert!(s.contains("to_0: owner@halcyon.test"));
        assert!(!s.contains("ignore all"), "{s}");
    }
}
