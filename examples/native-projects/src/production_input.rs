//! Translate native window events into the graphical relay's input protocol.
use crate::hover::{Hover, Map};
use starcore::{
    content_view::ContentView,
    crossterm::event::{KeyCode as TerminalKey, KeyModifiers, ModifierKeyCode},
    native_surface::PixelRect,
    terminal_graphics::{
        client,
        embedded_input::{EmbeddedEvent, EmbeddedKind, KeyPhase, monotonic_ns},
        protocol::{Component, Input, Scene, Viewport},
    },
};
use std::collections::HashMap;
use winit::{
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey},
};

const MAX_PASTE: usize = 256 * 1024;

enum Target {
    Canvas { id: String, view: ContentView },
    Surface(PixelRect),
}

struct Press {
    button: u8,
    canvas: Option<String>,
}

#[derive(Default)]
pub struct Controls {
    targets: Vec<Target>,
    viewport: Option<Viewport>,
    active: Option<String>,
    pending_focus: Option<String>,
    press: Option<Press>,
    keys: HashMap<PhysicalKey, String>,
    modifiers: ModifiersState,
    cursor: Option<[f64; 2]>,
    wheel: [f64; 2],
    sequence: u64,
    blurred: bool,
    composing: bool,
    overlay: bool,
    divider: Option<PixelRect>,
    drag: Option<SidebarDrag>,
    pub map: Map,
    captured: Option<Hover>,
    scrolled: bool,
}

struct SidebarDrag {
    offset: f64,
    width: u16,
    pending: bool,
    moved: bool,
}

impl Controls {
    pub fn scene(&mut self, scene: &Scene) -> Vec<Input> {
        let mut inputs = Vec::new();
        let resized = self
            .viewport
            .replace(scene.viewport)
            .is_some_and(|old| old != scene.viewport);
        self.targets.clear();
        self.divider = None;
        self.overlay = scene.components.iter().any(|component| {
            matches!(component, Component::Menu { .. } | Component::Dialog { .. })
        });
        if !self.overlay {
            for (index, component) in scene.components.iter().enumerate() {
                match component {
                    Component::LiveCanvas {
                        id,
                        view,
                        interactive: true,
                        ..
                    } => {
                        self.targets.push(Target::Canvas {
                            id: id.clone(),
                            view: *view,
                        });
                    }
                    Component::Surface { surface, .. } if !surface.hits.is_empty() => {
                        // Graphical chrome can be tiled on cell boundaries. The
                        // full-height left tile owns the divider's leading edge.
                        if let Some(hit) = surface.hits.iter().find(|hit| {
                            hit.action == "sidebar:resize"
                                && u32::from(hit.rect.height) == scene.viewport.height
                        }) {
                            self.divider = Some(PixelRect::new(hit.rect.x, 0, 12, hit.rect.height));
                        }
                        if let Some(rect) = surface_bounds(scene, index) {
                            self.targets.push(Target::Surface(rect));
                        }
                    }
                    _ => {}
                }
            }
        }
        if self.overlay
            || scene.components.iter().any(|c| {
                matches!(
                    c,
                    Component::LiveCanvas {
                        interactive: false,
                        ..
                    }
                )
            })
        {
            self.captured = None;
        }
        if resized || self.divider.is_none() {
            if resized || self.drag.is_some() {
                self.captured = None;
            }
            self.drag = None;
        }
        if resized {
            if self.pending_focus.is_none() {
                self.pending_focus = self.active.clone();
            }
            self.release(&mut inputs);
        } else if self
            .active
            .as_deref()
            .is_some_and(|id| self.canvas(id).is_none())
        {
            self.release(&mut inputs);
        }
        self.apply_focus(&mut inputs);
        inputs
    }

