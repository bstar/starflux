//! Native pointer feedback uses the controller's uncut hit rectangles. The
//! presenter consumes this cursor-only plane before rasterizing tiled chrome.
use super::*;
use starcore::native_surface::{Cursor, Surface};

fn role(action: &str, rect: PixelRect, manual: bool, full: PixelRect) -> Cursor {
    match action {
        "git:panel" | "menu:panel" | "menu:dismiss" | "sidebar:sliding" | "" => Cursor::Default,
        "modal:cancel" | "git:close" if rect == full => Cursor::Default,
        "projects:thumb" => Cursor::Grab,
        "modal:search" => Cursor::Text,
        a if a.starts_with("modal:field:") => Cursor::Text,
        a if a.starts_with("categories:append:") => Cursor::Default,
        a if manual
            && rect.x == 0
            && (a.starts_with("project:") && a != "project:new"
                || a.strip_prefix("categories:orchestrate:")
                    .is_some_and(|id| id != crate::categories::UNASSIGNED)) =>
        {
            Cursor::Grab
        }
        _ => Cursor::Pointer,
    }
}

impl Workspace {
    pub(super) fn pointer_layer(&self, scene: &mut Scene) {
        let v = scene.viewport;
        let full = PixelRect::new(0, 0, v.width as u16, v.height as u16);
        let mut layer = Surface::new(full.width, full.height, "transparent".into());
        scene.accent = self.appearance.accent.clone();
        if self.popup.is_none() {
            for hit in &self.chrome_hits {
                layer.cursor(
                    hit.rect,
                    role(&hit.action, hit.rect, !self.navigation.recent, full),
                );
            }
            if !self.cells_overlay()
                && self.sidebar_slide.is_none()
                && self.state.space != Space::Apps
                && self.native_terminal_cells
                && self.desktop.is_none()
                && v.width >= 320
                && v.height >= 240
            {
                let canvas = self.presentation_canvas();
                for (id, rect) in self.visible_panes() {
                    if self
                        .terminals
                        .get(&(self.config.workspace.clone(), id))
                        .is_some_and(|term| !term.application_mouse())
                    {
                        let grid = native_terminal_rect(rect, canvas, v).0;
                        layer.cursor(plugin_popup_ui::pixels(grid, v), Cursor::Text);
                    }
                }
                for d in self.native_pane_geometry().dividers {
                    let r = d.rect;
                    let cursor = match d.axis {
                        crate::panes::Axis::Right => Cursor::ColumnResize,
                        crate::panes::Axis::Down => Cursor::RowResize,
                    };
                    layer.cursor(
                        PixelRect::new(canvas.x + r.x, canvas.y + r.y, r.width, r.height),
                        cursor,
                    );
                }
            }
        }
        if self.sidebar_slide.is_some() {
            scene.pointer_regions.clear();
        }
        scene.components.push(Component::Surface {
            rect: Rect {
                x: 0,
                y: 0,
                width: v.columns,
                height: v.rows,
            },
            surface: layer,
        });
    }

    pub(super) fn project_scroll_input(&mut self, input: &Input) -> bool {
        if self.cells_overlay()
            || self.popup.is_some()
            || self.sidebar_hidden
            || matches!(
                input,
                Input::CancelPointer | Input::Resize { .. } | Input::Embedded { .. }
            )
        {
            self.project_scroll_drag = None;
            return false;
        }
        let Input::Pointer {
            action,
            button: 0,
            pixel: Some([x, y]),
            ..
        } = input
        else {
            return false;
        };
        let y = (*y).min(u32::from(u16::MAX)) as u16;
        if action == "down" {
            self.project_scroll_drag = None;
            let top = self
                .chrome_hits
                .iter()
                .rev()
                .find(|h| h.rect.contains(*x as u16, y));
            if !top
                .is_some_and(|h| matches!(h.action.as_str(), "projects:thumb" | "projects:track"))
            {
                return false;
            }
            let rect = |name: &str| {
                self.chrome_hits
                    .iter()
                    .find(|h| h.action == name)
                    .map(|h| h.rect)
            };
            let (Some(track), Some(thumb)) = (rect("projects:track"), rect("projects:thumb"))
            else {
                return false;
            };
            let offset = if thumb.contains(*x as u16, y) {
                y - thumb.y
            } else {
                thumb.height / 2
            };
            self.project_scroll_drag = Some((track, thumb.height, offset));
        }
        let Some((track, height, offset)) = self.project_scroll_drag else {
            return false;
        };
        if action == "up" {
            self.project_scroll_drag = None;
            return true;
        }
        if matches!(action.as_str(), "drag" | "down") {
            let travel = usize::from(track.height.saturating_sub(height)).max(1);
            let at = usize::from(y.saturating_sub(track.y + offset)).min(travel);
            self.project_offset = (at * self.project_max_offset() + travel / 2) / travel;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pointer_roles_follow_enabled_actions_and_ordering() {
        let full = PixelRect::new(0, 0, 440, 800);
        let row = PixelRect::new(0, 64, 180, 30);
        for (action, expected) in [
            ("menu:panel", Cursor::Default),
            ("categories:append:x", Cursor::Default),
            ("modal:field:0", Cursor::Text),
            ("project:x", Cursor::Grab),
            ("categories:orchestrate:team", Cursor::Grab),
            ("categories:details:team", Cursor::Pointer),
            ("sessions:pick:2", Cursor::Pointer),
            ("terminate-terminal:1", Cursor::Pointer),
            ("modal:cancel", Cursor::Pointer),
        ] {
            assert_eq!(role(action, row, true, full), expected);
        }
        assert_eq!(role("modal:cancel", full, true, full), Cursor::Default);
        assert_eq!(role("project:x", row, false, full), Cursor::Pointer);
    }
}
