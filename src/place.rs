//! Where each window was: its size, its place on which display, and whether it
//! was maximized or full screen. Kept per window in `window-<window_id>.json`
//! so a window reopens the way it was. A window with no file of its own (a
//! second window of a launch, say) falls back to the legacy `window.json`,
//! which the last window to move or save keeps current.

use std::cell::RefCell;
use std::collections::HashMap;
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
}

thread_local! {
    /// Each window's place now, as last seen; written to disk once it settles.
    static NOW: RefCell<HashMap<String, Place>> = RefCell::new(HashMap::new());
}

fn path(window_id: &str) -> PathBuf {
    crate::mods::app_dir().join(format!("window-{window_id}.json"))
}

fn legacy_path() -> PathBuf {
    crate::mods::app_dir().join("window.json")
}

fn load(window_id: &str) -> Option<Place> {
    std::fs::read_to_string(path(window_id)).ok().and_then(|s| serde_json::from_str(&s).ok())
        .or_else(|| std::fs::read_to_string(legacy_path()).ok().and_then(|s| serde_json::from_str(&s).ok()))
}

/// This window's place as last seen, reading its file the first time.
fn known(window_id: &str) -> Option<Place> {
    NOW.with(|now| {
        if let Some(place) = now.borrow().get(window_id) {
            return Some(place.clone());
        }
        let place = load(window_id)?;
        now.borrow_mut().insert(window_id.to_owned(), place.clone());
        Some(place)
    })
}

fn uuid(d: &dyn gpui::PlatformDisplay) -> Option<String> {
    d.uuid().ok().map(|u| u.to_string())
}

/// How to open the window: this window's last place if its display is still
/// there and the window's corner is on it, else the last place known (its own
/// file or the legacy one) at that size centered; maximized or full screen as
/// it was. Linux: always centered (Wayland doesn't let a window place itself,
/// and X11 window managers shift it by their frame each time).
pub fn initial(window_id: &str, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let Some(p) = known(window_id) else {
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
fn note(window: &Window, cx: &App, window_id: &str) -> Option<Place> {
    let (state, b): (State, Bounds<Pixels>) = match window.inner_window_bounds() {
        WindowBounds::Windowed(b) => (State::Windowed, b),
        WindowBounds::Maximized(b) => (State::Maximized, b),
        WindowBounds::Fullscreen(b) => (State::Fullscreen, b),
    };
    let display = window.display(cx).and_then(|d| uuid(d.as_ref()));
    NOW.with(|now| {
        let previous = now.borrow().get(window_id).cloned().or_else(|| load(window_id));
        // Maximized on X11 reports the maximized size: keep the windowed one.
        let bounds = match (state, previous.as_ref()) {
            (State::Windowed, _) | (_, None) => [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)],
            (_, Some(prev)) => prev.bounds,
        };
        let place = Place { state, bounds, display };
        if now.borrow().get(window_id) == Some(&place) || b.size.width <= px(0.0) {
            return None;
        }
        now.borrow_mut().insert(window_id.to_owned(), place.clone());
        Some(place)
    })
}

fn write(p: &Place, window_id: &str) {
    if let Ok(s) = serde_json::to_string_pretty(p) {
        // This window's own file, and the legacy one a fresh window falls back to.
        let _ = crate::persist::write_atomic(&path(window_id), s.clone() + "\n");
        let _ = crate::persist::write_atomic(&legacy_path(), s + "\n");
    }
}

/// A fresh window id: the name of the window's `windows/<id>/` files and its
/// `window-<id>.json` place.
pub fn new_window_id() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let random = || RandomState::new().build_hasher().finish();
    format!("w{:016x}{:016x}", random(), random())
}

