use anyhow::{Result, ensure};
use std::path::{Path, PathBuf};
use taktvale_room::{Board, Client, SPAWN, State, fixture};

pub const WINDOW: usize = 12;
const LIMIT: usize = 1_000_000;

pub fn garden() -> Board {
    let rows = [
        "################",
        "#...##.....#...#",
        "#..........#...#",
        "#...##..##...#.#",
        "##..##..###..#.#",
        "#.......#......#",
        "#..#..#....##..#",
        "#..#..###..##..#",
        "#..S....#......#",
        "#....#.....#.E.#",
        "#....##...##...#",
        "################",
    ];
    std::array::from_fn(|i| match rows[i / 16].as_bytes()[i % 16] {
        b'#' => 1,
        b'S' => 2,
        b'E' => 3,
        _ => 0,
    })
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: u8,
    pub state: State,
    pub events: [u8; 2],
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Paused,
    Playing,
    Replay,
}
#[derive(Clone, Copy, Debug)]
pub enum Action {
    Toggle,
    Tick(u8),
    Step(u8),
    Select(i32),
    Edit(u8),
    Confirm,
    Replay,
    Reset,
    Example,
    Retry,
    Discard,
}

#[derive(Clone)]
pub struct View {
    pub map: Board,
    pub state: State,
    pub rows: Vec<Row>,
    pub pending: usize,
    pub selected: usize,
    pub previous: Vec<Row>,
    pub mode: Mode,
    pub failed: bool,
    pub demo: bool,
}
impl View {
    pub fn changed(&self, i: usize) -> bool {
        self.previous
            .get(i)
            .is_some_and(|r| Some(r) != self.rows.get(i))
    }
}

use sha2::{Digest, Sha256};

