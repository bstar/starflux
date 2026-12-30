//! HTML is a presentation adapter. It gets a bounded snapshot and returns
//! pixels and button bounds. The controller owns keyboard routing, state,
//! stale-click rejection, and every operation that writes or starts a chat.
use super::view::View;
use crate::appearance::Appearance;
use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Receiver, Sender, bounded};
use serde::Deserialize;
use starcore::{
    native_surface::{HitRegion, PixelRect, Surface},
    ratatui::{buffer::Buffer, layout},
    terminal_graphics::{Component, Rect, Scene, Viewport, assets, protocol::ImageScale},
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::Stdio,
};

const HTML: &str = include_str!("../../design/plan.html");
const HELPER: &str = include_str!("../../scripts/plan_renderer.py");

#[derive(Deserialize)]
struct Frame {
    png: String,
    hits: Vec<(String, u16, u16, u16, u16)>,
}

struct Worker {
    request: Sender<(u64, Vec<u8>)>,
    output: Receiver<Result<(u64, Frame)>>,
}

fn run(
    browser: PathBuf,
    rx: Receiver<(u64, Vec<u8>)>,
    tx: &Sender<Result<(u64, Frame)>>,
) -> Result<()> {
    let mut child = crate::host_env::command("python3")
        .args(["-IB", "-c", HELPER])
        .arg(browser)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = (|| -> Result<()> {
        let mut input = child.stdin.take().context("Missing renderer input")?;
        let mut output = BufReader::new(child.stdout.take().context("Missing renderer output")?);
        serde_json::to_writer(&mut input, HTML)?;
        input.write_all(b"\n")?;
        while let Ok((token, bytes)) = rx.recv() {
            input.write_all(&bytes)?;
            input.write_all(b"\n")?;
            let mut response = Vec::new();
            output
                .by_ref()
                .take(12_100_000)
                .read_until(b'\n', &mut response)?;
            ensure!(response.last() == Some(&b'\n'), "Plan renderer closed");
            let frame: Frame = serde_json::from_slice(&response)?;
            assets::validate_png(&frame.png)?;
            ensure!(frame.hits.len() <= 256, "Too many dashboard controls");
            if tx.send(Ok((token, frame))).is_err() {
                break;
            }
            crate::native_view::notify_output();
        }
        Ok(())
    })();
    // Closing stdin also closes the browser pipe and releases its profile.
    let _ = child.wait();
    result
}

impl Worker {
    fn start(path: PathBuf) -> Result<Self> {
        let (request, rx) = bounded(1);
        let (tx, output) = bounded(1);
        std::thread::Builder::new()
            .name("plan-renderer".into())
            .spawn(move || {
                if let Err(e) = run(path, rx, &tx) {
                    let _ = tx.send(Err(e));
                    crate::native_view::notify_output();
                }
            })?;
        Ok(Self { request, output })
    }
}

#[derive(Default)]
pub struct Renderer {
    worker: Option<Worker>,
    pending: Option<u64>,
    frame: Option<(u64, Frame)>,
    failure: Option<String>,
    pub presented: Option<u64>,
}

impl Renderer {
    pub fn status(&self) -> &str {
        if let Some(error) = &self.failure {
            error.as_str()
        } else if self.pending.is_some() {
            "rendering"
        } else if self.presented.is_some() {
            "html"
        } else {
            "native"
        }
    }

