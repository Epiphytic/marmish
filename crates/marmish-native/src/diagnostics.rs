//! Opt-in finite diagnostics. Never accepts provider text, keys or payloads.
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
    let _ = writeln!(
        std::io::stderr().lock(),
        "{}",
        serde_json::json!({"schema":1,"event":"context","platform":std::env::consts::OS,"architecture":std::env::consts::ARCH,"version":env!("CARGO_PKG_VERSION")})
    );
}

#[cfg(test)]
thread_local! {
    static CAPTURE: std::cell::RefCell<Option<Vec<(&'static str, &'static str)>>> = const {
        std::cell::RefCell::new(None)
    };
}

#[cfg(test)]
pub(crate) fn capture_events<R>(f: impl FnOnce() -> R) -> (R, Vec<(&'static str, &'static str)>) {
    CAPTURE.with_borrow_mut(|capture| assert!(capture.replace(Vec::new()).is_none()));
    let result = f();
    (result, CAPTURE.with_borrow_mut(Option::take).unwrap())
}

pub fn event(stage: &'static str, category: &'static str) {
    #[cfg(test)]
    CAPTURE.with_borrow_mut(|capture| {
        if let Some(events) = capture {
            events.push((stage, category));
        }
    });
    if ENABLED.load(Ordering::Relaxed) {
        let _ = writeln!(
            std::io::stderr().lock(),
            "{}",
            serde_json::json!({"schema":1,"event":"diagnostic","stage":stage,"category":category})
        );
    }
}

pub fn stage(current: &mut &'static str, value: &'static str) {
    *current = value;
    event(value, "begin");
}
