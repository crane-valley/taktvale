use super::{MAX_PACKETS, Result};

pub(super) struct Link<T> {
    pending: Vec<(u32, T)>,
    state: u32,
    pub(super) lost: u32,
    pub(super) copies: u32,
    pub(super) reordered: u32,
}

impl<T: Clone> Link<T> {
    pub(super) fn new(seed: u32) -> Self {
        Self {
            pending: Vec::new(),
            state: seed,
            lost: 0,
            copies: 0,
            reordered: 0,
        }
    }
    fn draw(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(1664525).wrapping_add(1013904223);
        self.state >> 8
    }
    pub(super) fn send(&mut self, now: u32, rtt: u32, loss: u32, value: T) -> Result<()> {
        if self.draw() % 100 < loss {
            self.lost += 1;
            return Ok(());
        }
        let ms = (rtt / 2 + self.draw() % 41).saturating_sub(20);
        let due = now + (ms * 60).div_ceil(1000);
        if self.pending.len() + 2 > MAX_PACKETS {
            return Err("Link saturated".into());
        }
        if self.pending.iter().any(|(t, _)| *t > due) {
            self.reordered += 1;
        }
        if self.draw().is_multiple_of(10) {
            self.copies += 1;
            self.pending.push((due + 1, value.clone()));
        }
        self.pending.push((due, value));
        Ok(())
    }
    pub(super) fn receive(&mut self, now: u32) -> Vec<T> {
        let mut delivered = Vec::new();
        self.pending.retain(|(due, value)| {
            if *due <= now {
                delivered.push(value.clone());
                false
            } else {
                true
            }
        });
        delivered
    }
}