    pub fn scene(
        &mut self,
        v: &View,
        viewport: Viewport,
        theme: &Appearance,
        hits: &mut Vec<HitRegion>,
    ) -> Option<Scene> {
        if self.failure.is_some() {
            return None;
        }
        let result = self.try_scene(v, viewport, theme, hits);
        match result {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(error=%e,"Using native dashboard");
                *self = Self {
                    failure: Some(e.to_string()),
                    ..Self::default()
                };
                None
            }
        }
    }

    fn try_scene(
        &mut self,
        v: &View,
        viewport: Viewport,
        theme: &Appearance,
        hits: &mut Vec<HitRegion>,
    ) -> Result<Option<Scene>> {
        let (width, height) = (viewport.width, viewport.height);
        if self.worker.is_none() {
            let Some(path) = option_env!("STARFLUX_PLAN_CHROMIUM")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("STARFLUX_PLAN_CHROMIUM").map(PathBuf::from))
                .or_else(|| {
                    // Local development on Playtronics follows the system
                    // profile, independent of the open project's PATH.
                    let installed = PathBuf::from("/run/current-system/sw/bin/chromium");
                    installed.is_file().then_some(installed)
                })
            else {
                return Ok(None);
            };
            ensure!(
                path.is_absolute() && path.is_file(),
                "Plan renderer missing"
            );
            self.worker = Some(Worker::start(path)?);
        }
        let worker = self.worker.as_ref().unwrap();
        let mut bytes = format!(r#"{{"width":{width},"height":{height},"view":"#).into_bytes();
        serde_json::to_writer(&mut bytes, &(v, theme))?;
        bytes.push(b'}');
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        let token = hasher.finish();
        if self.pending.is_some() {
            match worker.output.try_recv() {
                Ok(reply) => {
                    let (id, frame) = reply?;
                    self.pending = None;
                    if id == token {
                        self.frame = Some((id, frame));
                    }
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {}
                Err(_) => anyhow::bail!("Plan renderer stopped"),
            }
        }
        if self.pending.is_none() && self.frame.as_ref().is_none_or(|(id, _)| *id != token) {
            worker
                .request
                .try_send((token, bytes))
                .context("Cannot render dashboard")?;
            self.pending = Some(token);
        }
        let Some((id, frame)) = &self.frame else {
            return Ok(None);
        };
        let full = Rect {
            x: 0,
            y: 0,
            width: viewport.columns,
            height: viewport.rows,
        };
        let mut scene = Scene::from_buffer(
            &Buffer::empty(layout::Rect::new(0, 0, viewport.columns, viewport.rows)),
            viewport,
            0,
        );
        scene.spans.clear();
        scene.background = theme.bg.clone();
        scene.components.push(Component::Image {
            rect: full,
            id: format!("plan-{id:x}"),
            png: Some(frame.png.clone()),
            scale: ImageScale::One,
            zoom: 100,
        });
        let mut surface = Surface::new(width as u16, height as u16, "transparent".into());
        self.presented = (*id == token).then_some(*id);
        surface.hits.push(HitRegion {
            rect: PixelRect::new(0, 0, width as u16, height as u16),
            action: "plan:noop".into(),
        });
        // No controls from an old frame may target a changed row or button.
        if *id == token {
            for (action, x, y, w, h) in &frame.hits {
                ensure!(
                    allowed(v, action)
                        && *w > 0
                        && *h > 0
                        && u32::from(*x) + u32::from(*w) <= width
                        && u32::from(*y) + u32::from(*h) <= height,
                    "Invalid dashboard control"
                );
                surface.hits.push(HitRegion {
                    rect: PixelRect::new(*x, *y, *w, *h),
                    action: format!("plan:{action}"),
                });
            }
        }
        hits.clone_from(&surface.hits);
        scene.components.push(Component::Surface {
            rect: full,
            surface,
        });
        Ok(Some(scene))
    }
}

fn allowed(v: &View, action: &str) -> bool {
    match action {
        "back" | "close" | "pageup" | "pagedown" | "more" | "less" | "details" => true,
        _ if v.buttons.iter().chain(&v.tools).any(|b| b.action == action) => true,
        _ if v.detail.iter().any(|l| l.action.as_deref() == Some(action)) => true,
        _ => match action
            .split_once(':')
            .and_then(|(kind, n)| Some((kind, n.parse::<usize>().ok()?)))
        {
            Some(("row", i)) => (v.start..v.start + v.rows.len()).contains(&i),
            Some(("check", i)) => i
                .checked_sub(v.start)
                .and_then(|j| v.rows.get(j))
                .is_some_and(|r| r.checked.is_some()),
            Some(("filter", i)) => i < v.counts.len(),
            Some(("status", i)) => i <= super::Status::ALL.len(),
            Some(("gap", i)) => v
                .dashboard
                .as_ref()
                .is_some_and(|d| d.issues.iter().any(|(idx, _, _)| *idx == i)),
            Some(("proposal", i)) => v
                .dashboard
                .as_ref()
                .is_some_and(|d| d.ready.iter().any(|(idx, _)| *idx == i)),
            Some(("outline", i)) => v.dashboard.as_ref().is_some_and(|d| i < d.outline.len()),
            Some(("advice", i)) => v.dashboard.as_ref().is_some_and(|d| i < d.next_steps.len()),
            _ => false,
        },
    }
}
