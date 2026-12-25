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

impl Race {
    pub const BOARDS: u8 = 2;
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
                    Item::Timber => {
                        u16::from(pack[Item::Timber as usize])
                            + 2 * (u16::from(pack[Item::Board as usize])
                                + u16::from(pack[Item::Axe as usize]))
                            < 6
                    }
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
