use super::*;
use sha2::{Digest, Sha256};

/// Bounded summary over every committed command, state and event.
/// Timing and optional contact diagnostics stay outside the digest.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Summary {
    pub ticks: u32,
    pub player_hits: u32,
    pub boss_hits: u32,
    pub crown_hits: u32,
    pub simultaneous: u32,
    pub dodges: u32,
    pub down: u32,
    pub returns: u32,
    pub departures: u32,
    pub rejoins: u32,
    pub defeats: u32,
    pub awards: [u32; PLAYERS],
    pub first_contact: Option<u32>,
    pub first_incoming: Option<u32>,
    pub first_group: Option<u32>,
    pub first_defeat: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub phases: Vec<PhaseCount>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PhaseCount {
    pub phase: u8,
    pub first_tick: u32,
    pub first_round: u32,
    pub entry_hp: u32,
    pub first_slot: u32,
    pub casts_by_slot: [u32; MAX_MOVES],
}
pub struct Transcript {
    chain: Sha256,
    scratch: Vec<u8>,
    summary: Summary,
}
impl Transcript {
    pub fn new(hunt: &Hunt) -> Self {
        let mut chain = Sha256::new();
        chain.update(b"taktvale/bellback/1\0");
        chain.update(hunt.script.digest());
        chain.update(serde_json::to_vec(hunt.state()).unwrap());
        Self {
            chain,
            scratch: Vec::with_capacity(4096),
            summary: Summary::default(),
        }
    }
    pub fn add(&mut self, orders: Orders, state: &State, events: &Events) {
        let row = &mut self.summary;
        let tick = state.tick - 1;
        row.ticks += 1;
        if let (Some(rotation), Some(cast)) = (state.boss.rotation, state.boss.cast)
            && cast.start == tick
            && cast.index < MAX_MOVES as u32
        {
            let phase = rotation.phase;
            let i = row
                .phases
                .iter()
                .position(|p| p.phase == phase)
                .unwrap_or_else(|| {
                    row.phases.push(PhaseCount {
                        phase,
                        first_tick: tick,
                        first_round: state.round,
                        entry_hp: rotation.entry_hp,
                        first_slot: cast.index,
                        casts_by_slot: [0; MAX_MOVES],
                    });
                    row.phases.len() - 1
                });
            row.phases[i].casts_by_slot[cast.index as usize] += 1;
        }
        let mut outgoing = 0;
        for hit in &events.strikes {
            if hit.target == ADVERSARY {
                row.first_contact.get_or_insert(tick);
                row.player_hits += 1;
                outgoing += 1;
                row.crown_hits += u32::from(hit.zone == Zone::Crown);
            } else {
                row.first_incoming.get_or_insert(tick);
                row.boss_hits += 1;
            }
        }
        if outgoing > 1 {
            row.simultaneous += 1;
            row.first_group.get_or_insert(tick);
        }
        row.dodges += events.dodges.len() as u32;
        row.down += events.down.len() as u32;
        row.returns += events.stood.len() as u32;
        row.departures += events.departed.len() as u32;
        row.rejoins += events.joined.len() as u32;
        if events.defeat {
            row.defeats += 1;
            row.first_defeat.get_or_insert(tick);
        }
        for reward in &events.rewards {
            row.awards[reward.slot as usize] += 1;
        }
        self.scratch.clear();
        serde_json::to_writer(&mut self.scratch, &(orders, state, events)).unwrap();
        self.chain.update((self.scratch.len() as u32).to_le_bytes());
        self.chain.update(&self.scratch);
    }
    pub fn fingerprint(&self) -> [u8; 32] {
        self.chain.clone().finalize().into()
    }
    pub fn digest(&self) -> String {
        format!("{:x}", self.chain.clone().finalize())
    }
    pub fn summary(&self) -> &Summary {
        &self.summary
    }
}
