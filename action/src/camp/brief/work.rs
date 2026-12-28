use super::*;

struct Crew {
    camp: Camp,
    storehouse: Option<Id>,
    inputs: Vec<Input>,
    names: BTreeMap<String, Id>,
}

impl Crew {
    fn issue(&mut self, player: Id, task: Task) -> Result<Effect, Cause> {
        if let Some(storehouse) = self.storehouse
            && (matches!(task, Task::Gather(_))
                || matches!(task,Task::Take{from,..} if from!=storehouse))
        {
            return Err(Cause::SupplyRestricted { storehouse, task });
        }
        if self.inputs.len() + 2 > MAX_ACTIONS {
            return Err(Cause::InputLimit);
        }
        let request = self.camp.next(player, task).ok_or(Cause::ReplayMismatch)?;
        let order = Input::Issue(request);
        let reply = self.camp.apply(order);
        let [receipt] = reply.receipts.as_slice() else {
            return Err(Cause::ReplayMismatch);
        };
        if reply.status != Status::Committed || receipt.request != request {
            return Err(Cause::ReplayMismatch);
        }
        if let Effect::Refused(reason) = receipt.effect {
            let missing = (reason == Refusal::Missing).then(|| self.shortage(player, task));
            return Err(Cause::Refused {
                task,
                reason,
                missing,
            });
        }
        let ack = Input::Ack(request.id);
        if self.camp.apply(ack).status != Status::Acknowledged {
            return Err(Cause::ReplayMismatch);
        }
        self.inputs.extend([order, ack]);
        Ok(receipt.effect)
    }

    fn shortage(&self, player: Id, task: Task) -> Stock {
        let recipes = &self.camp.map().recipes;
        let mut held = self.builder(player).pack;
        let single = |item: Item, count| {
            let mut amounts = [0; 5];
            amounts[item as usize] = count;
            amounts
        };
        let needed = match task {
            Task::Build { kind, .. } => recipes.building(kind),
            Task::Craft(Item::Board) => recipes.board,
            Task::Craft(Item::Axe) => recipes.axe,
            Task::Eat => single(Item::Fruit, 1),
            Task::Give { item, count, .. } => single(item, count),
            Task::Take { from, item, count } => {
                held = self
                    .camp
                    .buildings()
                    .iter()
                    .find(|b| b.id == from)
                    .map_or([0; 5], |b| b.stock);
                single(item, count)
            }
            _ => [0; 5],
        };
        std::array::from_fn(|i| needed[i].saturating_sub(held[i]))
    }

    fn builder(&self, player: Id) -> Player {
        self.camp.players()[(player - 1) as usize]
    }

    fn approach(&mut self, player: Id, to: Cell, exact: bool) -> Result<(), Cause> {
        loop {
            let at = self.builder(player).at;
            if at == to || (!exact && near(at, to)) {
                return Ok(());
            }
            let stride =
                std::array::from_fn(|i| (i32::from(to[i]) - i32::from(at[i])).clamp(-8, 8) as i8);
            self.issue(player, Task::Walk(stride))?;
        }
    }

    fn stock(&mut self, player: Id, item: Item, count: u8) -> Result<(), Cause> {
        while self.builder(player).pack[item as usize] < count {
            let recipe = match item {
                Item::Axe => Some(self.camp.map().recipes.axe),
                Item::Board => Some(self.camp.map().recipes.board),
                _ => None,
            };
            if let Some(from) = self.storehouse {
                let depot = self
                    .camp
                    .buildings()
                    .iter()
                    .find(|b| b.id == from)
                    .copied()
                    .ok_or(Cause::ReplayMismatch)?;
                let left = count - self.builder(player).pack[item as usize];
                // Prefer finished tools and boards. Ask for the whole raw deficit
                // so the normal refusal reports the exact missing quantity.
                let want = if recipe.is_some() {
                    left.min(depot.stock[item as usize])
                } else {
                    left
                };
                if want > 0 {
                    self.approach(player, depot.at, false)?;
                    self.issue(
                        player,
                        Task::Take {
                            from,
                            item,
                            count: want,
                        },
                    )?;
                    continue;
                }
            }
            if let Some(cost) = recipe {
                self.prepare(player, cost)?;
                self.issue(player, Task::Craft(item))?;
            } else {
                let p = self.builder(player);
                let target = self
                    .camp
                    .nodes()
                    .iter()
                    .filter(|node| node.source.item == item && node.remaining > 0)
                    .min_by_key(|node| {
                        let dist = (0..2)
                            .map(|i| u32::from(node.source.at[i].abs_diff(p.at[i])).pow(2))
                            .sum::<u32>();
                        let full = weight(p.pack) + u16::from(node.yield_for(p)) > u16::from(PACK);
                        (full, dist, node.source.id)
                    })
                    .map(|node| node.source)
                    .ok_or(Cause::Unavailable {
                        item,
                        needed: count,
                        held: p.pack[item as usize],
                    })?;
                self.approach(player, target.at, false)?;
                self.issue(player, Task::Gather(target.id))?;
            }
        }
        Ok(())
    }

    fn prepare(&mut self, player: Id, cost: Stock) -> Result<(), Cause> {
        // Validated axe recipes can consume boards. Make the axe before reserving
        // the boards and raw materials that must remain for the final purchase.
        for item in [
            Item::Axe,
            Item::Board,
            Item::Timber,
            Item::Stone,
            Item::Fruit,
        ] {
            self.stock(player, item, cost[item as usize])?;
        }
        Ok(())
    }

