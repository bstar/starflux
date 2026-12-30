//! Compatibility guards for already running, retired planner sessions.
use crate::project_state;
use std::fs::File;
pub fn is_space(id: &str) -> bool {
    id.len() == 32
        && id
            .strip_prefix("pf_")
            .is_some_and(|hash| hash.bytes().all(|c| c.is_ascii_hexdigit()))
}

pub fn locked(id: &str) -> bool {
    let path = project_state::data_path()
        .join("portfolio-locks")
        .join(format!("{id}.lock"));
    File::open(path).is_ok_and(|file| file.try_lock_shared().is_err())
}
