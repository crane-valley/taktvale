//! Route a recorded plan through four distinct builder connections and one clock owner.
use super::*;

#[derive(Debug, Serialize)]
pub struct Walkthrough {
    pub first: u64,
    pub end: u64,
    pub orders: [u64; 4],
    pub acknowledgements: u64,
    pub directed: u64,
    pub state: String,
    pub tip: String,
    pub revision: u64,
    pub snapshots: u64,
    pub snapshot_bytes: u64,
    pub input_bytes: u64,
    pub input_count: u64,
    pub exchanges: u64,
    pub application_bytes: u64,
}
impl Walkthrough {
    fn record(&mut self, u: &Update) {
        self.exchanges += 1;
        self.application_bytes += (wire::REQUEST + wire::HEADER + u.payload_bytes) as u64;
        match u.delivery {
            Delivery::Snapshot => {
                self.snapshots += 1;
                self.snapshot_bytes += u.payload_bytes as u64;
            }
            Delivery::Inputs => {
                self.input_bytes += u.payload_bytes as u64;
                self.input_count += u.inputs.len() as u64;
            }
            Delivery::Current => {}
        }
    }
}

pub struct Guide {
    clients: Vec<Client>,
}
impl Guide {
    pub fn join(addr: SocketAddrV4) -> io::Result<Self> {
        let mut clients = vec![Client::join(addr, Role::Director)?];
        for id in 1..=4 {
            let client = Client::join(addr, Role::Builder(id))?;
            if client.clock() != Clock::Guided
                || client.replica().position != clients[0].replica().position
            {
                return Err(invalid("Expected a stationary guided settlement"));
            }
            clients.push(client);
        }
        Ok(Self { clients })
    }
    pub fn replica(&self) -> &Replica {
        self.clients[0].replica()
    }
    fn converge(&mut self, expected: Position, stats: &mut Walkthrough) -> io::Result<()> {
        for peer in &mut self.clients {
            stats.record(&peer.sync()?);
            if peer.replica().position != expected {
                return Err(invalid("Settlement clients diverged"));
            }
        }
        Ok(())
    }
    pub fn run(mut self, plan: &Plan, end: usize) -> io::Result<Walkthrough> {
        let first = self.replica().cursor();
        if end > plan.inputs.len()
            || (end as u64) < first
            || !self.replica().matches_prefix(plan)?
            || plan.inputs.len() > crate::camp::MAX_ACTIONS
            || !plan.inputs.iter().all(Input::valid)
        {
            return Err(invalid("Expected a matching settlement plan and boundary"));
        }
        let mut stats = Walkthrough {
            first,
            end: end as u64,
            orders: [0; 4],
            acknowledgements: 0,
            directed: 0,
            state: String::new(),
            tip: String::new(),
            revision: 0,
            snapshots: 0,
            snapshot_bytes: 0,
            input_bytes: 0,
            input_count: 0,
            exchanges: 0,
            application_bytes: 0,
        };
        for client in &self.clients {
            stats.record(&client.joined);
        }
        let mut last = self.replica().position;
        for (offset, &input) in plan.inputs[first as usize..end].iter().enumerate() {
            let seat = match input {
                Input::Issue(req) => {
                    stats.orders[req.id.0 as usize - 1] += 1;
                    req.id.0 as usize
                }
                Input::Ack(key) => {
                    stats.acknowledgements += 1;
                    key.0 as usize
                }
                _ => {
                    stats.directed += 1;
                    0
                }
            };
            let client = &mut self.clients[seat];
            if client.replica().position != last {
                stats.record(&client.sync()?);
                if client.replica().position != last {
                    return Err(invalid("Unexpected guided settlement edit"));
                }
            }
            let result = client.submit(input)?;
            stats.record(&result);
            if result.outcome != Outcome::Applied
                || result.inputs.len() != 1
                || result.inputs[0].0 != input
            {
                return Err(invalid("Unexpected guided settlement reply"));
            }
            last = client.replica().position;
            if (offset + 1).is_multiple_of(24) {
                self.converge(last, &mut stats)?;
            }
        }
        self.converge(last, &mut stats)?;
        let final_site = self.replica();
        if final_site.cursor() != end as u64 || !final_site.matches_prefix(plan)? {
            return Err(invalid("Unexpected guided settlement history"));
        }
        stats.state = final_site.camp().digest();
        stats.tip = final_site.tip();
        stats.revision = final_site.revision();
        Ok(stats)
    }
}
