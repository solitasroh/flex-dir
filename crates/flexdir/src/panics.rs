//! A panic turned into data, for the two places that must outlive one: a reducer step and an
//! executor job.
use std::any::Any;
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Once;

thread_local! {
    /// Where this thread's last panic started, until `located` takes it.
    static STARTED_AT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// From now on a panic's source line is kept for `located`: the payload alone does not say
/// where it happened, and `error.log` is read by someone who has only that entry.
pub(crate) fn remember_where() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let earlier = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let at = info
                .location()
                .map(|l| format!("{}:{}", l.file(), l.line()));
            STARTED_AT.with(|started| *started.borrow_mut() = at);
            earlier(info);
        }));
    });
}

/// Runs `f`; a panic becomes its message.
pub(crate) fn guarded<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|payload| text(payload.as_ref()))
}

/// `guarded`, with the panic's source line after its message when `remember_where` kept it,
/// laid out like a stack frame of the entries `error.log` already holds.
pub(crate) fn located<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    guarded(f).map_err(
        |what| match STARTED_AT.with(|started| started.borrow_mut().take()) {
            Some(at) => format!("{what}\r\n   at {at}"),
            None => what,
        },
    )
}

fn text(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{guarded, located, remember_where};

    #[test]
    fn a_panic_becomes_its_message() {
        assert_eq!(guarded(|| 7), Ok(7));
        assert_eq!(
            guarded(|| -> u8 { panic!("boom {}", 1) }),
            Err("boom 1".into())
        );
        assert_eq!(
            guarded(|| -> u8 { std::panic::panic_any(3u8) }),
            Err("panic".into())
        );
    }

    #[test]
    fn a_located_panic_names_the_line_it_started_at() {
        remember_where();
        let line = line!() + 1;
        let caught = located(|| -> u8 { panic!("boom {}", 1) });
        assert_eq!(caught, Err(format!("boom 1\r\n   at {}:{line}", file!())));
        assert_eq!(located(|| 7), Ok(7));
    }
}
