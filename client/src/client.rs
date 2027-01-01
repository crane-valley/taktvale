use crate::Wait;
use std::{
    io,
    os::windows::io::AsHandle,
    time::{Duration, Instant},
};
use taktvale_shell::{Event, Shell as _, beat::Beat, input::Input};
use taktvale_windows::{
    player::{
        Controllers,
        pad::{self, Family},
    },
    window::{self, Config, Shell, Wake, Window},
};

/// What a game gets for one frame.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub input: Input,
    /// Whose names the prompts show, `None` without a pad. It stays the same
    /// while the window is not active.
    pub family: Option<Family>,
    /// At rest while the window is not active.
    pub pad: pad::State,
    /// Since the last frame, however long that was.
    pub step: Duration,
}

pub struct Client<'s, 'w> {
    /// Which pads count, for a setting of the player.
    pub pads: pad::Input,
    shell: &'s mut Shell<'w>,
    window: Window<'w>,
    controllers: Controllers,
    family: Option<Family>,
    input: Input,
    beat: Beat,
    last: Instant,
}

impl<'w> Client<'_, 'w> {
    pub fn window(&self) -> Window<'w> {
        self.window
    }
    /// Whether pads are read that no driver has translated, such as a DualSense.
    pub fn native_pads(&self) -> bool {
        self.controllers.raw_available()
    }
    /// Reads assets and names the folder of the player's files.
    pub fn shell(&self) -> &Shell<'w> {
        self.shell
    }

    fn hear(&mut self, event: Event<Window<'w>>) {
        if matches!(event, Event::Active(false)) {
            self.controllers.reset()
        }
        self.input.hear(event)
    }

    /// Waits as `Screen::wait` says and for a limit of frames in a second, and
    /// takes the input after that. A stop of the window ends every wait.
    pub fn frame(&mut self, wait: Wait, rate: Option<u16>) -> Frame {
        let ready = wait.ready.as_ref().map(|r| r.as_handle());
        let until = Instant::now() + wait.rest;
        while !self.input.stop {
            let left = until.saturating_duration_since(Instant::now());
            match self.shell.next_or(ready, Some(left)) {
                Wake::Event(event) => self.hear(event),
                _ => break,
            }
        }
        while !self.input.stop
            && let Some(due) = self.beat.due(rate)
            && let Some(left) = due.checked_duration_since(Instant::now())
        {
            if let Some(event) = self.shell.next(Some(left)) {
                self.hear(event)
            }
        }
        let now = Instant::now();
        self.beat.began(now, rate);
        let input = self.input.take();
        let mut pad = pad::State::default();
        if input.active {
            (self.family, pad) = self.controllers.sample(now, self.pads)
        }
        Frame {
            input,
            family: self.family,
            pad,
            step: now - std::mem::replace(&mut self.last, now),
        }
    }
}

/// Opens the window and runs the game on a thread of its own. The window closes
/// when the game returns. Save inside of the closure, as `window::run` says.
pub fn run<T: Send>(
    config: &Config,
    game: impl for<'w> FnOnce(&mut Client<'_, 'w>) -> T + Send,
) -> io::Result<T> {
    window::run(config, |shell| {
        let (mut input, mut shown) = (Input::default(), None);
        let window = loop {
            let event = shell.next(None);
            if let Some(Event::Shown(window)) = event {
                shown = Some(window)
            }
            event.into_iter().for_each(|e| input.hear(e));
            if let Some(window) = shown
                && (input.stop || input.hidden || input.size != [0; 2])
            {
                break window;
            }
        };
        game(&mut Client {
            pads: pad::Input::default(),
            shell,
            window,
            controllers: Controllers::open(),
            family: None,
            input,
            beat: Beat::default(),
            last: Instant::now(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config {
            title: "taktvale client test".into(),
            size: window::Size::Pixels([320, 200]),
            full: false,
            activate: false,
            assets: std::env::temp_dir(),
            folder: std::env::temp_dir(),
        }
    }
    fn soon() -> Wait {
        Wait {
            ready: None,
            rest: Duration::from_millis(5),
        }
    }

    #[test]
    fn a_game_sees_its_window_change_from_frame_to_frame() {
        run(&config(), |client| {
            assert_eq!(client.frame(soon(), None).input.size, [320, 200]);
            let window = client.window();
            let mut until = |what: &str, met: &dyn Fn(&Input) -> bool| {
                let start = Instant::now();
                while !met(&client.frame(soon(), None).input) {
                    assert!(start.elapsed() < Duration::from_secs(5), "never {what}")
                }
            };
            taktvale_hand::resize(&window, [400, 300]).unwrap();
            until("larger", &|i| i.size == [400, 300]);
            taktvale_hand::minimise(&window).unwrap();
            until("hidden", &|i| i.hidden && i.size == [400, 300]);
            taktvale_hand::restore(&window).unwrap();
            until("back", &|i| !i.hidden)
        })
        .unwrap()
    }

    #[test]
    fn a_limit_of_frames_holds_without_a_display() {
        let took = run(&config(), |client| {
            client.frame(Wait::default(), Some(100));
            let start = Instant::now();
            let steps = [(); 20].map(|()| client.frame(Wait::default(), Some(100)).step);
            assert!(steps.iter().sum::<Duration>() <= start.elapsed() + steps[0]);
            start.elapsed()
        });
        assert!(took.unwrap() >= Duration::from_millis(195))
    }
}
