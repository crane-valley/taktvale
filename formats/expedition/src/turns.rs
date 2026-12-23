//! Three bytes per four-seat turn, or five bytes per maximal run.
use crate::{Result, record::Reader};
use taktvale_action::frontier::{Commands, Save, crew::Turn};

pub(crate) const DENSE: u8 = 0;
pub(crate) const RUNS: u8 = 1;

fn packed(save: &Save, tick: u32) -> Result<[u8; 3]> {
    let [a, b, c, _] = Turn {
        commands: save.at(tick)?,
        players: 0,
    }
    .encode()
    .map_err(|_| "invalid_turn")?;
    Ok([a, b, c])
}

pub(crate) fn write(save: &Save, out: &mut Vec<u8>) -> Result<u8> {
    let start = out.len();
    let dense = 3 * save.tick as usize;
    let mut tick = 0;
    while tick < save.tick {
        if out.len() - start + 5 >= dense {
            out.truncate(start);
            out.reserve_exact(dense);
            for t in 0..save.tick {
                out.extend(packed(save, t)?);
            }
            return Ok(DENSE);
        }
        // The verified save uses one canonical byte per seat. Only map a run's first turn.
        let first = tick;
        let row = packed(save, first)?;
        tick += 1;
        while tick < save.tick
            && save.lanes.iter().all(|lane| {
                let b = lane.as_bytes();
                b.get(tick as usize) == b.get(first as usize)
            })
        {
            tick += 1;
        }
        out.extend(row);
        let n = u16::try_from(tick - first).map_err(|_| "turn_count")?;
        out.extend(n.to_le_bytes());
    }
    Ok(if dense == 0 { DENSE } else { RUNS })
}

pub(crate) struct Turns<'a> {
    pub bytes: &'a [u8],
    pub count: u32,
    pub encoding: u8,
}

impl Turns<'_> {
    pub fn validate(&self) -> Result<()> {
        let raw = 3 * self.count as usize;
        let stride = match self.encoding {
            DENSE if self.bytes.len() == raw => 3,
            RUNS if self.bytes.len() < raw && self.bytes.len().is_multiple_of(5) => 5,
            _ => return Err("turn_encoding"),
        };
        let mut last = None;
        let mut runs = 0;
        let mut turns = 0u32;
        for row in self.bytes.chunks_exact(stride) {
            let cmd = &row[..3];
            if last == Some(cmd) {
                if stride == 5 {
                    return Err("split_run");
                }
            } else {
                runs += 1;
                last = Some(cmd);
            }
            let n = if stride == 3 {
                1
            } else {
                u16::from_le_bytes([row[3], row[4]])
            };
            if n == 0 {
                return Err("empty_run");
            }
            turns = turns.checked_add(u32::from(n)).ok_or("turn_count")?;
            if turns > self.count {
                return Err("turn_count");
            }
            Turn::decode([cmd[0], cmd[1], cmd[2], 0]).map_err(|_| "invalid_turn")?;
        }
        if turns != self.count {
            return Err("turn_count");
        }
        if stride == 3 && runs * 5 < raw {
            return Err("turn_encoding");
        }
        Ok(())
    }

    pub fn play(&self, mut apply: impl FnMut(Commands) -> Result<()>) -> Result<()> {
        let mut r = Reader(self.bytes);
        while !r.0.is_empty() {
            let [a, b, c] = r.array()?;
            let row = Turn::decode([a, b, c, 0]).map_err(|_| "invalid_turn")?;
            let len = if self.encoding == RUNS { r.word()? } else { 1 };
            for _ in 0..len {
                apply(row.commands)?;
            }
        }
        Ok(())
    }
}
