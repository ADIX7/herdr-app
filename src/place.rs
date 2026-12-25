//! Where the window was: its size, its place on which display, and whether it
//! was maximized or full screen. Kept in `window.json` so the next start opens
//! it the same way. The file also carries this window's id (`window_id`), the
//! name of its `windows/<id>/` files.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, Bounds, DisplayId, Pixels, Task, Window, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

/// The first start's size.
const FIRST: (f32, f32) = (1280.0, 820.0);
/// Writes wait for a drag or resize to settle.
const SETTLE: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Windowed,
    Maximized,
    Fullscreen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    state: State,
    /// x, y, width, height of the window when not maximized (what un-maximizing
    /// goes back to), in the display's coordinates.
    bounds: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display: Option<String>,
    /// This window's id; kept here so the next start finds its files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

thread_local! {
    /// The place now, as last seen; written to disk once it settles.
    static NOW: RefCell<Option<Place>> = RefCell::new(load());
    /// This process's window id, once asked for (one window per process today).
    static WINDOW_ID: RefCell<Option<String>> = RefCell::new(None);
}

fn path() -> PathBuf {
    crate::mods::app_dir().join("window.json")
}

fn load() -> Option<Place> {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok())
}

fn uuid(d: &dyn gpui::PlatformDisplay) -> Option<String> {
    d.uuid().ok().map(|u| u.to_string())
}

/// How to open the window: last time's place if its display is still there and
/// the window's corner is on it, else last time's size centered; maximized or
/// full screen as it was. Linux: always centered (Wayland doesn't let a window
/// place itself, and X11 window managers shift it by their frame each time).
pub fn initial(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let Some(p) = NOW.with(|n| n.borrow().clone()) else {
        return (WindowBounds::Windowed(Bounds::centered(None, size(px(FIRST.0), px(FIRST.1)), cx)), None);
    };
    let [x, y, w, h] = p.bounds;
    let (w, h) = (w.max(480.0), h.max(320.0));
    let display = p.display.as_deref().and_then(|want| cx.displays().into_iter().find(|d| uuid(d.as_ref()).as_deref() == Some(want)));
    let at = point(px(x), px(y));
    let bounds = match &display {
        Some(d) if !cfg!(target_os = "linux") && d.bounds().contains(&at) => Bounds::new(at, size(px(w), px(h))),
        _ => Bounds::centered(display.as_ref().map(|d| d.id()), size(px(w), px(h)), cx),
    };
    let wb = match p.state {
        State::Windowed => WindowBounds::Windowed(bounds),
        State::Maximized => WindowBounds::Maximized(bounds),
        State::Fullscreen => WindowBounds::Fullscreen(bounds),
    };
    (wb, display.map(|d| d.id()))
}

/// Notes where the window is now; the place to write if it changed.
fn note(window: &Window, cx: &App) -> Option<Place> {
    let (state, b): (State, Bounds<Pixels>) = match window.inner_window_bounds() {
        WindowBounds::Windowed(b) => (State::Windowed, b),
        WindowBounds::Maximized(b) => (State::Maximized, b),
        WindowBounds::Fullscreen(b) => (State::Fullscreen, b),
    };
    let display = window.display(cx).and_then(|d| uuid(d.as_ref()));
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        // Maximized on X11 reports the maximized size: keep the windowed one.
        let bounds = match (state, n.as_ref()) {
            (State::Windowed, _) | (_, None) => [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)],
            (_, Some(prev)) => prev.bounds,
        };
        let place = Place {
            state,
            bounds,
            display,
            id: WINDOW_ID.with(|id| id.borrow().clone()),
        };
        if n.as_ref() == Some(&place) || b.size.width <= px(0.0) {
            return None;
        }
        *n = Some(place.clone());
        Some(place)
    })
}

fn write(p: &Place) {
    if let Ok(s) = serde_json::to_string_pretty(p) {
        let _ = crate::persist::write_atomic(&path(), s + "\n");
    }
}

fn new_window_id() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let random = || RandomState::new().build_hasher().finish();
    format!("w{:016x}{:016x}", random(), random())
}

/// This window's id, generated once: the one `window.json` already has, else
/// a fresh one. Kept with the place so the next start finds the window's
/// `windows/<id>/` files; written now when the place is known, else with the
/// first settle or close.
pub fn window_id() -> String {
    WINDOW_ID.with(|cell| {
        let mut known = cell.borrow_mut();
        if let Some(current) = known.clone() {
            return current;
        }
        let id = NOW.with(|now| now.borrow().as_ref().and_then(|p| p.id.clone())).unwrap_or_else(new_window_id);
        NOW.with(|now| {
            let mut now = now.borrow_mut();
            if let Some(place) = now.as_mut() {
                place.id = Some(id.clone());
                write(place);
            }
        });
        *known = Some(id.clone());
        id
    })
}

/// After the window moved or resized: written once it settles (the task
/// replaces the last one, which cancels it).
pub fn changed(window: &Window, cx: &App) -> Option<Task<()>> {
    let p = note(window, cx)?;
    let ex = cx.background_executor().clone();
    Some(cx.background_executor().spawn(async move {
        ex.timer(SETTLE).await;
        write(&p);
    }))
}

/// Writes it now (the window is closing).
pub fn save(window: &Window, cx: &App) {
    note(window, cx);
    if let Some(p) = NOW.with(|n| n.borrow().clone()) {
        write(&p);
    }
}
