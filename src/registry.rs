//! The windows this process has open. Each `AppWindow` registers its request
//! sender under its window id, so requests reach a window instead of one
//! global channel: the control socket's `do`/`ls`/`status` (and a mod's
//! requests) go to the most-recently-focused window, `raise` to the window it
//! names (default: the most-recently-focused one).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{MutexGuard, OnceLock};

use serde_json::{Value, json};

use crate::mods::Request;

struct Registered {
    window_id: String,
    tx: async_channel::Sender<Request>,
    /// Focus recency: the highest seq is the most-recently-focused window.
    seq: u64,
}

static WINDOWS: OnceLock<Mutex<Vec<Registered>>> = OnceLock::new();
static SEQ: AtomicU64 = AtomicU64::new(0);

fn windows() -> MutexGuard<'static, Vec<Registered>> {
    WINDOWS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// A window opened: its sender takes the id's slot (a re-registered id
/// replaces it), marked most-recently-focused.
pub fn register(window_id: String, tx: async_channel::Sender<Request>) {
    let seq = SEQ.fetch_add(1, Ordering::SeqCst);
    let mut windows = windows();
    windows.retain(|w| w.window_id != window_id && !w.tx.is_closed());
    windows.push(Registered { window_id, tx, seq });
}

/// A window closed: it takes no more requests.
pub fn unregister(window_id: &str) {
    windows().retain(|w| w.window_id != window_id);
}

/// The ids of this process's open windows.
pub fn ids() -> Vec<String> {
    windows().iter().map(|w| w.window_id.clone()).collect()
}

/// This window came to the front: the next unrouted request goes to it.
pub fn focus(window_id: &str) {
    if let Some(w) = windows().iter_mut().find(|w| w.window_id == window_id) {
        w.seq = SEQ.fetch_add(1, Ordering::SeqCst);
    }
}

/// The sender to route `window_id`'s request to: the named window, else the
/// most-recently-focused one. Closed senders are skipped.
fn sender(window_id: Option<&str>) -> Option<async_channel::Sender<Request>> {
    let windows = windows();
    match window_id {
        Some(id) => windows.iter().find(|w| w.window_id == id && !w.tx.is_closed()).map(|w| w.tx.clone()),
        None => windows.iter().filter(|w| !w.tx.is_closed()).max_by_key(|w| w.seq).map(|w| w.tx.clone()),
    }
}

/// A mod's request (or anything else unrouted): the most-recently-focused
/// window. False when no window is open to take it.
pub fn dispatch(r: Request) -> bool {
    match sender(None) {
        Some(tx) => tx.try_send(r).is_ok(),
        None => false,
    }
}

/// One control-socket request: `raise` goes to the window it names in
/// `window` (default: the most-recently-focused one), everything else to the
/// most-recently-focused window. Answers on `reply` when no window can take
/// it; the window answers otherwise.
pub fn control(cmd: Value, reply: std::sync::mpsc::Sender<Value>) -> bool {
    let named = cmd.get("raise").is_some().then(|| cmd.get("window").and_then(Value::as_str).map(str::to_owned)).flatten();
    let Some(tx) = sender(named.as_deref()) else {
        let error = match &named {
            Some(id) => format!("no Herdr window called {id:?}"),
            None => "no Herdr window is open".to_owned(),
        };
        let _ = reply.send(json!({ "error": error }));
        return false;
    };
    let _ = tx.try_send(Request::Control { cmd, reply });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// The registry is a process static, and a mod's request in a test beside
    /// this one (a toast, a badge) can land in these channels, so the test
    /// runs in a test process of its own (as the window tests do).
    #[test]
    fn requests_go_to_the_most_recently_focused_window_and_raise_to_a_named_one() {
        const NAME: &str = "requests_go_to_the_most_recently_focused_window_and_raise_to_a_named_one";
        if std::env::var("HERDR_TEST_WINDOW").as_deref() != Ok(NAME) {
            crate::window::tests::in_own_process_at(&format!("registry::tests::{NAME}"), &[]);
            return;
        }
        let (tx1, rx1) = async_channel::unbounded();
        let (tx2, rx2) = async_channel::unbounded();
        register("one".into(), tx1);
        register("two".into(), tx2);
        focus("one");
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        assert!(control(json!({ "ls": true }), reply_tx));
        assert!(matches!(rx1.try_recv(), Ok(Request::Control { .. })), "do/ls go to the focused window");
        assert!(rx2.try_recv().is_err());
        let _ = reply_rx.recv_timeout(Duration::from_millis(50));
        focus("two");
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        control(json!({ "status": true }), reply_tx);
        assert!(matches!(rx2.try_recv(), Ok(Request::Control { .. })), "focus moves the target");
        let _ = reply_rx.recv_timeout(Duration::from_millis(50));
        // raise names a window.
        let (reply_tx, _) = std::sync::mpsc::channel();
        control(json!({ "raise": true, "window": "one" }), reply_tx);
        assert!(matches!(rx1.try_recv(), Ok(Request::Control { .. })));
        // An id no window has answers with an error.
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        assert!(!control(json!({ "raise": true, "window": "nope" }), reply_tx));
        assert!(reply_rx.recv().unwrap()["error"].is_string());
        // A window whose receiver is gone (its request loop ended) is skipped.
        drop(rx1);
        focus("one");
        let (reply_tx, _) = std::sync::mpsc::channel();
        control(json!({ "ls": true }), reply_tx);
        assert!(matches!(rx2.try_recv(), Ok(Request::Control { .. })));
        unregister("one");
        unregister("two");
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        assert!(!control(json!({ "ls": true }), reply_tx));
        assert_eq!(reply_rx.recv().unwrap()["error"], json!("no Herdr window is open"));
    }
}