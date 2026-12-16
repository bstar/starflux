//! Programs that tell their terminal what they are doing, with the Program
//! Status Protocol (OSC 7501): working, blocked on the user, done, failed or
//! idle. An agent that reports its state needs no screen heuristics.
//!
//! Only the root record is kept: a terminal's agent status is one state.
//! Records a program addresses with an `id` (its sub-tasks) are accepted and
//! not shown. Reports are never echoed back to the program; the only bytes
//! written in reply are the support query's answer.
use base64::Engine;
use serde::Serialize;

/// The answer to `OSC 7501 ; ? ST`, sent before the device attributes reply
/// that follows the query, so the program knows reports will be read.
pub const QUERY_REPLY: &[u8] =
    b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";
const SEQUENCE: usize = 4096;
const MSG: (usize, usize) = (2732, 2048);
const TITLE: (usize, usize) = (256, 192);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Permission,
    Question,
    Auth,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Status {
    pub state: State,
    pub kind: Option<Kind>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}
impl Status {
    /// The agent lifecycle this report means.
    pub fn lifecycle(&self) -> &'static str {
        match (self.state, self.kind) {
            (State::Working, _) => "working",
            (State::Blocked, Some(Kind::Permission)) => "waiting_for_approval",
            (State::Blocked, _) => "needs_input",
            (State::Error, _) => "failed",
            (State::Done | State::Idle, _) => "idle",
        }
    }
    /// Working and blocked end with the program or at the next shell prompt;
    /// done and error stay until replaced.
    pub fn transient(&self) -> bool {
        matches!(self.state, State::Working | State::Blocked | State::Idle)
    }
}
#[derive(Debug, Eq, PartialEq)]
pub enum Report {
    Query,
    Set(Status),
    /// `state=clear` without an id removes every record.
    Clear,
    /// Malformed, over a limit, or a sub-task record.
    Ignored,
}

fn identifier(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.+-".contains(&c))
}
/// Standard base64 of UTF-8, padding optional, without control characters.
/// `None` discards the whole report.
fn text(value: &str, (encoded, decoded): (usize, usize)) -> Option<String> {
    if value.len() > encoded {
        return None;
    }
    let bytes = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::GeneralPurposeConfig::new()
            .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent),
    )
    .decode(value)
    .ok()?;
    let text = String::from_utf8(bytes).ok()?;
    (text.len() <= decoded && !text.chars().any(char::is_control)).then_some(text)
}

/// Parse the body of `OSC 7501 ; body ST`.
pub fn parse(body: &[u8]) -> Report {
    if body.len() > SEQUENCE {
        return Report::Ignored;
    }
    let Ok(body) = std::str::from_utf8(body) else {
        return Report::Ignored;
    };
    if body.trim() == "?" {
        return Report::Query;
    }
    let mut pairs = std::collections::BTreeMap::new();
    for pair in body.split(':') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key == "id" {
            // A sub-task record, or an invalid id: neither may reach the root.
            return Report::Ignored;
        }
        if key.is_empty() || key.len() > 16 || !key.bytes().all(|c| c.is_ascii_lowercase()) {
            continue;
        }
        if !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.,+/=-".contains(&c))
        {
            if matches!(key, "title" | "msg") {
                // Text that cannot be decoded is not shown in part.
                return Report::Ignored;
            }
            continue;
        }
        pairs.insert(key, value);
    }
    let state = match pairs.get("state").copied() {
        Some("idle") => State::Idle,
        Some("working") => State::Working,
        Some("done") => State::Done,
        Some("blocked") => State::Blocked,
        Some("error") => State::Error,
        Some("clear") => return Report::Clear,
        _ => return Report::Ignored,
    };
    let kind = match (state, pairs.get("kind").copied()) {
        (State::Blocked, Some("permission")) => Some(Kind::Permission),
        (State::Blocked, Some("question")) => Some(Kind::Question),
        (State::Blocked, Some("auth")) => Some(Kind::Auth),
        _ => None,
    };
    let mut decoded = [None, None];
    for (slot, (key, limits)) in decoded.iter_mut().zip([("title", TITLE), ("msg", MSG)]) {
        if let Some(value) = pairs.get(key) {
            let Some(value) = text(value, limits) else {
                return Report::Ignored;
            };
            *slot = Some(value);
        }
    }
    let [title, msg] = decoded;
    Report::Set(Status {
        state,
        kind,
        app: pairs
            .get("app")
            .filter(|app| identifier(app, 32))
            .map(|app| (*app).to_owned()),
        title,
        msg,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn set(body: &str) -> Status {
        match parse(body.as_bytes()) {
            Report::Set(status) => status,
            other => panic!("{body}: {other:?}"),
        }
    }
    #[test]
    fn reports_carry_state_kind_app_and_text() {
        let status = set("state=blocked:kind=permission:app=terraform:msg=QXBwbHk");
        assert_eq!(status.state, State::Blocked);
        assert_eq!(status.kind, Some(Kind::Permission));
        assert_eq!(status.app.as_deref(), Some("terraform"));
        assert_eq!(status.msg.as_deref(), Some("Apply"));
        assert_eq!(status.lifecycle(), "waiting_for_approval");
        assert_eq!(set(" state = working : app = pi ").lifecycle(), "working");
        assert_eq!(
            set("state=blocked:kind=question").lifecycle(),
            "needs_input"
        );
        assert_eq!(set("state=blocked:kind=nonsense").kind, None);
        assert_eq!(set("state=working:kind=permission").kind, None);
        assert_eq!(set("state=error").lifecycle(), "failed");
        assert_eq!(set("state=done:app=pi").lifecycle(), "idle");
        // Malformed pairs are skipped; the last of a repeated key wins.
        assert_eq!(
            set("junk:state=idle:=x:state=working").state,
            State::Working
        );
        assert_eq!(set("state=working:app=has space").app, None);
    }
    #[test]
    fn queries_clears_and_bad_reports() {
        assert_eq!(parse(b"?"), Report::Query);
        assert_eq!(parse(b"state=clear"), Report::Clear);
        for body in [
            "app=pi",
            "state=sleeping",
            "state=working:id=us-east",
            "state=working:id=bad id",
            "state=clear:id=child",
            // Not base64, a control character, or over a limit.
            "state=done:msg=***",
            "state=done:msg=YQpi",
        ] {
            assert_eq!(parse(body.as_bytes()), Report::Ignored, "{body}");
        }
        let long = format!("state=done:title={}", "QUFB".repeat(65));
        assert_eq!(parse(long.as_bytes()), Report::Ignored);
        assert_eq!(parse(&vec![b'a'; 4097]), Report::Ignored);
    }
}
