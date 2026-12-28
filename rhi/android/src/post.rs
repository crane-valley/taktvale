use std::{
    collections::VecDeque,
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use taktvale_shell::Event;

struct State<W> {
    queue: VecDeque<Event<W>>,
    /// From the moment the game hears `Shown` until it answers `Gone`.
    holds: bool,
    /// The last event was `Gone`, so the next question is its answer.
    asked: bool,
    over: bool,
}

pub struct Post<W> {
    state: Mutex<State<W>>,
    changed: Condvar,
}

impl<W> Post<W> {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State {
                queue: VecDeque::new(),
                holds: false,
                asked: false,
                over: false,
            }),
            changed: Condvar::new(),
        }
    }
    fn lock(&self) -> MutexGuard<'_, State<W>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn send(&self, event: Event<W>) {
        let mut state = self.lock();
        match (state.queue.back_mut(), event) {
            (Some(Event::Resized(last)), Event::Resized(size)) => *last = size,
            (_, event) => state.queue.push_back(event),
        }
        self.changed.notify_all()
    }
    /// Returns when the game has let go of its window.
    pub fn take_window(&self) {
        let mut state = self.lock();
        state.queue.retain(|e| !matches!(e, Event::Shown(_)));
        if !state.holds {
            return;
        }
        state.queue.push_back(Event::Gone);
        self.changed.notify_all();
        let held = |s: &mut State<W>| s.holds && !s.over;
        let let_go = self.changed.wait_while(state, held);
        drop(let_go.unwrap_or_else(PoisonError::into_inner))
    }

    pub fn next(&self, wait: Option<Duration>) -> Option<Event<W>> {
        let until = wait.map(|w| Instant::now() + w);
        let mut state = self.lock();
        if std::mem::take(&mut state.asked) {
            state.holds = false;
            self.changed.notify_all()
        }
        loop {
            if let Some(event) = state.queue.pop_front() {
                match event {
                    Event::Shown(_) => state.holds = true,
                    Event::Gone => state.asked = true,
                    _ => {}
                }
                return Some(event);
            }
            state = match until.map(|u| u.saturating_duration_since(Instant::now())) {
                Some(Duration::ZERO) => return None,
                Some(left) => {
                    let woken = self.changed.wait_timeout(state, left);
                    woken.unwrap_or_else(PoisonError::into_inner).0
                }
                None => {
                    let woken = self.changed.wait(state);
                    woken.unwrap_or_else(PoisonError::into_inner)
                }
            }
        }
    }
    pub fn end(&self) {
        self.lock().over = true;
        self.changed.notify_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        thread::{scope, sleep},
    };

    const SOON: Duration = Duration::from_millis(30);
    const NOW: Option<Duration> = Some(Duration::ZERO);

    #[test]
    fn a_window_goes_only_after_the_next_question() {
        let (post, gone) = (Post::new(), AtomicBool::new(false));
        post.send(Event::Shown(7));
        assert_eq!(post.next(NOW), Some(Event::Shown(7)));
        scope(|s| {
            s.spawn(|| {
                post.take_window();
                gone.store(true, Ordering::SeqCst)
            });
            assert_eq!(post.next(None), Some(Event::Gone));
            sleep(SOON);
            assert!(!gone.load(Ordering::SeqCst), "taken while the game drew");
            assert_eq!(post.next(NOW), None)
        });
        assert!(gone.load(Ordering::SeqCst))
    }

    #[test]
    fn a_window_that_the_game_never_saw_goes_at_once() {
        let post = Post::new();
        post.send(Event::Shown(1));
        post.send(Event::Active(true));
        post.take_window();
        post.send(Event::Shown(2));
        assert_eq!(post.next(NOW), Some(Event::Active(true)));
        assert_eq!(post.next(NOW), Some(Event::Shown(2)));
        assert_eq!(post.next(NOW), None)
    }

    #[test]
    fn a_game_that_ends_lets_go_of_its_window() {
        let post = Post::new();
        post.send(Event::Shown(1));
        post.next(NOW);
        scope(|s| {
            s.spawn(|| post.take_window());
            assert_eq!(post.next(None), Some(Event::Gone));
            post.end()
        })
    }

    #[test]
    fn only_the_last_size_waits_for_the_game() {
        let post = Post::<()>::new();
        for n in 1..5 {
            post.send(Event::Resized([n; 2]))
        }
        post.send(Event::Stop);
        assert_eq!(post.next(NOW), Some(Event::Resized([4; 2])));
        assert_eq!(post.next(NOW), Some(Event::Stop))
    }
}
