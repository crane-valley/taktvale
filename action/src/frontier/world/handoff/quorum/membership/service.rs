use super::super::transport::PoolKeys;
use super::{
    Change, Config, Edit, Item, Result, Site, State, WorldSave, invalid,
    ledger::{Ledger, initialize},
    network::{Misses, Node},
};
use crate::party::address;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read, Write},
    net::TcpListener,
    path::Path,
};

/// Provision once, offline. Each private directory includes its own durable
/// voting state. Never bootstrap another empty ledger for an existing identity.
pub fn create(root: &Path, seed: WorldSave, count: u8, ports: [u16; 3]) -> Result<Value> {
    let config = Config::initial(count, ports)?;
    State::seed("", &seed, config)?;
    let anchor = PoolKeys::provision(root, count)?;
    let mut cluster = String::new();
    for id in 1..=count {
        let path = root.join(format!("server-{id}")).join("ledger");
        cluster = initialize(&path, id, &anchor, ports, &seed)?;
    }
    Ok(json!({"version":1,"cluster":cluster,"enrolled":count,"ports":ports}))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Order {
    Add(Site),
    Remove(u8),
    Claim,
    Advance { until: u32, to: u8 },
    Step { inputs: [u8; 4], to: u8 },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Control {
    Status {},
    Export {},
    Sync { id: u8, port: u16 },
    Propose { head: String, change: Order },
    Recover { head: String },
}

impl Node {
    fn candidate(&self, head: &str, change: Order) -> Result<Item> {
        let mut ledger = self.lock()?;
        ledger.state.config.voter(self.me.id)?;
        if ledger.state.game.head != head {
            return Err(invalid("stale_head"));
        }
        match change {
            Order::Add(site) => ledger.edit(Edit::Add(site)),
            Order::Remove(id) => ledger.edit(Edit::Remove(id)),
            Order::Claim => ledger.play(Change::Claim, self.me.id),
            Order::Advance { until, to } => ledger.play(Change::Advance(until), to),
            Order::Step { inputs, to } => ledger.play(Change::Step(inputs), to),
        }
    }

    fn control(&self, bytes: &[u8], misses: &mut Misses) -> Result<Value> {
        let command: Control =
            serde_json::from_slice(bytes).map_err(|_| invalid("invalid_pool_command"))?;
        let (head, requested) = match command {
            Control::Status {} => return Ok(json!({})),
            Control::Export {} => return Ok(json!({"save":self.lock()?.state.game.tape})),
            Control::Sync { id, port } => {
                let through = self.sync(Site { id, port })?;
                return Ok(json!({"through":through}));
            }
            Control::Propose { head, change } => {
                let item = self.candidate(&head, change)?;
                (head, Some(item))
            }
            Control::Recover { head } => (head, None),
        };
        let Some(decision) = self.decide(&head, requested.clone(), misses)? else {
            return Ok(json!({"outcome":"no_reported_vote","applied":false}));
        };
        let applied = requested.as_ref() == Some(&decision.vote.entry);
        let outcome = if applied { "committed" } else { "recovered" };
        Ok(json!({
            "outcome":outcome, "chosen":decision, "applied":applied,
            "head":decision.vote.entry.head()
        }))
    }

    fn supervise(&self, mut input: impl BufRead, mut output: impl Write) -> Result<Value> {
        let ready = json!({"version":1,"ok":true,"op":"ready","local":self.lock()?.status()});
        writeln!(output, "{ready}")?;
        output.flush()?;
        loop {
            let mut bytes = vec![];
            if input.by_ref().take(4097).read_until(b'\n', &mut bytes)? == 0 {
                return Ok(json!({"version":1,"local":self.lock()?.status()}));
            }
            if bytes.len() > 4096 {
                return Err(invalid("command_limit"));
            }
            let mut misses = Misses::default();
            let mut response = match self.control(&bytes, &mut misses) {
                Ok(mut value) => {
                    value["ok"] = json!(true);
                    value
                }
                Err(e) => json!({"ok":false,"message":e.to_string()}),
            };
            response["version"] = json!(1);
            response["local"] = self.lock()?.status();
            response["misses"] = json!(misses);
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
}

/// Serve one identity on loopback. A learner can explicitly trust a sponsor
/// admitted after its local prefix, solely to receive a verified introduction.
pub fn serve(
    root: &Path,
    port: u16,
    sponsor: Option<u8>,
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    let keys = PoolKeys::open(root)?;
    let ledger = Ledger::open(
        &root.join("ledger"),
        keys.id,
        port,
        keys.count(),
        &keys.anchor(),
    )?;
    let node = Node::new(keys, port, sponsor, ledger)?;
    node.listen(TcpListener::bind(address(port))?, || {
        node.supervise(input, output)
    })
}
