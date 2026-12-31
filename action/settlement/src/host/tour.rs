use super::{Clock, Guest, Outcome, Role, Store, Village};
use crate::{Input, Plan};
use serde::Serialize;
use std::io;
use taktvale_host::invalid;

const CONVERGE: usize = 24;

#[derive(Debug, Serialize)]
pub struct Tour {
    pub first: u64,
    pub end: u64,
    pub orders: [u64; 4],
    pub acknowledgements: u64,
    pub directed: u64,
    pub state: String,
    pub tip: String,
}

impl Tour {
    pub fn play(port: u16, plan: &Plan, end: usize) -> io::Result<Self> {
        let roles = [
            Role::Director,
            Role::Builder(1),
            Role::Builder(2),
            Role::Builder(3),
            Role::Builder(4),
        ];
        let mut guests = roles
            .into_iter()
            .map(|role| Guest::join(port, role, &mut None, || false))
            .collect::<io::Result<Vec<_>>>()?;
        if guests.iter().any(|guest| guest.clock() != Clock::Guided) {
            return Err(invalid("Expected a guided settlement"));
        }
        let first = guests[0].store().cursor();
        if first > end as u64 || !begins(guests[0].store(), plan) {
            return Err(invalid("Expected a matching settlement plan and boundary"));
        }
        let mut tour = Self {
            first,
            end: end as u64,
            orders: [0; 4],
            acknowledgements: 0,
            directed: 0,
            state: String::new(),
            tip: String::new(),
        };
        let inputs = plan.inputs.get(first as usize..end);
        let inputs = inputs.ok_or_else(|| invalid("The plan ends before that boundary"))?;
        for (done, &input) in inputs.iter().enumerate() {
            let seat = match input {
                Input::Issue(order) => {
                    let seat = order.id.0 as usize;
                    tour.orders[seat - 1] += 1;
                    seat
                }
                Input::Ack(key) => {
                    tour.acknowledgements += 1;
                    key.0 as usize
                }
                _ => {
                    tour.directed += 1;
                    0
                }
            };
            guests[seat].request(None)?;
            let update = guests[seat].request(Some(input))?;
            if update.outcome != Outcome::Applied || !update.inputs.iter().all(|i| i.0 == input) {
                return Err(invalid("Unexpected guided settlement edit"));
            }
            if (done + 1).is_multiple_of(CONVERGE) || done + 1 == inputs.len() {
                converge(&mut guests)?;
            }
        }
        let store = guests[0].store();
        if store.cursor() != end as u64 || !begins(store, plan) {
            return Err(invalid("Unexpected guided settlement history"));
        }
        tour.state = store.camp().digest();
        tour.tip = store.tip();
        Ok(tour)
    }
}

fn begins(store: &Store, plan: &Plan) -> bool {
    store.plan().is_ok_and(|past| {
        past.map == plan.map && plan.inputs.get(..past.inputs.len()) == Some(&past.inputs)
    })
}

fn converge(guests: &mut [Guest]) -> io::Result<()> {
    for guest in &mut *guests {
        guest.request(None)?;
    }
    let stamp = guests[0].store().stamp();
    if guests.iter().any(|guest| guest.store().stamp() != stamp) {
        return Err(invalid("Settlement guests diverged"));
    }
    Ok(())
}