    pub fn focus(&mut self, canvas: &str) -> Vec<Input> {
        self.pending_focus = Some(canvas.into());
        let mut inputs = Vec::new();
        if self
            .active
            .as_deref()
            .is_some_and(|active| active != canvas)
            && self.canvas(canvas).is_none()
        {
            self.release(&mut inputs);
        }
        self.apply_focus(&mut inputs);
        inputs
    }

    pub fn resize_cursor(&self) -> bool {
        self.drag.is_some()
            || (self.press.is_none()
                && self
                    .divider
                    .zip(self.cursor)
                    .is_some_and(|(r, p)| contains(r, p)))
    }

    pub fn hover(&self) -> Hover {
        if self.scrolled {
            return Hover::default();
        }
        if let Some(h) = self.captured {
            return h;
        }
        let Some(point) = self.cursor else {
            return Hover::default();
        };
        if self.resize_cursor()
            && let Some(rect) = self.divider
        {
            return Hover::divider(rect);
        }
        self.map.at(point, self.canvas_at(point).is_some())
    }

    pub fn resize_pending(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.pending)
    }

    // Coalesce high-rate pointer events to one layout change per redraw.
    pub fn resize_frame(&mut self) -> Option<Input> {
        let d = self.drag.as_mut().filter(|d| d.pending)?;
        d.pending = false;
        Some(Input::Notice {
            message: format!("starflux-sidebar:move:{}", d.width),
        })
    }

    fn finish_resize(&mut self, inputs: &mut Vec<Input>) {
        if let Some(d) = self.drag.take().filter(|d| d.moved) {
            inputs.push(Input::Notice {
                message: format!("starflux-sidebar:end:{}", d.width),
            });
        }
    }

    pub fn event(&mut self, event: &WindowEvent, viewport: Viewport) -> Vec<Input> {
        let mut inputs = Vec::new();
        match event {
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.captured = None;
                    self.finish_resize(&mut inputs);
                }
                self.blurred = !focused;
                if *focused {
                    self.apply_focus(&mut inputs);
                } else {
                    if self.pending_focus.is_none() {
                        self.pending_focus = self.active.clone();
                    }
                    self.release(&mut inputs);
                    self.modifiers = ModifiersState::empty();
                    self.cursor = None;
                    self.wheel = [0.; 2];
                    self.composing = false;
                }
                inputs.push(Input::Notice {
                    message: if *focused {
                        "window-focus:gained"
                    } else {
                        "window-focus:lost"
                    }
                    .into(),
                });
            }
            WindowEvent::ModifiersChanged(modifiers) if !self.blurred => {
                self.modifiers = modifiers.state()
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if !self.blurred => {
                self.key(event, &mut inputs);
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) if !self.blurred => {
                self.composing = !text.is_empty()
            }
            WindowEvent::Ime(Ime::Disabled) => self.composing = false,
            WindowEvent::Ime(Ime::Commit(text)) if !self.blurred => {
                self.composing = false;
                self.text(text, &mut inputs);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.scrolled = false;
                let point = [position.x, position.y];
                let inside = inside_viewport(point, viewport);
                self.cursor = inside.then_some(point);
                if let Some(d) = &mut self.drag {
                    let width = (position.x - d.offset).round() as u16;
                    if d.width != width {
                        d.width = width;
                        d.pending = true;
                        d.moved = true;
                    }
                } else if self.press.is_some()
                    || (inside && (self.canvas_at(point).is_some() || self.overlay))
                {
                    let (action, button) = self
                        .press
                        .as_ref()
                        .map_or(("move", 0), |press| ("drag", press.button));
                    self.pointer(action, button, point, viewport, &mut inputs);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.finish_resize(&mut inputs);
                self.captured = None;
                self.cursor = None;
                self.wheel = [0.; 2];
                if self.press.is_some() {
                    self.release(&mut inputs);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.scrolled = false;
                if *button == MouseButton::Left {
                    self.captured =
                        (*state == ElementState::Pressed).then(|| self.hover().captured());
                }
                // Wayland pointer focus is independent of keyboard focus.
                if self.drag.is_some() {
                    if *button == MouseButton::Left && *state == ElementState::Released {
                        self.finish_resize(&mut inputs);
                    }
                } else if self.press.is_none()
                    && *button == MouseButton::Left
                    && *state == ElementState::Pressed
                    && let Some((rect, point)) = self
                        .divider
                        .zip(self.cursor)
                        .filter(|(r, p)| contains(*r, *p))
                {
                    let width = rect.x + rect.width / 2;
                    self.drag = Some(SidebarDrag {
                        offset: point[0] - f64::from(width),
                        width,
                        pending: false,
                        moved: false,
                    });
                } else if let (Some(button), Some(point)) = (button_index(*button), self.cursor) {
                    if *state == ElementState::Pressed && self.press.is_none() {
                        self.pending_focus = None;
                        self.pointer("down", button, point, viewport, &mut inputs);
                    } else if *state == ElementState::Released
                        && self
                            .press
                            .as_ref()
                            .is_some_and(|press| press.button == button)
                    {
                        self.pointer("up", button, point, viewport, &mut inputs);
                        self.press = None;
                    }
                } else if *state == ElementState::Released
                    && self
                        .press
                        .as_ref()
                        .is_some_and(|press| Some(press.button) == button_index(*button))
                {
                    self.release(&mut inputs);
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.drag.is_none() => {
                self.scrolled = true;
                if let Some(point) = self.cursor {
                    self.scroll(*delta, point, viewport, &mut inputs);
                }
            }
            _ => {}
        }
        inputs
    }

    fn apply_focus(&mut self, inputs: &mut Vec<Input>) {
        if !self.blurred
            && self
                .pending_focus
                .as_deref()
                .is_some_and(|id| self.canvas(id).is_some())
        {
            let canvas = self.pending_focus.take().unwrap();
            if self.active.as_deref() != Some(&canvas) {
                self.release(inputs);
                self.active = Some(canvas);
            }
        }
    }

    fn release(&mut self, inputs: &mut Vec<Input>) {
        self.keys.clear();
        if self.press.is_some() {
            self.captured = None;
        }
        let press = self.press.take();
        if let Some(canvas) = self.active.take() {
            inputs.push(self.embedded(canvas, EmbeddedKind::ReleaseAll));
        }
        if press.is_some_and(|press| press.canvas.is_none()) {
            inputs.push(Input::CancelPointer);
        }
    }

    fn canvas(&self, id: &str) -> Option<ContentView> {
        self.targets.iter().find_map(|target| match target {
            Target::Canvas { id: name, view } if id == name => Some(*view),
            _ => None,
        })
    }

    fn canvas_at(&self, point: [f64; 2]) -> Option<(String, [f64; 2])> {
        for target in self.targets.iter().rev() {
            match target {
                Target::Surface(rect) if contains(*rect, point) => break,
                Target::Canvas { id, view } => {
                    if let Some(position) = view.to_content(point, false) {
                        return Some((id.clone(), position));
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn embedded(&mut self, canvas: String, kind: EmbeddedKind) -> Input {
        self.sequence = self.sequence.wrapping_add(1);
        Input::Embedded {
            canvas,
            event: EmbeddedEvent {
                timestamp_ns: monotonic_ns(),
                sequence: self.sequence,
                kind,
            },
        }
    }

    fn text(&mut self, text: &str, inputs: &mut Vec<Input>) {
        if text.is_empty() || text.len() > MAX_PASTE || self.focus_is_pending() {
            return;
        }
        if let Some(canvas) = self.active.clone() {
            inputs.push(self.embedded(
                canvas,
                EmbeddedKind::Text {
                    text: text.chars().take(65_536).collect(),
                },
            ));
        } else {
            inputs.push(Input::Paste { text: text.into() });
        }
    }

    fn key(&mut self, event: &KeyEvent, inputs: &mut Vec<Input>) {
        let phase = match event.state {
            ElementState::Released => KeyPhase::Release,
            ElementState::Pressed if event.repeat => KeyPhase::Repeat,
            ElementState::Pressed => KeyPhase::Press,
        };
        if phase == KeyPhase::Release {
            if let (Some(canvas), Some(code)) =
                (self.active.clone(), self.keys.remove(&event.physical_key))
            {
                inputs.push(self.embedded(
                    canvas,
                    EmbeddedKind::Key {
                        code,
                        phase,
                        modifiers: bits(self.modifiers),
                    },
                ));
            }
            return;
        }
        if self.focus_is_pending() {
            return;
        }
        self.pending_focus = None;
        let key = event.logical_key.as_ref();
        if key == Key::Named(NamedKey::Paste)
            || (matches!(key, Key::Character(text) if text.eq_ignore_ascii_case("v"))
                && self.modifiers.control_key()
                && self.modifiers.shift_key()
                && !self.modifiers.alt_key()
                && !self.modifiers.super_key())
        {
            if phase == KeyPhase::Press
                && let Ok(text) = arboard::Clipboard::new().and_then(|mut board| board.get_text())
            {
                self.text(&text, inputs);
            }
            return;
        }
        if self.composing && matches!(key, Key::Character(_) | Key::Dead(_)) {
            return;
        }
        let mut modifiers = bits(self.modifiers);
        let code = match key {
            Key::Named(NamedKey::Copy | NamedKey::Cut) => {
                modifiers = KeyModifiers::CONTROL.bits();
                if key == Key::Named(NamedKey::Copy) {
                    Some("char:c".into())
                } else {
                    Some("char:x".into())
                }
            }
            Key::Named(name) => named_key(name, event.physical_key, self.modifiers.shift_key()),
            Key::Character(logical) => {
                let text = if self.modifiers.control_key() || self.modifiers.super_key() {
                    logical
                } else {
                    event.text.as_deref().unwrap_or(logical)
                };
                let mut chars = text.chars();
                match chars.next() {
                    Some(ch) if !ch.is_control() && chars.next().is_none() => {
                        Some(client::key(TerminalKey::Char(ch)))
                    }
                    Some(_) if !self.modifiers.control_key() && !self.modifiers.super_key() => {
                        self.text(text, inputs);
                        None
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(code) = code else { return };
        if let Some(canvas) = self.active.clone() {
            if code == "escape" && self.modifiers.control_key() {
                self.release(inputs);
            } else {
                self.keys.insert(event.physical_key, code.clone());
                inputs.push(self.embedded(
                    canvas,
                    EmbeddedKind::Key {
                        code,
                        phase,
                        modifiers,
                    },
                ));
            }
        } else if modifier_key(event.physical_key).is_none() {
            inputs.push(Input::Key { code, modifiers });
        }
    }

    fn focus_is_pending(&self) -> bool {
        self.active.is_none() && self.pending_focus.is_some() && !self.overlay
    }

    fn pointer(
        &mut self,
        action: &str,
        button: u8,
        point: [f64; 2],
        viewport: Viewport,
        inputs: &mut Vec<Input>,
    ) {
        if viewport.width == 0 || viewport.height == 0 {
            return;
        }
        let canvas = match &self.press {
            Some(Press {
                canvas: Some(id), ..
            }) => self
                .canvas(id)
                .and_then(|view| view.to_content(point, true))
                .map(|position| (id.clone(), position)),
            Some(_) => None,
            None => self.canvas_at(point),
        };
        let modifiers = bits(self.modifiers);
        if let Some((canvas, position)) = canvas {
            if action == "down" {
                if self.active.as_deref() != Some(&canvas) {
                    self.release(inputs);
                    self.active = Some(canvas.clone());
                }
                self.press = Some(Press {
                    button,
                    canvas: Some(canvas.clone()),
                });
            }
            inputs.push(self.embedded(
                canvas,
                EmbeddedKind::Pointer {
                    action: action.into(),
                    button,
                    position,
                    modifiers,
                },
            ));
        } else {
            if action == "down" {
                self.release(inputs);
                self.press = Some(Press {
                    button,
                    canvas: None,
                });
            }
            let x = (point[0] as u32).min(viewport.width - 1);
            let y = (point[1] as u32).min(viewport.height - 1);
            inputs.push(Input::Pointer {
                action: action.into(),
                button,
                x: (x * u32::from(viewport.columns) / viewport.width) as u16,
                y: (y * u32::from(viewport.rows) / viewport.height) as u16,
                pixel: Some([x, y]),
                modifiers,
            });
        }
    }

    fn scroll(
        &mut self,
        delta: MouseScrollDelta,
        point: [f64; 2],
        viewport: Viewport,
        inputs: &mut Vec<Input>,
    ) {
        let [dx, dy] = match delta {
            MouseScrollDelta::LineDelta(x, y) => [f64::from(x), f64::from(y)],
            MouseScrollDelta::PixelDelta(p) => [p.x / 24., p.y / 24.],
        };
        for (index, amount, positive, negative) in [
            (0, dx, "scroll_left", "scroll_right"),
            (1, dy, "scroll_up", "scroll_down"),
        ] {
            if !amount.is_finite() {
                continue;
            }
            let amount = self.wheel[index] + amount;
            self.wheel[index] = amount.fract();
            let steps = amount.clamp(-12., 12.) as i8;
            let action = if steps > 0 { positive } else { negative };
            for _ in 0..steps.unsigned_abs() {
                self.pointer(action, 0, point, viewport, inputs);
            }
        }
    }
}

fn bits(modifiers: ModifiersState) -> u8 {
    let mut keys = KeyModifiers::NONE;
    keys.set(KeyModifiers::SHIFT, modifiers.shift_key());
    keys.set(KeyModifiers::CONTROL, modifiers.control_key());
    keys.set(KeyModifiers::ALT, modifiers.alt_key());
    keys.set(KeyModifiers::SUPER, modifiers.super_key());
    keys.bits()
}

fn button_index(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Left => Some(0),
        MouseButton::Right => Some(1),
        MouseButton::Middle => Some(2),
        _ => None,
    }
}

fn modifier_key(physical: PhysicalKey) -> Option<ModifierKeyCode> {
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    Some(match code {
        KeyCode::ShiftLeft => ModifierKeyCode::LeftShift,
        KeyCode::ShiftRight => ModifierKeyCode::RightShift,
        KeyCode::ControlLeft => ModifierKeyCode::LeftControl,
        KeyCode::ControlRight => ModifierKeyCode::RightControl,
        KeyCode::AltLeft => ModifierKeyCode::LeftAlt,
        KeyCode::AltRight => ModifierKeyCode::RightAlt,
        KeyCode::SuperLeft => ModifierKeyCode::LeftSuper,
        KeyCode::SuperRight => ModifierKeyCode::RightSuper,
        _ => return None,
    })
}

fn named_key(key: NamedKey, physical: PhysicalKey, shift: bool) -> Option<String> {
    let code = match key {
        NamedKey::ArrowDown => TerminalKey::Down,
        NamedKey::ArrowLeft => TerminalKey::Left,
        NamedKey::ArrowRight => TerminalKey::Right,
        NamedKey::ArrowUp => TerminalKey::Up,
        NamedKey::Escape => TerminalKey::Esc,
        NamedKey::Enter => TerminalKey::Enter,
        NamedKey::Tab if shift => TerminalKey::BackTab,
        NamedKey::Tab => TerminalKey::Tab,
        NamedKey::Backspace => TerminalKey::Backspace,
        NamedKey::Insert => TerminalKey::Insert,
        NamedKey::Delete => TerminalKey::Delete,
        NamedKey::Home => TerminalKey::Home,
        NamedKey::End => TerminalKey::End,
        NamedKey::PageUp => TerminalKey::PageUp,
        NamedKey::PageDown => TerminalKey::PageDown,
        NamedKey::Space => TerminalKey::Char(' '),
        NamedKey::CapsLock => TerminalKey::CapsLock,
        NamedKey::NumLock => TerminalKey::NumLock,
        _ => {
            let first = NamedKey::F1 as u32;
            let last = NamedKey::F35 as u32;
            let key = key as u32;
            if (first..=last).contains(&key) {
                TerminalKey::F((key - first + 1) as u8)
            } else {
                TerminalKey::Modifier(modifier_key(physical)?)
            }
        }
    };
    Some(client::key(code))
}

fn inside_viewport([x, y]: [f64; 2], viewport: Viewport) -> bool {
    x >= 0. && y >= 0. && x < f64::from(viewport.width) && y < f64::from(viewport.height)
}

fn contains(rect: PixelRect, [x, y]: [f64; 2]) -> bool {
    let left = f64::from(rect.x);
    let top = f64::from(rect.y);
    x >= left && y >= top && x < left + f64::from(rect.width) && y < top + f64::from(rect.height)
}

fn surface_bounds(scene: &Scene, index: usize) -> Option<PixelRect> {
    let Component::Surface { rect, surface } = &scene.components[index] else {
        return None;
    };
    if scene.placements.is_empty() {
        let v = scene.viewport;
        let x = |column: u32| column * v.width / u32::from(v.columns.max(1));
        let y = |row: u32| row * v.height / u32::from(v.rows.max(1));
        let left = x(u32::from(rect.x));
        let top = y(u32::from(rect.y));
        return Some(PixelRect::new(
            left as u16,
            top as u16,
            (x(u32::from(rect.x) + u32::from(rect.width)) - left) as u16,
            (y(u32::from(rect.y) + u32::from(rect.height)) - top) as u16,
        ));
    }
    let ordinal = scene.components[..index].iter().filter(|component| {
        matches!(component, Component::Surface { rect: other, surface: s } if other == rect && s.width == surface.width && s.height == surface.height)
    }).count();
    scene
        .placements
        .iter()
        .filter(|placement| {
            placement.source == *rect
                && placement.target.width == surface.width
                && placement.target.height == surface.height
        })
        .nth(ordinal)
        .map(|placement| placement.target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use starcore::{native_surface::style::Style, terminal_graphics::protocol::Rect};
    use winit::{dpi::PhysicalPosition, event::DeviceId};

    #[test]
    fn hover_is_local_and_clears_on_scroll_leave_and_replacement() {
        use starcore::native_surface::{Cursor, Surface};
        use winit::{event::TouchPhase, window::CursorIcon};
        let v = Viewport::default();
        let mut scene = Style::default().scene(v);
        let mut layer = Surface::new(200, 100, "transparent".into());
        layer.cursor(PixelRect::new(0, 0, 100, 30), Cursor::Grab);
        scene.components.push(Component::Surface {
            rect: Rect {
                x: 0,
                y: 0,
                width: 10,
                height: 5,
            },
            surface: layer,
        });
        let mut c = Controls {
            map: Map::take(&mut scene),
            blurred: true,
            ..Default::default()
        };
        let motion = WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(20., 12.),
        };
        let button = |state| WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        };
        assert!(c.event(&motion, v).is_empty());
        assert_eq!(c.hover().icon, CursorIcon::Grab);
        assert!(matches!(
            c.event(&button(ElementState::Pressed), v).as_slice(),
            [Input::Pointer {
                pixel: Some([20, 12]),
                ..
            }]
        ));
        assert_eq!(c.hover().icon, CursorIcon::Grabbing);
        c.event(&button(ElementState::Released), v);
        c.event(
            &WindowEvent::MouseWheel {
                device_id: DeviceId::dummy(),
                delta: MouseScrollDelta::LineDelta(0., 1.),
                phase: TouchPhase::Moved,
            },
            v,
        );
        assert_eq!(c.hover(), Hover::default());
        c.event(&motion, v);
        assert_eq!(c.hover().icon, CursorIcon::Grab);
        c.event(
            &WindowEvent::CursorLeft {
                device_id: DeviceId::dummy(),
            },
            v,
        );
        assert_eq!(c.hover(), Hover::default());
        c.event(&motion, v);
        c.map = Map::default();
        assert_eq!(c.hover(), Hover::default());
    }

    #[test]
    fn divider_captures_only_its_drag_and_coalesces_motion() {
        let v = Viewport::default();
        let mut c = Controls {
            divider: Some(PixelRect::new(246, 0, 12, 800)),
            blurred: true,
            ..Default::default()
        };
        let motion = |x| WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(x, 120.),
        };
        let button = |state| WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        };
        c.event(&motion(258.), v);
        assert!(!c.resize_cursor());
        c.event(&motion(247.), v);
        assert!(c.resize_cursor());
        assert!(c.event(&button(ElementState::Pressed), v).is_empty());
        for x in [275., 320., 337.] {
            assert!(c.event(&motion(x), v).is_empty());
        }
        assert!(c.resize_cursor());
        assert!(
            matches!(c.resize_frame(),Some(Input::Notice{message}) if message=="starflux-sidebar:move:342")
        );
        assert!(c.resize_frame().is_none());
        c.event(&motion(345.), v);
        assert!(
            matches!(c.event(&button(ElementState::Released),v).as_slice(),[Input::Notice{message}] if message=="starflux-sidebar:end:350")
        );
        assert!(!c.resize_cursor());
        assert!(c.resize_frame().is_none());
    }

    #[test]
    fn live_canvas_keeps_its_keyboard_on_window_refocus() {
        let viewport = Viewport::default();
        let mut scene = Style::default().scene(viewport);
        scene.components.push(Component::LiveCanvas {
            id: "terminals".into(),
            rect: Rect {
                x: 0,
                y: 0,
                width: viewport.columns,
                height: viewport.rows,
            },
            view: ContentView::new([600, 400], PixelRect::new(0, 0, 1200, 800)).unwrap(),
            interactive: true,
        });
        let mut controls = Controls::default();
        assert!(controls.focus("terminals").is_empty());
        assert!(controls.scene(&scene).is_empty());
        let movement = WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(200., 100.),
        };
        assert!(matches!(controls.event(&movement, viewport).as_slice(),
            [Input::Embedded { canvas, event }] if canvas == "terminals"
                && matches!(&event.kind, EmbeddedKind::Pointer { position: [100., 50.], .. })
        ));
        let lost = controls.event(&WindowEvent::Focused(false), viewport);
        assert!(
            matches!(lost.as_slice(), [Input::Embedded { event, .. }, Input::Notice { .. }]
            if event.kind == EmbeddedKind::ReleaseAll)
        );
        let commit = WindowEvent::Ime(Ime::Commit("作業".into()));
        assert!(controls.event(&commit, viewport).is_empty());
        controls.event(&WindowEvent::Focused(true), viewport);
        assert!(matches!(controls.event(&commit, viewport).as_slice(),
            [Input::Embedded { canvas, event }] if canvas == "terminals"
                && matches!(&event.kind, EmbeddedKind::Text { text } if text == "作業")
        ));
        scene.components.push(Component::Menu {
            rect: Rect {
                x: 5,
                y: 5,
                width: 30,
                height: 20,
            },
        });
        assert!(
            matches!(controls.scene(&scene).as_slice(), [Input::Embedded { event, .. }]
            if event.kind == EmbeddedKind::ReleaseAll)
        );
        assert!(matches!(controls.event(&movement, viewport).as_slice(),
            [Input::Pointer { action, pixel: Some([200, 100]), .. }] if action == "move"
        ));
    }
}
