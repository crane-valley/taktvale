//! A two-builder race in the existing settlement. The ordered camp inputs are the scoreboard.
use super::*;
use crate::camp::{Item, Stock};

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
pub struct Race {
    pub connected: u8,
    pub boards: [u8; 2],
    pub axes: [u8; 2],
    pub winner: Option<Id>,
}

const WOOD: u16 = 2 * (Race::BOARDS as u16 + 1);
fn timber(pack: Stock) -> u16 {
    u16::from(pack[Item::Timber as usize])
        + 2 * (u16::from(pack[Item::Board as usize]) + u16::from(pack[Item::Axe as usize]))
}

impl Race {
    pub const BOARDS: u8 = 2;
    // A local operator can also select the race clock on an existing store.
    // Check the assumptions used by the material limits after every reopen.
    pub(super) fn check(camp: &Camp) -> io::Result<()> {
        let map = Plan::read(crate::camp::SAMPLE.as_bytes())
            .map_err(invalid)?
            .map;
        let bad = || invalid("Use a fresh Alder Reach settlement or resume a compatible race");
        if camp.map() != &map
            || !camp.buildings().is_empty()
            || camp.regions().iter().any(|zone| zone.mode != Mode::Active)
            || camp
                .progress()
                .iter()
                .any(|p| p.waiting != 0 || p.generation != 1 || p.player > 2 && p.highest != 0)
        {
            return Err(bad());
        }
        let (mut wood_needed, mut stone_needed, mut winners) = (0, 0, 0);
        for player in &camp.players()[..2] {
            let pack = player.pack;
            let [loose, stone, fruit, boards, axes] = pack;
            if fruit != 0
                || timber(pack) > WOOD
                || u16::from(stone) + u16::from(axes) > 1
                // Exhausted builders keep the axe but can only collect one log at a time.
                || axes != 0 && player.energy > 0 && !loose.is_multiple_of(2)
            {
                return Err(bad());
            }
            wood_needed += WOOD - timber(pack);
            stone_needed += u16::from(1 - stone - axes);
            if axes == 1 && boards >= Self::BOARDS {
                winners += 1;
            }
        }
        let stone = camp
            .nodes()
            .iter()
            .filter(|node| node.source.item == Item::Stone)
            .map(|node| u16::from(node.remaining))
            .sum::<u16>();
        // Each timber source starts with enough wood for both players. Reject a
        // foreign store that could give an active axe only one log on a cut.
        if winners > 1
            || camp.nodes().iter().any(|node| {
                node.source.item == Item::Timber && u16::from(node.remaining) < wood_needed
            })
            || stone < stone_needed
        {
            return Err(bad());
        }
        Ok(())
    }

    pub fn standings(camp: &Camp, connected: u8) -> Self {
        let stock = |n: usize| camp.players()[n].pack;
        let boards = std::array::from_fn(|i| stock(i)[Item::Board as usize]);
        let axes = std::array::from_fn(|i| stock(i)[Item::Axe as usize]);
        Self {
            connected,
            boards,
            axes,
            winner: (0..2)
                .find(|&i| boards[i] >= Self::BOARDS && axes[i] > 0)
                .map(|i| i as Id + 1),
        }
    }
    pub fn running(self) -> bool {
        self.connected == 3 && self.winner.is_none()
    }

    // Cap surplus materials so that a player cannot lock the other builder
    // out of the objective or fill their own pack with an unusable item.
    pub fn allows(self, camp: &Camp, request: Request) -> bool {
        let id = request.id.0;
        if !(1..=2).contains(&id) || !self.running() {
            return false;
        }
        let pack: Stock = camp.players()[id as usize - 1].pack;
        match request.task {
            Task::Walk(_) => true,
            Task::Gather(n) => camp
                .map()
                .sources
                .iter()
                .find(|source| source.id == n)
                .is_some_and(|source| match source.item {
                    Item::Timber => timber(pack) < WOOD,
                    Item::Stone => pack[Item::Stone as usize] == 0 && pack[Item::Axe as usize] == 0,
                    _ => false,
                }),
            Task::Craft(Item::Board) => {
                pack[Item::Board as usize] < Self::BOARDS + u8::from(pack[Item::Axe as usize] == 0)
            }
            // The axe doubles a harvest. Pair single timber first so the
            // final harvest still fits the six-timber budget.
            Task::Craft(Item::Axe) => {
                pack[Item::Axe as usize] == 0 && pack[Item::Timber as usize].is_multiple_of(2)
            }
            _ => false,
        }
    }
}
