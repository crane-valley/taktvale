//! Sequential decisions over a replayed electorate. Every participant first
//! learns the prefix that grants it a vote at this exact parent.
mod ledger;
mod network;
mod service;
#[cfg(test)]
mod tests;

pub use service::{create, serve};

use super::{
    Active, Change, Entry, Result, WorldJournal, WorldSave, checksum, invalid,
    replica::{Ballot, Round, Vote, majority},
};
use serde::{Deserialize, Serialize};

type Ticket = Ballot<u8>;
type Acceptance = Vote<u8, Item>;
type Promise = Round<u8, Item>;

const MIN: usize = 3;
const MAX: usize = 7;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Site {
    id: u8,
    port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Edit {
    Add(Site),
    Remove(u8),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Item {
    Play(Entry<u8>),
    Configure {
        parent: String,
        actor: u8,
        edit: Edit,
    },
}

impl Item {
    fn parent(&self) -> &str {
        match self {
            Self::Play(entry) => &entry.parent,
            Self::Configure { parent, .. } => parent,
        }
    }

    fn head(&self) -> String {
        match self {
            Self::Play(entry) => entry.head(),
            Self::Configure { .. } => checksum(b"taktvale-pool-edit-v1\0", self),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    vote: Acceptance,
    witnesses: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Config {
    count: u8,
    epoch: u32,
    active: Vec<Site>,
    retired: Vec<u8>,
}

impl Config {
    fn initial(count: u8, ports: [u16; MIN]) -> Result<Self> {
        let [a, b, c] = ports;
        if !(3..=31).contains(&count) || ports.contains(&0) || a == b || a == c || b == c {
            return Err(invalid("invalid_pool"));
        }
        let active = (1..=3)
            .zip(ports)
            .map(|(id, port)| Site { id, port })
            .collect();
        Ok(Self {
            count,
            epoch: 0,
            active,
            retired: vec![],
        })
    }

    fn site(&self, id: u8) -> Option<Site> {
        self.active.iter().copied().find(|s| s.id == id)
    }

    fn voter(&self, id: u8) -> Result<()> {
        self.site(id)
            .map(|_| ())
            .ok_or_else(|| invalid("not_voter"))
    }

    fn ballot(&self, ballot: Ticket) -> Result<()> {
        if ballot.number == 0 {
            return Err(invalid("invalid_ballot"));
        }
        self.voter(ballot.member)
    }

    fn quorum(&self, witnesses: &[u8]) -> bool {
        majority(self.active.len(), witnesses.len())
            && witnesses.windows(2).all(|w| w[0] < w[1])
            && witnesses.iter().all(|id| self.site(*id).is_some())
    }

    fn validate(&self, decision: &Decision) -> Result<()> {
        self.ballot(decision.vote.ballot)?;
        if !self.quorum(&decision.witnesses)
            || !decision.witnesses.contains(&decision.vote.ballot.member)
        {
            return Err(invalid("invalid_majority"));
        }
        Ok(())
    }

    fn edit(&mut self, edit: &Edit) -> Result<()> {
        match *edit {
            Edit::Add(site) => {
                if self.active.len() >= MAX
                    || !(1..=self.count).contains(&site.id)
                    || self.retired.contains(&site.id)
                    || site.port == 0
                    || self
                        .active
                        .iter()
                        .any(|s| s.id == site.id || s.port == site.port)
                {
                    return Err(invalid("invalid_add"));
                }
                self.active.push(site);
                self.active.sort_by_key(|s| s.id);
            }
            Edit::Remove(id) => {
                if self.active.len() <= MIN || self.site(id).is_none() {
                    return Err(invalid("invalid_remove"));
                }
                self.active.retain(|s| s.id != id);
                self.retired.push(id);
            }
        }
        self.epoch += 1;
        Ok(())
    }
}

#[derive(Clone)]
struct State {
    game: Active<u8>,
    config: Config,
}

impl State {
    fn seed(cluster: &str, seed: &WorldSave, config: Config) -> Result<(Self, WorldJournal)> {
        let (game, journal) = Active::seed_for(cluster, seed, 1)?;
        Ok((Self { game, config }, journal))
    }

    fn apply(&mut self, world: &mut WorldJournal, item: &Item) -> Result<()> {
        if item.parent() != self.game.head {
            return Err(invalid("stale_parent"));
        }
        match item {
            Item::Play(entry) => {
                self.config.voter(entry.actor)?;
                self.config.voter(entry.owner)?;
                if !matches!(
                    entry.change,
                    Change::Step(_) | Change::Advance(_) | Change::Claim
                ) {
                    return Err(invalid("unsupported_pool_action"));
                }
                self.game = self.game.replay(world, entry)?;
            }
            Item::Configure { actor, edit, .. } => {
                if *actor != self.game.owner {
                    return Err(invalid("wrong_owner"));
                }
                self.config.edit(edit)?;
                if self.config.site(*actor).is_none() {
                    self.game.owner = self.config.active[0].id;
                }
                self.game.head = item.head();
            }
        }
        Ok(())
    }
}
