//! The one live translation worker, replaced one model switch at a time.
//!
//! Menu changes can arrive faster than a worker stops (it finishes its block and drops its model
//! first). Switches are serialized and each reads the wanted model only once it holds the switch,
//! so there is never more than one model in memory and the last menu choice wins.

use std::sync::Mutex;

pub struct WorkerSlot<M, W> {
    current: Mutex<Option<(M, W)>>,
    /// Held for a whole switch; true once the app is quitting (no new workers after that).
    switching: Mutex<bool>,
}

impl<M: Copy + PartialEq, W> WorkerSlot<M, W> {
    pub fn new(model: M, worker: W) -> Self {
        Self { current: Mutex::new(Some((model, worker))), switching: Mutex::new(false) }
    }

    /// Look at the live worker (None while a switch is replacing it).
    pub fn with<R>(&self, f: impl FnOnce(Option<&W>) -> R) -> R {
        f(self.current.lock().unwrap().as_ref().map(|(_, w)| w))
    }

    /// Replace the worker with one for `wanted()`, unless it already runs that model. Waits for a
    /// switch in progress; `stop` must release the old worker before `spawn` starts the new one.
    /// Returns whether a new worker was installed.
    pub fn switch(&self, wanted: impl FnOnce() -> M, stop: impl FnOnce(W), spawn: impl FnOnce(M) -> W) -> bool {
        let closed = self.switching.lock().unwrap();
        if *closed {
            return false;
        }
        let model = wanted();
        let old = {
            let mut cur = self.current.lock().unwrap();
            if cur.as_ref().is_some_and(|(m, _)| *m == model) {
                return false;
            }
            cur.take()
        };
        // Not holding `current` while the old worker winds down: readers see None meanwhile.
        if let Some((_, w)) = old {
            stop(w);
        }
        let fresh = spawn(model);
        *self.current.lock().unwrap() = Some((model, fresh));
        true
    }

    /// Quit: wait for a switch in progress, then stop the live worker.
    pub fn shutdown(&self, stop: impl FnOnce(W)) {
        let mut closed = self.switching.lock().unwrap();
        *closed = true;
        let last = self.current.lock().unwrap().take();
        if let Some((_, w)) = last {
            stop(w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
    use std::time::Duration;

    /// Counts live workers and remembers the most that were ever alive at once.
    #[derive(Default)]
    struct Live {
        now: AtomicUsize,
        max: AtomicUsize,
    }
    impl Live {
        fn spawn(&self, m: u32) -> u32 {
            let n = self.now.fetch_add(1, SeqCst) + 1;
            self.max.fetch_max(n, SeqCst);
            m
        }
        fn stop(&self) {
            std::thread::sleep(Duration::from_millis(50)); // the old worker finishes its block
            self.now.fetch_sub(1, SeqCst);
        }
    }

    #[test]
    fn quick_switches_never_hold_two_models_and_the_last_choice_wins() {
        let live = Arc::new(Live::default());
        let slot = Arc::new(WorkerSlot::new(4, live.spawn(4)));
        let wanted = Arc::new(AtomicU32::new(4));
        let handles: Vec<_> = [12, 4, 12].into_iter().map(|m| {
            wanted.store(m, SeqCst);
            let (slot, live, wanted) = (slot.clone(), live.clone(), wanted.clone());
            let h = std::thread::spawn(move || {
                slot.switch(|| wanted.load(SeqCst), |_| live.stop(), |m| live.spawn(m));
            });
            std::thread::sleep(Duration::from_millis(10));
            h
        }).collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(live.max.load(SeqCst), 1, "two models were in memory at once");
        assert_eq!(slot.with(|w| w.copied()), Some(12));
        assert_eq!(live.now.load(SeqCst), 1);
    }

    #[test]
    fn switching_to_the_running_model_is_a_no_op() {
        let slot = WorkerSlot::new(4, 4);
        assert!(!slot.switch(|| 4, |_| panic!("stopped"), |_| panic!("spawned")));
    }

    #[test]
    fn shutdown_waits_for_a_switch_in_progress_and_stops_the_new_worker() {
        let live = Arc::new(Live::default());
        let slot = Arc::new(WorkerSlot::new(4, live.spawn(4)));
        let (s, l) = (slot.clone(), live.clone());
        let switching = std::thread::spawn(move || {
            s.switch(|| 12, |_| l.stop(), |m| l.spawn(m));
        });
        std::thread::sleep(Duration::from_millis(10));
        slot.shutdown(|_| live.stop());
        switching.join().unwrap();
        assert_eq!(live.now.load(SeqCst), 0, "a worker outlived Quit");
    }
}
