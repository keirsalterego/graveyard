//! Mail port: JMAP over plain HTTP with Basic auth (Stalwart 1.0.2; RFC 8620, RFC 8621).
//!
//! Stalwart's session advertises URLs on its own hostname (`https://mail.halcyon.test/...`).
//! Only their paths are kept; every request goes to the base URL we were given.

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

    /// Ids and blob ids of every message in `mailbox`, oldest first.
    pub fn list(&self, mailbox: &str) -> Result<Vec<(String, String)>, MailError> {
        let r = self.call(json!([
            ["Email/query", {"accountId": self.account, "filter": {"inMailbox": mailbox},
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