    fn store(&self, name: &str) -> Result<(Id, Cell), Cause> {
        self.camp
            .buildings()
            .iter()
            .find(|s| s.kind == Structure::Storehouse && self.names.get(name) == Some(&s.id))
            .map(|s| (s.id, s.at))
            .ok_or_else(|| Cause::UnknownStore { name: name.into() })
    }

    fn perform(&mut self, step: &Step) -> Result<(), Cause> {
        match *step {
            Step::Stock {
                player,
                item,
                count,
            } => self.stock(player, item, count)?,
            Step::Walk { player, to } => self.approach(player, to, true)?,
            Step::Build {
                player,
                kind,
                ref name,
                at,
            } => {
                if self.names.contains_key(name) {
                    return Err(Cause::NameTaken { name: name.clone() });
                }
                self.prepare(player, self.camp.map().recipes.building(kind))?;
                self.approach(player, at, false)?;
                let Effect::Built(id) = self.issue(player, Task::Build { kind, at })? else {
                    return Err(Cause::ReplayMismatch);
                };
                self.names.insert(name.clone(), id);
            }
            Step::Give {
                player,
                ref to,
                item,
                count,
            } => {
                let (to, at) = match to {
                    Target::Seat(id) => (*id, self.builder(*id).at),
                    Target::Store(name) => self.store(name)?,
                };
                self.stock(player, item, count)?;
                self.approach(player, at, false)?;
                self.issue(player, Task::Give { to, item, count })?;
            }
            Step::Take {
                player,
                ref from,
                item,
                count,
            } => {
                let (from, at) = self.store(from)?;
                self.approach(player, at, false)?;
                self.issue(player, Task::Take { from, item, count })?;
            }
            Step::Order { player, task } => {
                self.issue(player, task)?;
            }
            Step::Advance(n) => {
                if self.inputs.len() == MAX_ACTIONS {
                    return Err(Cause::InputLimit);
                }
                let advance = Input::Advance(n);
                if self.camp.apply(advance).status != Status::Updated {
                    return Err(Cause::ReplayMismatch);
                }
                self.inputs.push(advance);
            }
        }
        Ok(())
    }

    fn problem(&self, step: usize, task: &Step, cause: Cause) -> Problem {
        Problem {
            step,
            boundary: self.inputs.len(),
            tick: self.camp.tick(),
            player: task.player().map(|id| self.builder(id)),
            cause,
        }
    }
}

impl Crew {
    fn run(&mut self, steps: &[Step]) -> Result<Vec<Span>, Problem> {
        let mut spans = Vec::with_capacity(steps.len());
        for (step, task) in steps.iter().enumerate() {
            let first = self.inputs.len();
            self.perform(task)
                .map_err(|cause| self.problem(step, task, cause))?;
            spans.push(Span {
                first,
                end: self.inputs.len(),
                tick: self.camp.tick(),
            });
        }
        Ok(spans)
    }
}

#[cfg(taktvale_suite)]
impl Extension {
    pub(in crate::camp) fn expand(&self, base: &Camp) -> Result<Addition, Blocked> {
        for order in base.progress() {
            if order.waiting != 0 || order.highest != order.acknowledged {
                return Err(Blocked::OrdersPending {
                    player: order.player,
                });
            }
        }
        if let Some(id) = self.storehouse {
            let b = base
                .buildings()
                .iter()
                .find(|b| b.id == id && b.kind == Structure::Storehouse)
                .ok_or(Blocked::MissingStorehouse { id })?;
            if base.regions()[chunk(b.at) as usize].mode != Mode::Active {
                return Err(Blocked::InactiveStorehouse { id });
            }
        }
        let mut crew = Crew {
            camp: base.clone(),
            inputs: vec![],
            storehouse: self.storehouse,
            names: base
                .buildings()
                .iter()
                .map(|b| (format!("building{}", b.id), b.id))
                .collect(),
        };
        let spans = crew
            .run(&self.steps)
            .map_err(|problem| Blocked::Step { problem })?;
        Ok(Addition {
            inputs: crew.inputs,
            names: crew.names,
            spans,
            result: crew.camp,
        })
    }
}

impl Brief {
    pub fn compose(self) -> Result<Product, Problem> {
        let mut crew = Crew {
            camp: Camp::new(self.map.clone()).expect("Validated settlement map"),
            inputs: vec![],
            names: BTreeMap::new(),
            storehouse: None,
        };
        let spans = crew.run(&self.steps)?;
        let plan = Plan {
            map: self.map,
            inputs: std::mem::take(&mut crew.inputs),
        };
        let bytes = serde_json::to_vec(&plan).expect("Settlement plan");
        let check = |cause| Problem {
            step: self.steps.len() - 1,
            boundary: plan.inputs.len(),
            tick: crew.camp.tick(),
            player: None,
            cause,
        };
        if bytes.len() > MAX_BYTES {
            return Err(check(Cause::InputLimit));
        }
        let run = Plan::read(&bytes).map_err(|_| check(Cause::ReplayMismatch))?;
        let mut replay = Camp::new(run.map).map_err(|_| check(Cause::ReplayMismatch))?;
        for input in run.inputs {
            replay.apply(input);
            if !replay.ledger().balanced {
                return Err(check(Cause::ReplayMismatch));
            }
        }
        if replay != crew.camp {
            return Err(check(Cause::ReplayMismatch));
        }
        Ok(Product {
            plan,
            spans,
            names: crew.names,
            state: crew.camp.digest(),
        })
    }
}
