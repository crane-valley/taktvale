//! One headless command for the four ends of a player-host session.
use super::*;
use std::path::Path;

pub(crate) struct Drill {
    prefix: Recording,
    plans: [Option<Orders>; 4],
    until: Option<u32>,
}

impl Drill {
    pub fn parse(take: &Take, mut args: &[String]) -> Result<Self> {
        let prefix = point(take, true)?;
        let mut plans = [const { None }; 4];
        while let [flag, path, rest @ ..] = args {
            if flag != "--orders" {
                break;
            }
            let (seat, plan) = Orders::assigned(take, &bytes(path, 16384)?)?;
            ensure!(plans[seat].is_none(), "One plan per seat");
            plans[seat] = Some(plan);
            args = rest;
        }
        let until = match args {
            [] => None,
            [flag, n] if flag == "--until" => {
                let tick = n.parse::<u32>()?;
                ensure!(
                    prefix.local().tick < tick && tick <= prefix.local().mission.ticks,
                    "Expected a later boundary within the mission"
                );
                Some(tick)
            }
            _ => bail!("Use up to four --orders FILE options, then an optional --until N"),
        };
        Ok(Self {
            prefix,
            plans,
            until,
        })
    }

    fn job(&mut self, role: Role, path: &Path) -> Result<Job> {
        Ok(Job {
            listen: None,
            role,
            mode: self.plans[role.seat()]
                .take()
                .map_or(Mode::Guide, Mode::Plan),
            prefix: self.prefix.clone(),
            output: path
                .to_str()
                .context("Expected a UTF-8 output path")?
                .to_owned(),
            until: self.until,
            fast: matches!(role, Role::Host { .. }),
            expedition: true,
        })
    }

    pub fn run(mut self, out: &Path) -> Result<Value> {
        let stop = Cancel::default();
        let cancel = &stop;
        let (mut lead, guests) = thread::scope(|scope| -> Result<_> {
            let host = Host::bind(self.prefix.restore()?, 0, 4, true)?;
            let port = host.port()?;
            let player = self.job(Role::Host { port, seats: 4 }, &out.join("party.json"))?;
            let file = File::create_new(&player.output)?;
            let mut workers = Vec::with_capacity(3);
            for slot in 1..4 {
                let guest = self.job(
                    Role::Join { port, slot },
                    &out.join(format!("seat-{slot}.json")),
                )?;
                workers.push(
                    thread::Builder::new()
                        .name(format!("road-seat-{slot}"))
                        .spawn_scoped(scope, move || {
                            let result = guest.run(cancel, &mut ());
                            if result.is_err() {
                                cancel.request();
                            }
                            result
                        })?,
                );
            }
            let lead = player.connected(cancel, &mut (), file, Peer::Host(host))?;
            let guests = workers
                .into_iter()
                .map(|worker| worker.join().map_err(|_| anyhow::anyhow!("Seat stopped"))?)
                .collect::<Result<Vec<_>>>()?;
            Ok((lead, guests))
        })?;
        let finished = lead["stop"] == "finished";
        let traffic = &lead["traffic"];
        ensure!(
            (finished || lead["stop"] == "limit")
                && lead["players"] == 15
                && traffic["joined"] == 3
                && traffic["lost"] == 0
                && traffic["rejected"] == 0
                && traffic["fallback"] == json!([0, 0, 0, 0])
                && traffic["receipts"] == if finished { 3 } else { 0 },
            "The host did not confirm all four seats"
        );
        for (index, guest) in guests.iter().enumerate() {
            ensure!(
                guest["seat"] == index + 1
                    && guest["players"] == 15
                    && guest["stop"] == lead["stop"]
                    && guest["save_sha256"] == lead["save_sha256"]
                    && guest["end"] == lead["end"]
                    && guest["traffic"]["receipts"] == u8::from(finished),
                "A seat did not reproduce the host result"
            );
        }
        lead["guests"] = json!(guests);
        Ok(lead)
    }
}