/// The window ids this process has minted. Pruning may only delete the files
/// of an id this process minted and no longer holds: another process's window
/// is live, and its `windows/<id>/` files are documented state (they ship in
/// `defaults/AGENTS.md`).
static MINTED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Records a freshly minted window id so a later prune knows the files belong
/// to this process.
pub fn mint_window(window_id: &str) {
    let Ok(mut minted) = MINTED.lock() else { return };
    if !minted.iter().any(|id| id == window_id) { minted.push(window_id.to_owned()); }
}

/// Deletes the files of window ids no window of this process holds and this
/// process minted: the `windows/<id>/` folders and `window-<id>.json` places
/// past launches of this process leave behind. `keep` holds the current ids;
/// an id this process never minted belongs to another (possibly still running)
/// process and is left alone. The legacy `window.json` stays.
pub fn prune_stale(keep: &[&str]) {
    let minted = MINTED.lock().map(|minted| minted.clone()).unwrap_or_default();
    prune_in(&crate::mods::app_dir(), keep, &minted)
}

fn prune_in(home: &std::path::Path, keep: &[&str], minted: &[String]) {
    if let Ok(entries) = std::fs::read_dir(home.join("windows")) {
        for entry in entries.flatten() {
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else { continue };
            if keep.contains(&id.as_str()) || !minted.iter().any(|m| m == &id) || !entry.path().is_dir() { continue; }
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    if let Ok(entries) = std::fs::read_dir(home) {
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
            let Some(id) = name.strip_prefix("window-").and_then(|id| id.strip_suffix(".json")) else { continue };
            if keep.contains(&id) || !minted.iter().any(|m| m == id) || !entry.path().is_file() { continue; }
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// After the window moved or resized: written once it settles (the task
/// replaces the last one, which cancels it).
pub fn changed(window: &Window, cx: &App, window_id: &str) -> Option<Task<()>> {
    let p = note(window, cx, window_id)?;
    let ex = cx.background_executor().clone();
    let window_id = window_id.to_owned();
    Some(cx.background_executor().spawn(async move {
        ex.timer(SETTLE).await;
        write(&p, &window_id);
    }))
}

/// Writes it now (the window is closing).
pub fn save(window: &Window, cx: &App, window_id: &str) {
    note(window, cx, window_id);
    if let Some(p) = NOW.with(|now| now.borrow().get(window_id).cloned()) {
        write(&p, window_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Past launches leave `windows/<id>/` and `window-<id>.json` behind:
    /// pruning keeps the kept ids and the legacy file, drops the rest — but
    /// only ids this process minted; another process's window is live and its
    /// files stay.
    #[test]
    fn prune_stale_drops_past_launch_files_and_keeps_the_rest() {
        let home = std::env::temp_dir().join(format!("herdr-place-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("windows/keep")).unwrap();
        std::fs::create_dir_all(home.join("windows/old")).unwrap();
        std::fs::create_dir_all(home.join("windows/other")).unwrap();
        std::fs::write(home.join("windows/other/view.json"), "{}").unwrap();
        std::fs::write(home.join("windows/keep/view.json"), "{}").unwrap();
        std::fs::write(home.join("window-keep.json"), "{}").unwrap();
        std::fs::write(home.join("window-old.json"), "{}").unwrap();
        std::fs::write(home.join("window-other.json"), "{}").unwrap();
        std::fs::write(home.join("window.json"), "{}").unwrap();
        let minted = vec!["old".to_string()];
        prune_in(&home, &["keep"], &minted);
        assert!(home.join("windows/keep/view.json").is_file(), "the kept window's files stay");
        assert!(home.join("window-keep.json").is_file());
        assert!(home.join("window.json").is_file(), "the legacy place stays");
        assert!(!home.join("windows/old").exists(), "a past launch's folder goes");
        assert!(!home.join("window-old.json").exists(), "a past launch's place goes");
        assert!(home.join("windows/other/view.json").is_file(), "another process's window folder stays");
        assert!(home.join("window-other.json").is_file(), "another process's place stays");
        let _ = std::fs::remove_dir_all(&home);
    }
}
