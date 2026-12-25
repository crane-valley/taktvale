//! Only expose a replacement after the entire update checks against its final tip.
use super::{wire::Header, *};

#[derive(Clone)]
pub struct Replica {
    pub(super) position: Position,
    image: Image,
}

impl Replica {
    pub fn camp(&self) -> &Camp {
        &self.image.camp
    }
    pub fn cursor(&self) -> u64 {
        self.image.cursor
    }
    pub fn revision(&self) -> u64 {
        self.position.revision
    }
    pub fn tip(&self) -> String {
        codec::hex(self.position.tip)
    }
    pub fn export(&self) -> io::Result<Vec<u8>> {
        codec::encode(
            Kind::Transfer,
            self.revision(),
            self.position.tip,
            &self.image,
        )
    }
    pub fn view(&self) -> serde_json::Value {
        serde_json::json!({"cursor":self.cursor(),"ordinal":self.revision(),"tip":self.tip(),"receivers":self.image.receivers,"world":self.camp().view()})
    }
    pub fn matches_prefix(&self, plan: &Plan) -> io::Result<bool> {
        let Ok(count) = usize::try_from(self.cursor()) else {
            return Ok(false);
        };
        let Some(prefix) = plan.inputs.get(..count) else {
            return Ok(false);
        };
        Ok(self.camp().map() == &plan.map
            && self.image.prefix
                == prefix
                    .iter()
                    .try_fold(Image::seed(&plan.map)?, codec::extend)?)
    }
    fn append(&mut self, event: Event) -> io::Result<Reply> {
        let reply = self.image.apply(event)?;
        let revision = self.revision() + 1;
        let record = change_bytes(
            event,
            &reply,
            codec::hash(&self.image)?,
            revision,
            self.position.tip,
        )?;
        self.position = Position {
            revision,
            tip: record[record.len() - 32..].try_into().unwrap(),
        };
        Ok(reply)
    }
    pub(super) fn play(plan: Plan) -> io::Result<Self> {
        let image = Image::start(plan.map)?;
        let position = Position {
            revision: 0,
            tip: codec::hash(&image)?,
        };
        let mut replica = Self { image, position };
        for input in plan.inputs {
            replica.replay(input)?;
        }
        Ok(replica)
    }
    pub(super) fn matches_image(&self, image: &Image) -> io::Result<bool> {
        Ok(codec::hash(&self.image)? == codec::hash(image)?)
    }
    fn replay(&mut self, input: Input) -> io::Result<Reply> {
        if let Some(key) = self.image.delivery(input) {
            self.append(Event::Deliver(key))?;
        }
        self.append(Event::Input(input))
    }
    pub(super) fn accept(
        current: Option<&Self>,
        h: Header,
        data: &[u8],
    ) -> io::Result<(Option<Self>, Update)> {
        if h.bytes != data.len() {
            return Err(invalid("Incomplete settlement reply"));
        }
        let mut inputs = vec![];
        let position = h.position;
        let next = match h.delivery {
            Delivery::Current => {
                if current.map(|s| s.position) != Some(position) {
                    return Err(invalid("Missing settlement snapshot"));
                }
                None
            }
            Delivery::Snapshot => {
                let f: codec::Frame<Image> = codec::decode(Kind::Transfer, data)?;
                if f.at != position.revision || f.link != position.tip {
                    return Err(invalid("Unexpected settlement snapshot"));
                }
                f.item.validate(f.at)?;
                if let Some(prev) = current
                    && (prev.camp().map() != f.item.camp.map()
                        || prev.revision() > f.at
                        || prev.cursor() > f.item.cursor
                        || prev.revision() == f.at && prev.position != position)
                {
                    return Err(invalid("Settlement changed or moved backwards"));
                }
                Some(Self {
                    position,
                    image: f.item,
                })
            }
            Delivery::Inputs => {
                let mut next = current
                    .ok_or_else(|| invalid("Missing settlement prefix"))?
                    .clone();
                for chunk in data.chunks(wire::INPUT) {
                    let input = wire::operation(chunk)?;
                    inputs.push((input, next.replay(input)?));
                }
                if next.position != position {
                    return Err(invalid("Settlement input replay diverged"));
                }
                Some(next)
            }
        };
        let race = if h.clock == Clock::Race {
            let world = next
                .as_ref()
                .or(current)
                .ok_or_else(|| invalid("Missing race world"))?;
            Some(Race::standings(world.camp(), h.players))
        } else {
            None
        };
        Ok((
            next,
            Update {
                race,
                outcome: h.outcome,
                delivery: h.delivery,
                payload_bytes: h.bytes,
                inputs,
            },
        ))
    }
}
