//! Compact companion for the plan picker. A stale native view never holds
//! browser authority. It only asks the local service to match a displayed code.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub(crate) struct Monitor {
    pub clipboard: bool,
    pub pairing: Option<String>,
    pub status: BTreeMap<Id, String>,
    last: Option<Instant>,
    cursor: String,
}
impl Monitor {
    /// A code is the entire paste. Do not search a document or command for digits.
    pub fn pasted_code(text: &str) -> Option<String> {
        if text.len() > 64 {
            return None;
        }
        let text = text.trim();
        let code = match text.as_bytes() {
            [_, _, _, _, b' ' | b'-', _, _, _, _] if text.is_ascii() => {
                format!("{}{}", &text[..4], &text[5..])
            }
            _ if text.len() == 8 => text.to_owned(),
            _ => return None,
        };
        code.bytes().all(|b| b.is_ascii_digit()).then_some(code)
    }

    pub fn clipboard_code(&self) -> Option<String> {
        if !self.clipboard {
            return None;
        }
        Self::pasted_code(&crate::clipboard_image::read_text(64)?)
    }

    pub fn poll(&mut self, c: &Config) {
        if self
            .last
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.last = Some(Instant::now());
        if self.reload(c).is_err() {
            self.status.clear();
            self.cursor.clear();
        }
    }
    fn reload(&mut self, c: &Config) -> Result<()> {
        let f = Folder::new(c)?;
        let stamp = model::cursor(&f, c)?;
        if stamp == self.cursor {
            return Ok(());
        }
        let Some(_guard) = crate::project_sync::Transaction::try_acquire(
            project_state::data_root()?.join(format!("{}.model.lock", c.workspace)),
        )?
        else {
            return Ok(());
        };
        let state = if folders::has_saved_model(c) {
            ProjectState::load(c)?
        } else {
            ProjectState::default()
        };
        let queue = Plan::load(c)?;
        let ranks = queue.ranks(&state)?;
        let events = history::read(&f)?;
        let mut counts = BTreeMap::<Id, [usize; 5]>::new();
        for t in &queue.tasks {
            let Some(link) = &t.plan else { continue };
            let n = counts.entry(link.id).or_default();
            n[0] += 1;
            if t.stage == plan::Stage::Done {
                n[1] += 1;
                continue;
            }
            if ranks[&t.id].status == plan::Status::Review {
                n[4] += 1;
                continue;
            }
            for a in t.live(&state) {
                let phase = bridge::channel(&f, &history::run_id(&a.epoch))?.map(|c| c.phase);
                if matches!(
                    phase.as_deref(),
                    Some("question" | "approval" | "native_input")
                ) || matches!(a.report, Some((plan::Progress::Blocked, _)))
                {
                    n[3] += 1
                } else if phase.as_deref() != Some("ended") {
                    n[2] += 1
                }
            }
        }
        let mut status = BTreeMap::new();
        for (id, [total, done, open, input, review]) in counts {
            status.insert(id,format!("{done}/{total} done  ·  {open} assigned  ·  {input} need input  ·  {review} for review"));
        }
        let mut latest = BTreeMap::new();
        for ev in &events {
            latest.insert(ev.plan, ev);
        }
        for (id, ev) in latest {
            let line = status.entry(id).or_default();
            if !line.is_empty() {
                line.push_str("   /   ");
            }
            line.push_str(&ev.title);
            if matches!(
                ev.kind.as_str(),
                "report" | "question" | "analysis" | "message"
            ) {
                line.push_str(" · ");
                line.extend(
                    ev.note
                        .chars()
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .take(100),
                );
            }
        }
        self.status = status;
        self.cursor = stamp;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_pairing_code_is_routed_away_from_plan_import() {
        for text in ["00123456", " 0012 3456\r\n", "0012-3456"] {
            assert_eq!(Monitor::pasted_code(text).as_deref(), Some("00123456"));
        }
        for text in [
            "",
            "1234567",
            "000123456",
            "1234\n5678",
            "abc12345",
            "starflux plans pair 12345678",
            "12345678\n# Plan",
            "１23456",
            "00-12-34-56",
        ] {
            assert!(Monitor::pasted_code(text).is_none());
        }
        assert!(Monitor::pasted_code(&format!("{}12345678", " ".repeat(64))).is_none());
    }
}
