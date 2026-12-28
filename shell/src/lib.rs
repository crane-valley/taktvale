use std::{io, path::Path, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event<W> {
    Shown(W),
    /// The system takes the window. Whatever draws into it has to let go before
    /// the next call of `next`, which answers this event.
    Gone,
    /// In pixels, `[0, 0]` while the window is minimised.
    Resized([u32; 2]),
    Active(bool),
    Stop,
}

pub trait Shell {
    type Window;

    fn next(&mut self, wait: Option<Duration>) -> Option<Event<Self::Window>>;
    fn read(&self, name: &str) -> io::Result<Vec<u8>>;
    fn folder(&self) -> &Path;
}
