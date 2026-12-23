use super::*;
mod check;

pub const MAX_PROGRESS: usize = MAX_CHAPTERS * (super::super::world::MAX_WORLD_SAVE + 128) + 512;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    chapter: String,
    save: WorldSave,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    version: u8,
    campaign: String,
    deliveries: Vec<Delivery>,
    head: String,
}

#[derive(Debug, Copy, Clone, Serialize, PartialEq, Eq)]
struct Stock {
    timber: u16,
    stone: u16,
    berries: u16,
}

impl From<Supplies> for Stock {
    fn from(p: Supplies) -> Self {
        Self {
            timber: p.timber.into(),
            stone: p.stone.into(),
            berries: p.berries.into(),
        }
    }
}

// An eight-stop itinerary can add at most eight packs and eight
// bounties to the initial 99 of any one material.
impl Stock {
    fn plus(self, p: Supplies) -> Self {
        Self {
            timber: self.timber + u16::from(p.timber),
            stone: self.stone + u16::from(p.stone),
            berries: self.berries + u16::from(p.berries),
        }
    }
    fn missing(self, need: Self) -> Self {
        Self {
            timber: need.timber.saturating_sub(self.timber),
            stone: need.stone.saturating_sub(self.stone),
            berries: need.berries.saturating_sub(self.berries),
        }
    }
    fn covers(self, need: Self) -> bool {
        self.timber >= need.timber && self.stone >= need.stone && self.berries >= need.berries
    }
    fn withdraw(self, need: Self) -> Result<Self> {
        if !self.covers(need) {
            return Err("depot_shortage");
        }
        Ok(Self {
            timber: self.timber - need.timber,
            stone: self.stone - need.stone,
            berries: self.berries - need.berries,
        })
    }
}

impl Chapter {
    fn cost(&self) -> Stock {
        Stock::from(self.fare).plus(self.pack)
    }
}

/// The only persisted facts are complete, replayable deliveries. Rebuild
/// the depot, available routes, personal rewards and world time on load.
pub struct Progress<'a> {
    book: &'a Book,
    history: History,
    previous: Option<usize>,
    depot: Stock,
    tick: u64,
    rewards: [u32; 4],
    receipts: Vec<Value>,
}

impl<'a> Progress<'a> {
    pub fn new(book: &'a Book) -> Self {
        Self {
            book,
            history: History {
                version: VERSION,
                campaign: book.id.clone(),
                deliveries: vec![],
                head: book.id.clone(),
            },
            previous: None,
            depot: book.manifest.depot.into(),
            tick: book.first,
            rewards: [0; 4],
            receipts: vec![],
        }
    }

    pub fn read(book: &'a Book, bytes: &[u8]) -> Result<Self> {
        let file: History = named(bytes, MAX_PROGRESS, "invalid_progress")?;
        if file.version != VERSION || file.campaign != book.id {
            return Err("campaign_changed");
        }
        if file.deliveries.len() > book.templates.len() {
            return Err("too_many_deliveries");
        }
        let mut progress = Self::new(book);
        for d in file.deliveries {
            progress.claim(&d.chapter, d.save)?;
        }
        if progress.history.head != file.head {
            return Err("progress_changed");
        }
        Ok(progress)
    }
    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(&self.history).unwrap()
    }
    pub(crate) fn cargo(&self) -> Result<([u16; 3], &str)> {
        if !self.available().is_empty() {
            return Err("journey_incomplete");
        }
        Ok((
            [self.depot.timber, self.depot.stone, self.depot.berries],
            &self.history.head,
        ))
    }

    fn available(&self) -> &[String] {
        let stages = &self.book.manifest.chapters;
        match self.previous {
            None => std::slice::from_ref(&stages[0].id),
            Some(i) => &stages[i].next,
        }
    }
    fn order(&self, id: &str) -> Result<(usize, Mission, WorldAnchor, WorldTick)> {
        let i = self.book.chapter(id)?;
        if !self.available().iter().any(|n| n == id) {
            return Err("chapter_locked");
        }
        let c = &self.book.manifest.chapters[i];
        self.depot.withdraw(c.cost())?;
        let dispatch = fingerprint(
            b"taktvale-emberford-dispatch-v1\0",
            (&self.history.head, id),
        );
        let mission = deployed(&self.book.templates[i], c, dispatch)?;
        let tick = self
            .tick
            .checked_add(u64::from(c.travel_ticks))
            .ok_or("world_tick_overflow")?;
        Ok((i, mission, c.anchor.checked()?, WorldTick(tick)))
    }

    /// Repeating a departure from the same progress gives the same ticket.
    /// Failed attempts cannot reserve materials or exhaust a route.
    pub fn start(&self, id: &str) -> Result<WorldJournal> {
        let (_, mission, anchor, first) = self.order(id)?;
        WorldJournal::new(Journal::new(mission)?, anchor, first)
    }

    pub fn claim(&mut self, id: &str, save: WorldSave) -> Result<()> {
        let (i, mission, anchor, first) = self.order(id)?;
        if save.expedition().mission != mission {
            return Err("different_dispatch");
        }
        let world = save.verify()?;
        if world.anchor() != anchor || world.first_tick() != first {
            return Err("different_placement");
        }
        let game = world.game();
        let state = game.state();
        if state.stage != Stage::Won || !state.camp.delivered {
            return Err("delivery_required");
        }
        let chapter = &self.book.manifest.chapters[i];
        let returned = Supplies::from_camp(state.camp);
        let before = self.depot;
        let left = before.withdraw(chapter.cost())?;
        let after = left.plus(returned).plus(chapter.bounty);
        let personal = game.hunt().state().members.map(|m| m.rewards);
        let head = fingerprint(
            b"taktvale-emberford-delivery-v1\0",
            (&self.history.head, id, &save),
        );
        self.receipts.push(json!({
            "chapter":id, "title":chapter.title,"before":before,"fare":chapter.fare,"packed":chapter.pack,
            "reserved_at_home":left,"returned":returned,"bounty":chapter.bounty,"after":after,"rewards":personal,
            "first_tick":first.0.to_string(),"end_tick":world.world_tick().0.to_string(),
            "boundary":state.tick,"progress":state.progress,
            "hero_hp":game.hunt().state().members.map(|m|m.hp),
            "trace":save.expedition().trace, "state":save.expedition().state,
            "dispatch":mission.deployment.as_ref().unwrap().dispatch,"head":head
        }));
        self.depot = after;
        self.previous = Some(i);
        self.tick = world.world_tick().0;
        for (earned, count) in self.rewards.iter_mut().zip(personal) {
            *earned += count;
        }
        self.history.head = head;
        self.history.deliveries.push(Delivery {
            chapter: id.into(),
            save,
        });
        Ok(())
    }

    pub fn status(&self) -> Value {
        let choices: Vec<_> = self
            .available()
            .iter()
            .map(|id| {
                let c = &self.book.manifest.chapters[self.book.chapter(id).unwrap()];
                let cost = c.cost();
                json!({"id":id,"title":c.title,"fare":c.fare,"pack":c.pack,"bounty":c.bounty,
                "departure_tick":(self.tick+u64::from(c.travel_ticks)).to_string(),
                "ready":self.depot.covers(cost),"missing":self.depot.missing(cost)})
            })
            .collect();
        json!({"ok":true,"version":VERSION,"title":self.book.manifest.title,"campaign":self.book.id,
            "head":self.history.head,"complete":choices.is_empty(),
            "world_tick":self.tick.to_string(),"depot":self.depot,"rewards":self.rewards,
            "deliveries":self.receipts,"next":choices})
    }
}
