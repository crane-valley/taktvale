use super::*;
use crate::online::Link;
use taktvale_action::camp::store::session::{Outcome, Role};

pub(super) fn join(look: Look, addr: &str, seat: &str, smoke: bool) -> Result<()> {
    let (link, camp, count) = Link::start(addr, Role::parse(seat)?)?;
    let mut g = Village::new(camp, count, look);
    g.attach(link);
    launch(g, smoke, None)
}

pub(super) fn host(
    look: Look,
    addr: &str,
    path: &str,
    source: Option<&[String]>,
    smoke: bool,
) -> Result<()> {
    let endpoint = store::session::endpoint(addr)?;
    let path = Path::new(path);
    let store = if let Some(args) = source {
        let p = starting(args)?;
        let mut store = Store::create(path, p.map.clone())?;
        store.run_plan(&p, p.inputs.len())?;
        store
    } else {
        Store::open(path)?
    };
    crate::online::serve(store, endpoint, |listening| {
        let (link, camp, count) = Link::start(listening, Role::Builder(1))?;
        println!(
            "{}",
            serde_json::json!({"listening":listening,"cursor":count,"clock":"live","builder":1})
        );
        std::io::stdout().flush()?;
        let mut g = Village::new(camp, count, look);
        g.attach(link);
        launch(g, smoke, None)
    })
}

impl Village {
    pub(super) fn attach(&mut self, link: Link) {
        if let Role::Builder(id) = link.role {
            self.seat = id as usize - 1;
        }
        self.link = Some(link);
        self.target = 0;
    }
    pub(super) fn poll_link(&mut self) -> Result<()> {
        let Some(link) = &mut self.link else {
            return Ok(());
        };
        let Some(frame) = link.poll()? else {
            return Ok(());
        };
        if let Some(camp) = frame.world {
            self.install(camp, frame.cursor);
        }
        for (input, reply) in &frame.update.inputs {
            if matches!(input,Input::Issue(r) if r.id.0==self.player().id)
                || frame.command == Some(*input)
            {
                self.feedback(*input, reply);
            }
            for receipt in &reply.receipts {
                if !matches!(receipt.effect, Effect::Moved) {
                    self.poses[receipt.request.id.0 as usize - 1].work = 21;
                }
            }
        }
        match frame.update.outcome {
            Outcome::Synced | Outcome::Applied => {}
            Outcome::Duplicate => self.flash(M::Duplicate),
            Outcome::Stale => self.flash(M::Updated),
            Outcome::OutOfOrder | Outcome::Conflict => self.flash(M::History),
            Outcome::Forbidden | Outcome::Occupied => self.flash(M::Unavailable),
        }
        Ok(())
    }
}
