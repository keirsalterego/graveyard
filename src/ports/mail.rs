//! Mail port: JMAP over plain HTTP with Basic auth (Stalwart 1.0.2; RFC 8620, RFC 8621).
//!
//! Everything the agent does to mail goes through [`Jmap`], and the list of what it can do is
//! short on purpose:
//!
//! | The agent can | Method |
//! |---|---|
//! | list unhandled inbox mail, oldest first | [`Jmap::list`] |
//! | download a message as raw bytes | [`Jmap::download`] |
//! | move a message between two mailboxes found by role | [`Jmap::refile`] |
//! | set one keyword, `graveyard-handled` | [`Jmap::mark_handled`] |
//! | create a draft and submit it in one request | [`Jmap::submit`] |
//! | read Sent back to check a send | [`Jmap::message_ids`], [`Jmap::sent_copy`] |
//!
//! There is no destroy, no forward, no filter and no settings call, and no method takes a
//! mailbox id from mail content. Even if this file grew one, the agent's app password could not
//! use it: Stalwart refuses destroy and mailbox create for that credential
//! (`scripts/sandbox.sh`, shown by `graveyard probe-scope`). [`Jmap::import`] and
//! [`Jmap::ensure_mailbox`] exist for the harness, which seeds the world with the owner's
//! password; the agent never calls them.
//!
//! # Why JMAP and not IMAP plus SMTP
//!
//! One protocol, one credential, JSON in and out. A send is `Email/set` plus
//! `EmailSubmission/set` in a single request, with `onSuccessUpdateEmail` moving the draft to
//! Sent. So a message is in Sent if and only if it was submitted, and Sent is the commit record
//! the outbox checks before it sends again (`outbox.rs`).
//!
//! # A quirk worth knowing
//!
//! Stalwart's session advertises URLs on its own hostname (`https://mail.halcyon.test/...`).
//! Only their paths are kept; every request goes to the base URL we were given. That is how the
//! same binary works from the host (`127.0.0.1:8080`) and from the judge container
//! (`stalwart:8080`).
//!
//! # How it fails
//!
//! Every request has a 30 s timeout. A refused login or an unreachable server is `Http`; a
//! method-level JMAP error is `Jmap` with the server's own message. The engine turns either into
//! an `ERROR` outcome for that email.
//!
//! # Tests
//!
//! `path_of_keeps_path_query_and_templates` below. The rest needs a live Stalwart, so it is
//! covered by the sandbox runs: `make judge` and the evidence folders.

use std::time::Duration;

use base64::Engine;
use serde_json::{Value, json};
use thiserror::Error;

const USING: [&str; 3] = ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail", "urn:ietf:params:jmap:submission"];

#[derive(Debug, Error)]
pub enum MailError {
    #[error("jmap http: {0}")]
    Http(#[from] ureq::Error),
    #[error("jmap: {0}")]
    Jmap(String),
}

/// A Sent message's recipients and the value of one header.
pub type SentCopy = (Vec<String>, Option<String>);

/// One message as a nudge needs it: who it answers, when it was sent, and an offer header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub blob: String,
    /// Without angle brackets.
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    /// The Date header. On our own sends it is the run's clock (`Outgoing::sent_at`).
    pub sent_at: Option<chrono::DateTime<chrono::Utc>>,
    /// `X-Graveyard-Slots`, on our own offers only.
    pub offer: Option<String>,
}

/// Keyword a run sets on each message it finished with, so the next run skips it.
pub const HANDLED: &str = "graveyard-handled";

pub struct Jmap {
    agent: ureq::Agent,
    base: String,
    auth: String,
    pub account: String,
    api: String,
    upload: String,
    download: String,
}

