//! A window can move to a STAR/WM panel and back without a new app ID.
use crate::presenter::Wake;
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
};
use winit::event_loop::EventLoopProxy;

fn header(line: &str, pid: u32) -> Option<bool> {
    let event: serde_json::Value = serde_json::from_str(line.trim_start_matches('+')).ok()?;
    if event["event"] != "windows" {
        return None;
    }
    event["value"]
        .as_array()?
        .iter()
        .find(|window| window["pid"] == pid)?["header"]
        .as_bool()
}

pub(super) fn watch(proxy: EventLoopProxy<Wake>, initial: bool) {
    let path = std::env::var_os("STARWM_SOCKET")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let display = std::env::var("WAYLAND_DISPLAY").ok()?;
            if display.contains('/') {
                return None;
            }
            let runtime = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
            ["starwm", "starport"]
                .map(|prefix| runtime.join(format!("{prefix}-{display}.sock")))
                .into_iter()
                .find(|candidate| candidate.exists())
        });
    let Some(path) = path else { return };
    std::thread::spawn(move || {
        let Ok(mut stream) = UnixStream::connect(path) else {
            return;
        };
        if stream.write_all(b"events\n").is_err() {
            return;
        }
        let mut current = initial;
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            if !line.contains("\"event\":\"windows\"") {
                continue;
            }
            if let Some(next) = header(&line, std::process::id())
                && next != current
            {
                if proxy.send_event(Wake::Header(next)).is_err() {
                    break;
                }
                current = next;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoration_follows_the_right_view_between_panel_and_window() {
        let line =
            r#"{"event":"windows","value":[{"pid":42,"header":true},{"pid":55,"header":false}]}"#;
        assert_eq!(header(line, 42), Some(true));
        assert_eq!(header(line, 55), Some(false));
        assert_eq!(header(line, 1), None);
        assert_eq!(
            header(r#"{"event":"windows","value":[{"pid":42}]}"#, 42),
            None
        );
        assert_eq!(header(&line.replace("true", "false"), 42), Some(false));
    }
}
