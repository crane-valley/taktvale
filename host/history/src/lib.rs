//! Bounded provisional history. Only confirmation publishes events.
#![forbid(unsafe_code)]

pub const WINDOW: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Busy,
    Range,
    Exhausted,
    Rejected,
    Paused,
    Stale,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Busy => "history is not ready for this operation",
            Self::Range => "tick or trace length is outside the history range",
            Self::Exhausted => "history ticket counter exhausted",
            Self::Rejected => "history proposal rejected",
            Self::Paused => "history proposal is paused",
            Self::Stale => "history ticket is no longer current",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    pub id: u64,
    pub revision: u64,
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry<S, I, E> {
    pub input: I,
    pub state: S,
    pub events: E,
}

struct Proposal<I> {
    offset: usize,
    inputs: Vec<I>,
    ticket: Ticket,
    retry: bool,
    paused: bool,
}

pub struct History<S, I, E> {
    first: u32,
    base: S,
    entries: Vec<Entry<S, I, E>>,
    pending: Option<Proposal<I>>,
    serial: u64,
    generation: u64,
}

impl<S: Copy, I: Copy, E> History<S, I, E> {
    pub fn new(first: u32, base: S) -> Self {
        Self {
            first,
            base,
            entries: Vec::with_capacity(WINDOW),
            pending: None,
            serial: 0,
            generation: 0,
        }
    }

    pub fn first(&self) -> u32 {
        self.first
    }
    pub fn cursor(&self) -> u32 {
        self.first + self.entries.len() as u32
    }
    pub fn entries(&self) -> &[Entry<S, I, E>] {
        &self.entries
    }
    pub fn state(&self) -> S {
        self.at(self.entries.len())
    }
    fn at(&self, index: usize) -> S {
        if index == 0 {
            self.base
        } else {
            self.entries[index - 1].state
        }
    }
    fn idle(&self) -> Result<(), Error> {
        if self.pending.is_some() {
            Err(Error::Busy)
        } else {
            Ok(())
        }
    }
    fn propose(&mut self, offset: usize, inputs: Vec<I>) -> Result<Ticket, Error> {
        self.serial = self.serial.checked_add(1).ok_or(Error::Exhausted)?;
        let ticket = Ticket {
            id: self.serial,
            revision: self.serial,
            generation: self.generation,
        };
        self.pending = Some(Proposal {
            offset,
            inputs,
            ticket,
            retry: false,
            paused: false,
        });
        Ok(ticket)
    }
    pub fn append(&mut self, inputs: &[I]) -> Result<Ticket, Error> {
        self.idle()?;
        if inputs.is_empty()
            || inputs.len() > WINDOW - self.entries.len()
            || self.cursor().checked_add(inputs.len() as u32).is_none()
        {
            return Err(Error::Range);
        }
        self.propose(self.entries.len(), inputs.to_vec())
    }
    /// Replace one provisional input and replay through the current cursor.
    /// `request` returns the state before `tick` and the entire affected suffix.
    /// The published prefix and the cursor stay fixed.
    ///
    /// ```
    /// use taktvale_history::{Error, History};
    ///
    /// let mut history = History::new(0, 0_i32);
    /// let first = history.append(&[1, 2, 3])?;
    /// history.commit(first, vec![(1, ()), (3, ()), (6, ())])?;
    /// let edit = history.edit(1, -1)?;
    /// let (mut score, inputs) = history.request(edit)?;
    /// assert_eq!((score, inputs), (1, &[-1, 3][..]));
    /// let trace = inputs.iter().map(|step| {
    ///     score += step;
    ///     (score, ())
    /// }).collect();
    /// history.commit(edit, trace)?;
    /// assert_eq!((history.cursor(), history.state()), (3, 3));
    /// history.confirm(2)?;
    /// assert_eq!(history.edit(1, 2), Err(Error::Range));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn edit(&mut self, tick: u32, input: I) -> Result<Ticket, Error> {
        self.idle()?;
        let i = tick.checked_sub(self.first).ok_or(Error::Range)? as usize;
        if i >= self.entries.len() {
            return Err(Error::Range);
        }
        let mut inputs: Vec<_> = self.entries[i..].iter().map(|e| e.input).collect();
        inputs[0] = input;
        self.propose(i, inputs)
    }
    pub fn request(&self, ticket: Ticket) -> Result<(S, &[I]), Error> {
        let p = self.pending.as_ref().ok_or(Error::Stale)?;
        if p.ticket != ticket {
            return Err(Error::Stale);
        }
        if p.paused {
            return Err(Error::Paused);
        }
        Ok((self.at(p.offset), &p.inputs))
    }
    /// The adapter must validate every state and event before handing over the trace.
    pub fn commit(&mut self, ticket: Ticket, trace: Vec<(S, E)>) -> Result<(), Error> {
        if self.request(ticket)?.1.len() != trace.len() {
            return Err(Error::Range);
        }
        let p = self.pending.take().unwrap();
        self.entries.truncate(p.offset);
        self.entries.extend(
            p.inputs
                .into_iter()
                .zip(trace)
                .map(|(input, (state, events))| Entry {
                    input,
                    state,
                    events,
                }),
        );
        Ok(())
    }
    pub fn reject(&mut self, ticket: Ticket) -> Result<(), Error> {
        self.request(ticket)?;
        self.pending = None;
        Ok(())
    }
    /// Call after retiring the failed worker. Never move either history boundary here.
    pub fn failed(&mut self, ticket: Ticket) -> Result<Ticket, Error> {
        self.request(ticket)?;
        let p = self.pending.as_mut().unwrap();
        p.paused = true;
        self.generation = self.generation.checked_add(1).ok_or(Error::Exhausted)?;
        if p.retry {
            return Err(Error::Paused);
        }
        self.restart(true)
    }
    fn restart(&mut self, retry: bool) -> Result<Ticket, Error> {
        let p = self
            .pending
            .as_mut()
            .filter(|p| p.paused)
            .ok_or(Error::Busy)?;
        self.serial = self.serial.checked_add(1).ok_or(Error::Exhausted)?;
        p.ticket.id = self.serial;
        p.ticket.generation = self.generation;
        p.paused = false;
        p.retry = retry;
        Ok(p.ticket)
    }
    pub fn resume(&mut self) -> Result<Ticket, Error> {
        self.restart(false)
    }
    pub fn discard(&mut self) -> Result<(), Error> {
        if !self.pending.as_ref().is_some_and(|p| p.paused) {
            return Err(Error::Busy);
        }
        self.pending = None;
        Ok(())
    }
    pub fn confirm(&mut self, until: u32) -> Result<Vec<(u32, E)>, Error> {
        self.idle()?;
        if !(self.first..=self.cursor()).contains(&until) {
            return Err(Error::Range);
        }
        let n = (until - self.first) as usize;
        self.base = self.at(n);
        let events = (self.first..until)
            .zip(self.entries.drain(..n).map(|e| e.events))
            .collect();
        self.first = until;
        Ok(events)
    }
}