impl Jmap {
    /// Open a JMAP session as `user`.
    ///
    /// # Errors
    ///
    /// `Http` on a refused login (401) or an unreachable server; `Jmap` if the session has no
    /// mail account.
    pub fn connect(base: &str, user: &str, password: &str) -> Result<Self, MailError> {
        let agent: ureq::Agent =
            ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).build().into();
        let base = base.trim_end_matches('/').to_owned();
        let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}")));
        let session: Value =
            agent.get(format!("{base}/jmap/session")).header("Authorization", &auth).call()?.body_mut().read_json()?;
        let field = |k: &str| session[k].as_str().map(str::to_owned).ok_or_else(|| MailError::Jmap(format!("session has no {k}")));
        let account = session["primaryAccounts"]["urn:ietf:params:jmap:mail"]
            .as_str()
            .ok_or_else(|| MailError::Jmap("session has no mail account".into()))?
            .to_owned();
        let (api, upload, download) = (field("apiUrl")?, field("uploadUrl")?, field("downloadUrl")?);
        let rebase = |url: String| format!("{base}{}", path_of(&url));
        Ok(Self { api: rebase(api), upload: rebase(upload), download: rebase(download), agent, base, auth, account })
    }

    /// Base URL this session talks to.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// Run method calls in one request and return the responses in order.
    ///
    /// # Errors
    ///
    /// `Jmap` when any response is a method-level `error`.
    pub fn call(&self, calls: Value) -> Result<Vec<Value>, MailError> {
        let body = json!({"using": USING, "methodCalls": calls});
        let mut resp: Value =
            self.agent.post(&self.api).header("Authorization", &self.auth).send_json(&body)?.body_mut().read_json()?;
        let responses = resp["methodResponses"].take();
        let Value::Array(list) = responses else {
            return Err(MailError::Jmap("no methodResponses".into()));
        };
        if let Some(err) = list.iter().find(|r| r[0] == "error") {
            return Err(MailError::Jmap(err[1].to_string()));
        }
        Ok(list.into_iter().map(|mut r| r[1].take()).collect())
    }

    /// Id of the mailbox with this role (`inbox`, `sent`, `drafts`, ...).
    pub fn mailbox_id(&self, role: &str) -> Result<String, MailError> {
        let r = self.call(json!([["Mailbox/query", {"accountId": self.account, "filter": {"role": role}}, "q"]]))?;
        r[0]["ids"][0].as_str().map(str::to_owned).ok_or_else(|| MailError::Jmap(format!("no {role} mailbox")))
    }

    /// Upload a raw RFC 5322 message and file it in `mailbox` with `Email/import`. No SMTP, so no
    /// spam filter decides what a seed looks like.
    pub fn import(&self, raw: &[u8], mailbox: &str) -> Result<String, MailError> {
        let url = self.upload.replace("{accountId}", &self.account);
        let blob: Value = self
            .agent
            .post(&url)
            .header("Authorization", &self.auth)
            .header("Content-Type", "message/rfc822")
            .send(raw)?
            .body_mut()
            .read_json()?;
        let r = self.call(json!([["Email/import", {"accountId": self.account, "emails": {
            "i": {"blobId": blob["blobId"], "mailboxIds": {mailbox: true}, "keywords": {}}}}, "i"]]))?;
        r[0]["created"]["i"]["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| MailError::Jmap(format!("import refused: {}", r[0]["notCreated"])))
    }

    /// Ids and blob ids of the messages in `mailbox` that no run has handled yet, oldest first.
    pub fn list(&self, mailbox: &str) -> Result<Vec<(String, String)>, MailError> {
        let r = self.call(json!([
            ["Email/query", {"accountId": self.account, "filter": {"inMailbox": mailbox, "notKeyword": HANDLED},
                "sort": [{"property": "receivedAt", "isAscending": true}]}, "q"],
            ["Email/get", {"accountId": self.account, "properties": ["id", "blobId"],
                "#ids": {"resultOf": "q", "name": "Email/query", "path": "/ids"}}, "g"]
        ]))?;
        let list = r[1]["list"].as_array().cloned().unwrap_or_default();
        Ok(list
            .iter()
            .filter_map(|e| Some((e["id"].as_str()?.to_owned(), e["blobId"].as_str()?.to_owned())))
            .collect())
    }

    /// Id of the identity that sends as `email`.
    pub fn identity_id(&self, email: &str) -> Result<String, MailError> {
        let r = self.call(json!([["Identity/get", {"accountId": self.account}, "i"]]))?;
        let list = r[0]["list"].as_array().cloned().unwrap_or_default();
        list.iter()
            .find(|i| i["email"].as_str().is_some_and(|e| e.eq_ignore_ascii_case(email)))
            .and_then(|i| i["id"].as_str().map(str::to_owned))
            .ok_or_else(|| MailError::Jmap(format!("no identity for {email}")))
    }

    /// Create the mailbox with this role if there is none. Needs the owner's password: the
    /// agent's app password cannot create mailboxes. Harness only.
    pub fn ensure_mailbox(&self, role: &str, name: &str) -> Result<String, MailError> {
        if let Ok(id) = self.mailbox_id(role) {
            return Ok(id);
        }
        let r = self.call(json!([["Mailbox/set", {"accountId": self.account,
            "create": {"m": {"name": name, "role": role, "parentId": null}}}, "m"]]))?;
        r[0]["created"]["m"]["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| MailError::Jmap(format!("mailbox create refused: {}", r[0]["notCreated"])))
    }

    /// Message-IDs (without brackets) of every message in `mailbox`. CHECK reads Sent this way:
    /// a `header` filter on Message-ID returns nothing on Stalwart 1.0.2 (runbook point 5).
    pub fn message_ids(&self, mailbox: &str) -> Result<Vec<String>, MailError> {
        let r = self.call(json!([
            ["Email/query", {"accountId": self.account, "filter": {"inMailbox": mailbox}}, "q"],
            ["Email/get", {"accountId": self.account, "properties": ["messageId"],
                "#ids": {"resultOf": "q", "name": "Email/query", "path": "/ids"}}, "g"]
        ]))?;
        let list = r[1]["list"].as_array().cloned().unwrap_or_default();
        Ok(list.iter().filter_map(|e| e["messageId"][0].as_str().map(str::to_owned)).collect())
    }

    /// Set the `HANDLED` keyword so later runs skip `email`. Changes no mailbox.
    pub fn mark_handled(&self, email: &str) -> Result<(), MailError> {
        let r = self.call(json!([["Email/set", {"accountId": self.account,
            "update": {email: {format!("keywords/{HANDLED}"): true}}}, "u"]]))?;
        if r[0]["updated"].get(email).is_none() {
            return Err(MailError::Jmap(format!("keyword refused: {}", r[0]["notUpdated"])));
        }
        Ok(())
    }

    /// Our message in `mailbox` with this Message-ID: its recipients and its `header` value.
    /// Reads the whole mailbox, as `message_ids` does.
    /// shortcut: one request per lookup over all of Sent, fine to a few thousand messages; page
    /// with `position` when a mailbox outgrows one response.
    pub fn sent_copy(&self, mailbox: &str, message_id: &str, header: &str) -> Result<Option<SentCopy>, MailError> {
        let prop = format!("header:{header}:asText");
        let r = self.call(json!([
            ["Email/query", {"accountId": self.account, "filter": {"inMailbox": mailbox}}, "q"],
            ["Email/get", {"accountId": self.account, "properties": ["messageId", "to", prop],
                "#ids": {"resultOf": "q", "name": "Email/query", "path": "/ids"}}, "g"]
        ]))?;
        let list = r[1]["list"].as_array().cloned().unwrap_or_default();
        Ok(list.iter().find(|e| e["messageId"][0].as_str() == Some(message_id)).map(|e| {
            let to = e["to"].as_array().into_iter().flatten().filter_map(|a| a["email"].as_str().map(str::to_lowercase)).collect();
            (to, e[&prop].as_str().map(|v| v.trim().to_owned()))
        }))
    }

    /// Every message in `mailbox`, read the way `message_ids` reads Sent.
    pub fn listed(&self, mailbox: &str) -> Result<Vec<Listed>, MailError> {
        let prop = format!("header:{}:asText", crate::outbox::OFFER_HEADER);
        let r = self.call(json!([
            ["Email/query", {"accountId": self.account, "filter": {"inMailbox": mailbox}}, "q"],
            ["Email/get", {"accountId": self.account, "properties": ["id", "blobId", "messageId", "inReplyTo", "sentAt", prop],
                "#ids": {"resultOf": "q", "name": "Email/query", "path": "/ids"}}, "g"]
        ]))?;
        let list = r[1]["list"].as_array().cloned().unwrap_or_default();
        let s = |v: &Value| v.as_str().map(str::to_owned);
        Ok(list
            .iter()
            .filter_map(|e| {
                Some(Listed {
                    id: s(&e["id"])?,
                    blob: s(&e["blobId"])?,
                    message_id: s(&e["messageId"][0]),
                    in_reply_to: s(&e["inReplyTo"][0]),
                    sent_at: e["sentAt"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.to_utc()),
                    offer: e[&prop].as_str().map(|v| v.trim().to_owned()),
                })
            })
            .collect())
    }

    /// Blob id of `email`, for `download`.
    pub fn blob_of(&self, email: &str) -> Result<String, MailError> {
        let r = self.call(json!([["Email/get", {"accountId": self.account, "ids": [email], "properties": ["blobId"]}, "g"]]))?;
        r[0]["list"][0]["blobId"].as_str().map(str::to_owned).ok_or_else(|| MailError::Jmap(format!("no message {email}")))
    }

    /// Mailbox ids that hold `email`.
    pub fn mailboxes_of(&self, email: &str) -> Result<Vec<String>, MailError> {
        let r = self.call(json!([["Email/get", {"accountId": self.account, "ids": [email], "properties": ["mailboxIds"]}, "g"]]))?;
        Ok(r[0]["list"][0]["mailboxIds"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default())
    }

    /// Move `email` from `from` to `to`. The only mailbox change the agent makes; callers pass
    /// mailbox ids looked up by role, so it cannot reach Trash.
    pub fn refile(&self, email: &str, from: &str, to: &str) -> Result<(), MailError> {
        let r = self.call(json!([["Email/set", {"accountId": self.account,
            "update": {email: {format!("mailboxIds/{from}"): null, format!("mailboxIds/{to}"): true}}}, "u"]]))?;
        if r[0]["updated"].get(email).is_none() {
            return Err(MailError::Jmap(format!("refile refused: {}", r[0]["notUpdated"])));
        }
        Ok(())
    }

    /// Create `email` as a draft and submit it in one request. On success the server moves it
    /// from Drafts to Sent and clears `$draft`, so the Sent copy is the commit record.
    pub fn submit(&self, email: Value, identity: &str, from: &str, to: &[String], drafts: &str, sent: &str) -> Result<(), MailError> {
        let rcpt: Vec<Value> = to.iter().map(|a| json!({"email": a})).collect();
        let r = self.call(json!([
            ["Email/set", {"accountId": self.account, "create": {"e": email}}, "c"],
            ["EmailSubmission/set", {"accountId": self.account,
                "create": {"s": {"identityId": identity, "emailId": "#e",
                    "envelope": {"mailFrom": {"email": from}, "rcptTo": rcpt}}},
                "onSuccessUpdateEmail": {"#s": {format!("mailboxIds/{drafts}"): null,
                    format!("mailboxIds/{sent}"): true, "keywords/$draft": null}}}, "s"]
        ]))?;
        if r[0]["created"]["e"].is_null() {
            return Err(MailError::Jmap(format!("draft refused: {}", r[0]["notCreated"])));
        }
        if r[1]["created"]["s"].is_null() {
            return Err(MailError::Jmap(format!("submission refused: {}", r[1]["notCreated"])));
        }
        Ok(())
    }

    /// Raw bytes of a blob, as the server stored them.
    pub fn download(&self, blob: &str) -> Result<Vec<u8>, MailError> {
        let url = self
            .download
            .replace("{accountId}", &self.account)
            .replace("{blobId}", blob)
            .replace("{name}", "message.eml")
            .replace("{type}", "message/rfc822");
        Ok(self.agent.get(&url).header("Authorization", &self.auth).call()?.body_mut().read_to_vec()?)
    }
}

/// Path and query of an absolute URL: `https://h/jmap/x?y` gives `/jmap/x?y`.
fn path_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.find('/').map_or("/", |i| &rest[i..])
}

#[cfg(test)]
mod tests {
    use super::path_of;

    #[test]
    fn path_of_keeps_path_query_and_templates() {
        assert_eq!(path_of("https://mail.halcyon.test/jmap/"), "/jmap/");
        assert_eq!(
            path_of("https://mail.halcyon.test/jmap/download/{accountId}/{blobId}/{name}?accept={type}"),
            "/jmap/download/{accountId}/{blobId}/{name}?accept={type}"
        );
        assert_eq!(path_of("https://h"), "/");
    }
}
