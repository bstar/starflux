//! Hearing about a shutdown before it happens. logind announces a shutdown or
//! reboot to everyone holding a delay lock and waits, up to its
//! InhibitDelayMaxSec, until they let go; the owner records which agents were
//! running in the meantime, while they still are.
use super::*;
use gio::prelude::*;
use std::{cell::RefCell, rc::Rc};

/// How long a save may hold up a shutdown. logind's own limit (five seconds
/// unless configured otherwise) is the real bound.
const SAVE: Duration = Duration::from_secs(3);

/// One agent that was running when the shutdown was announced.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct Saved {
    pub version: u8,
    /// The boot it was running in. A record from the current boot describes a
    /// shutdown that was announced and then canceled.
    pub boot: String,
    pub at: u64,
    pub source_epoch: String,
    pub agent: String,
    pub pid: u32,
    pub start_ticks: u64,
    /// The command it gave for resuming it, if it gave one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume: Option<crate::program_resume::Command>,
}

/// Start listening. Each announcement arrives as a sender the owner answers
/// once it has saved; the lock is released on that answer or after [`SAVE`].
/// Without a system bus (containers, tests) nothing is ever announced.
pub fn watch() -> crossbeam_channel::Receiver<crossbeam_channel::Sender<()>> {
    let (notices, announced) = crossbeam_channel::bounded(1);
    let _ = std::thread::Builder::new()
        .name("shutdown-watch".into())
        .spawn(move || {
            if let Err(error) = listen(notices) {
                tracing::info!("Shutdown announcements unavailable: {error:#}");
            }
        });
    announced
}

fn listen(notices: crossbeam_channel::Sender<crossbeam_channel::Sender<()>>) -> Result<()> {
    let context = gio::glib::MainContext::new();
    context
        .with_thread_default(|| -> Result<()> {
            let bus = gio::bus_get_sync(gio::BusType::System, None::<&gio::Cancellable>)?;
            let lock = Rc::new(RefCell::new(Some(inhibit(&bus)?)));
            let _subscription = bus.subscribe_to_signal(
                Some("org.freedesktop.login1"),
                Some("org.freedesktop.login1.Manager"),
                Some("PrepareForShutdown"),
                Some("/org/freedesktop/login1"),
                None,
                gio::DBusSignalFlags::NONE,
                {
                    let bus = bus.clone();
                    let lock = lock.clone();
                    move |signal| {
                        let Some((starting,)) = signal.parameters.get::<(bool,)>() else {
                            return;
                        };
                        if starting {
                            let (done, saved) = crossbeam_channel::bounded(1);
                            if notices.send_timeout(done, SAVE).is_ok() {
                                let _ = saved.recv_timeout(SAVE);
                            }
                            lock.borrow_mut().take();
                        } else if lock.borrow().is_none() {
                            // The shutdown was canceled: be ready for the next.
                            *lock.borrow_mut() = inhibit(&bus).ok();
                        }
                    }
                },
            );
            loop {
                context.iteration(true);
            }
        })
        .map_err(|_| anyhow::anyhow!("Shutdown watch context is in use"))?
}

/// A delay lock: logind waits for it to close before shutting down.
fn inhibit(bus: &gio::DBusConnection) -> Result<OwnedFd> {
    let (_, fds) = bus.call_with_unix_fd_list_sync(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
        "Inhibit",
        Some(&("shutdown", "STAR/FLUX", "Saving running agents", "delay").to_variant()),
        Some(gio::glib::VariantTy::new("(h)")?),
        gio::DBusCallFlags::NONE,
        5000,
        None::<&gio::UnixFDList>,
        None::<&gio::Cancellable>,
    )?;
    Ok(fds.context("logind returned no lock")?.get(0)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_agents_round_trip_without_an_absent_command() {
        let saved = Saved {
            version: 1,
            boot: "b".into(),
            at: 1,
            source_epoch: "e".into(),
            agent: "pi".into(),
            pid: 2,
            start_ticks: 3,
            resume: None,
        };
        let text = serde_json::to_string(&saved).unwrap();
        assert!(!text.contains("resume"));
        assert_eq!(serde_json::from_str::<Saved>(&text).unwrap(), saved);
    }
}
