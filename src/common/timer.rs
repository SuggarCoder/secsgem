//! Cancellable one-shot timer.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// One-shot timer running a function in a background thread after a delay, unless cancelled.
#[derive(Debug, Clone)]
pub struct Timer {
    state: Arc<(Mutex<bool>, Condvar)>,
}

impl Timer {
    /// Start a timer.
    pub fn start(delay: Duration, name: &str, function: impl FnOnce() + Send + 'static) -> Self {
        let state = Arc::new((Mutex::new(false), Condvar::new()));
        let thread_state = state.clone();

        let spawn = std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                let (lock, condition) = &*thread_state;
                let deadline = Instant::now() + delay;
                let mut cancelled = lock.lock().expect("timer lock");
                while !*cancelled {
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    cancelled = condition
                        .wait_timeout(cancelled, deadline - now)
                        .expect("timer lock")
                        .0;
                }
                if *cancelled {
                    return;
                }
                drop(cancelled);
                function();
            });

        if let Err(err) = spawn {
            log::error!("failed to start timer thread {name}: {err}");
        }

        Self { state }
    }

    /// Start a timer with a delay in seconds.
    pub fn start_secs(delay: f64, name: &str, function: impl FnOnce() + Send + 'static) -> Self {
        Self::start(Duration::from_secs_f64(delay.max(0.0)), name, function)
    }

    /// Cancel the timer.
    pub fn cancel(&self) {
        let (lock, condition) = &*self.state;
        *lock.lock().expect("timer lock") = true;
        condition.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn timer_fires_and_cancels() {
        let fired = Arc::new(AtomicBool::new(false));
        let f = fired.clone();
        let _timer = Timer::start(Duration::from_millis(10), "t1", move || {
            f.store(true, Ordering::SeqCst)
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(fired.load(Ordering::SeqCst));

        let fired = Arc::new(AtomicBool::new(false));
        let f = fired.clone();
        let timer = Timer::start(Duration::from_millis(50), "t2", move || {
            f.store(true, Ordering::SeqCst)
        });
        timer.cancel();
        std::thread::sleep(Duration::from_millis(100));
        assert!(!fired.load(Ordering::SeqCst));
    }
}