#[derive(Default)]
struct Trace {
    recent: Vec<Row>,
    hash: Sha256,
}
impl Trace {
    fn record(&mut self, row: Row) {
        self.hash.update([row.key]);
        self.hash.update(row.state.encode());
        self.hash.update(row.events);
        if self.recent.len() == WINDOW {
            self.recent.remove(0);
        }
        self.recent.push(row);
    }
}
struct Playback {
    client: Client,
    trace: Trace,
}
pub struct Session {
    path: PathBuf,
    client: Client,
    log: Vec<u8>,
    trace: Trace,
    playback: Option<Playback>,
    mode: Mode,
    selected: usize,
    previous: Vec<Row>,
    failed: Option<Action>,
    demo: bool,
}
impl Session {
    pub fn new(path: &Path, demo: bool) -> Self {
        let map = if demo { fixture() } else { garden() };
        Self {
            path: path.into(),
            client: Client::new(path, map, SPAWN),
            log: vec![],
            trace: Trace::default(),
            playback: None,
            mode: Mode::Paused,
            selected: 0,
            previous: vec![],
            failed: None,
            demo,
        }
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn view(&self) -> View {
        let (state, rows) = if let Some(pb) = &self.playback {
            (pb.client.history.state(), pb.trace.recent.clone())
        } else {
            let entries = self.client.history.entries();
            let skip = (self.trace.recent.len() + entries.len()).saturating_sub(WINDOW);
            let mut rows = self.trace.recent[skip..].to_vec();
            rows.extend(entries.iter().map(|e| Row {
                key: e.input,
                state: e.state,
                events: e.events,
            }));
            (self.client.history.state(), rows)
        };
        View {
            map: *self.client.board(),
            state,
            rows,
            pending: self.client.history.entries().len(),
            selected: self.selected,
            previous: self.previous.clone(),
            mode: self.mode,
            failed: self.failed.is_some(),
            demo: self.demo,
        }
    }
    fn confirm(&mut self) -> Result<Vec<[u8; 2]>> {
        let rows = self.client.history.entries().to_vec();
        let confirmed = self.client.confirm()?;
        self.previous.clear();
        for e in rows {
            self.log.push(e.input);
            self.trace.record(Row {
                key: e.input,
                state: e.state,
                events: e.events,
            });
        }
        Ok(confirmed
            .into_iter()
            .filter_map(|(_, e)| (e != [0, 0]).then_some(e))
            .collect())
    }
    pub fn act(&mut self, action: Action) -> Result<Vec<[u8; 2]>> {
        if matches!(action, Action::Reset) {
            *self = Self::new(&self.path, false);
            return Ok(vec![]);
        }
        let action = if let Some(old) = self.failed {
            match action {
                Action::Retry | Action::Discard => {
                    let _ = self.client.history.discard();
                    self.playback = None;
                    self.failed = None;
                    if matches!(action, Action::Discard) {
                        return Ok(vec![]);
                    }
                    old
                }
                _ => return Ok(vec![]),
            }
        } else {
            action
        };
        let result = self.apply(action);
        if result.is_err() {
            self.failed = Some(if self.playback.is_some() {
                Action::Replay
            } else {
                action
            });
            self.mode = Mode::Paused;
        }
        result
    }
    fn apply(&mut self, action: Action) -> Result<Vec<[u8; 2]>> {
        let n = self.client.history.entries().len();
        match action {
            Action::Example => {
                *self = Self::new(&self.path, true);
                self.client
                    .append(&[0x12, 0x12, 0x12, 0x12, 0x12, 0, 0, 0, 0, 0, 0, 0])?;

                self.selected = 3;
            }
            Action::Replay if n == 0 && !self.log.is_empty() => {
                self.previous.clear();
                self.playback = Some(Playback {
                    client: Client::new(&self.path, *self.client.board(), SPAWN),
                    trace: Trace::default(),
                });
                self.mode = Mode::Replay;
            }
            Action::Toggle if self.playback.is_some() => {
                self.mode = if self.mode == Mode::Replay {
                    Mode::Paused
                } else {
                    Mode::Replay
                };
            }
            Action::Toggle
                if n == 0 && !self.client.history.state().done && self.log.len() < LIMIT =>
            {
                self.mode = if self.mode == Mode::Playing {
                    Mode::Paused
                } else {
                    Mode::Playing
                };
            }
            Action::Tick(_) | Action::Step(_) if self.playback.is_some() => {
                let pb = self.playback.as_mut().unwrap();
                let i = pb.client.history.cursor() as usize;
                let key = self.log[i];
                pb.client.append(&[key])?;
                let got = &pb.client.history.entries()[0];
                pb.trace.record(Row {
                    key,
                    state: got.state,
                    events: got.events,
                });
                pb.client.confirm()?;
                if i + 1 == self.log.len() {
                    ensure!(
                        pb.trace.hash.clone().finalize() == self.trace.hash.clone().finalize(),
                        "Replay diverged"
                    );
                    self.mode = Mode::Paused;
                    self.playback = None;
                }
            }
            Action::Step(key) | Action::Tick(key)
                if n < WINDOW
                    && self.log.len() + n < LIMIT
                    && !self.client.history.state().done =>
            {
                let live = matches!(action, Action::Tick(_));
                self.client.append(&[key])?;
                self.previous.clear();

                self.selected = n;
                if !live || self.client.history.state().done || self.log.len() + n + 1 == LIMIT {
                    self.mode = Mode::Paused;
                }
                if live {
                    return self.confirm();
                }
            }
            Action::Select(delta) if n > 0 => {
                self.selected = (self.selected as i32 + delta).rem_euclid(n as i32) as usize
            }
            Action::Edit(key) if n > 0 => {
                let old = self.view().rows;
                self.client
                    .edit(self.client.history.first() + self.selected as u32, key)?;
                self.previous = old;
            }
            Action::Confirm if n > 0 => return self.confirm(),
            _ => (),
        }
        Ok(vec![])
    }
}

#[derive(Default)]
pub struct Clock {
    phase: u128,
}
impl Clock {
    pub fn advance(&mut self, ns: u128) -> usize {
        self.phase += ns * 60;
        let ticks = self.phase / 1_000_000_000;
        self.phase %= 1_000_000_000;
        ticks as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_tick_rate() {
        for rate in [30, 60, 144] {
            let mut clock = Clock::default();
            let mut count = 0;
            for i in 1..=rate * 10 {
                count += clock.advance(i * 1_000_000_000 / rate - (i - 1) * 1_000_000_000 / rate);
            }
            assert_eq!(count, 600);
        }
    }
}
