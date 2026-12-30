//! Browser requests belong to the desktop presenting the workspace.
use starcore::terminal_graphics::frontend_actions::{Error, ToClient, ToHost, web_url};
use std::{
    process::{Command, Stdio},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub struct Browser {
    local: bool,
    last_id: u64,
    workers: Vec<JoinHandle<()>>,
}

impl Browser {
    pub fn new(local: bool) -> Self {
        Self {
            local,
            last_id: 0,
            workers: Vec::new(),
        }
    }

    pub fn available(&self) -> bool {
        self.local
    }

    /// A view has a single attachment. Ignore duplicate IDs and never launch
    /// commands on behalf of a peer controller, even if it sends a request.
    pub fn receive(
        &mut self,
        request: ToClient,
        reply: impl FnOnce(ToHost) + Send + 'static,
    ) -> Option<ToHost> {
        let ToClient::OpenUrl { id, url } = request;
        if id <= self.last_id {
            return None;
        }
        self.last_id = id;
        let failure = |error| {
            Some(ToHost::Result {
                id,
                error: Some(error),
            })
        };
        if !self.available() {
            return failure(Error::Unsupported);
        }
        let Some(url) = web_url(&url) else {
            return failure(Error::InvalidUrl);
        };
        self.workers.retain(|task| !task.is_finished());
        if self.workers.len() >= 8 {
            return failure(Error::Busy);
        }
        let worker = thread::Builder::new()
            .name("open-url".into())
            .spawn(move || {
                let mut command = Command::new("xdg-open");
                command
                    .arg(url)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                launch(command, |error| reply(ToHost::Result { id, error }));
            });
        match worker {
            Ok(worker) => {
                self.workers.push(worker);
                None
            }
            Err(_) => failure(Error::LaunchFailed),
        }
    }
}

fn launch(mut command: Command, reply: impl FnOnce(Option<Error>)) {
    let Ok(mut child) = command.spawn() else {
        return reply(Some(Error::LaunchFailed));
    };
    // Some desktop openers stay alive until the browser closes. Acknowledge
    // dispatch after two seconds and keep reaping off the window thread.
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return reply((!status.success()).then_some(Error::LaunchFailed)),
            Err(_) => return reply(Some(Error::LaunchFailed)),
            Ok(None) if start.elapsed() >= Duration::from_secs(2) => {
                reply(None);
                let _ = child.wait();
                return;
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_invalid_and_replayed_requests_never_launch() {
        let request = |id, url: &str| ToClient::OpenUrl {
            id,
            url: url.into(),
        };
        let never = |_| panic!("unexpected launch");
        let mut peer = Browser::new(false);
        assert_eq!(
            peer.receive(request(1, "https://example.org/"), never),
            Some(ToHost::Result {
                id: 1,
                error: Some(Error::Unsupported)
            })
        );
        let mut local = Browser::new(true);
        assert!(local.available());
        for (index, url) in [
            "file:///tmp/file",
            "javascript:alert(0)",
            "https://example.org/\n",
            "--help",
        ]
        .into_iter()
        .enumerate()
        {
            let id = index as u64 + 1;
            assert_eq!(
                local.receive(request(id, url), never),
                Some(ToHost::Result {
                    id,
                    error: Some(Error::InvalidUrl)
                })
            );
        }
        for id in 0..=4 {
            assert_eq!(
                local.receive(request(id, "https://example.org/"), never),
                None
            );
        }
        assert!(local.workers.is_empty() && peer.workers.is_empty());
    }

    #[test]
    fn opener_exit_and_spawn_failures_are_reported() {
        for (program, expected) in [
            ("true", None),
            ("false", Some(Error::LaunchFailed)),
            ("./missing-starflux-opener", Some(Error::LaunchFailed)),
        ] {
            let mut result = None;
            launch(Command::new(program), |error| result = Some(error));
            assert_eq!(result, Some(expected));
        }
    }
}
