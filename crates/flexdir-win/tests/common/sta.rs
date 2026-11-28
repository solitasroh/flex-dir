//! Runs a closure on an STA worker, the apartment production uses, under a time limit.
use std::num::NonZeroUsize;
use std::time::Duration;

use flexdir_win::sta::StaPool;
use flexdir_win::Cancel;

pub fn on_sta<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> T {
    super::limit::within(limit, move || {
        let pool = StaPool::new(NonZeroUsize::MIN, "test");
        pool.run(Cancel::new(), f).unwrap().wait().unwrap()
    })
}
