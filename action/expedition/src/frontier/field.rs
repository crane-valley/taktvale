use super::*;

impl Camp {
    fn spend(&mut self, [wood, rock]: [u8; 2]) -> bool {
        if self.timber < wood || self.stone < rock {
            return false;
        }
        self.timber -= wood;
        self.stone -= rock;
        true
    }
}
impl Game {
    pub fn nearby(&self, slot: usize) -> Option<usize> {
        let at = self.state.team.get(slot)?.at;
        self.mission
            .land
            .sites
            .iter()
            .enumerate()
            .map(|(i, p)| (dist2(units(p.at), at), i))
            .filter(|v| v.0 <= i64::from(REACH).pow(2))
            .min()
            .map(|p| p.1)
    }
    pub fn sheltered(&self, slot: usize) -> bool {
        self.state.camp.fire
            && self.state.team.get(slot).is_some_and(|p| {
                dist2(p.at, units(self.mission.land.landmark(Kind::Hearth)))
                    <= i64::from(10 * M).pow(2)
            })
    }
    fn action(&mut self, index: usize) -> Effect {
        use Effect::*;
        let site = &self.mission.land.sites[index];
        let state = &mut self.state;
        let camp = &mut state.camp;
        match site.kind {
            Kind::Timber | Kind::Stone | Kind::Berries => {
                if state.renew[index] > self.wildlife.tick() {
                    return Regrowing;
                }
                let count = match site.kind {
                    Kind::Timber => &mut camp.timber,
                    Kind::Stone => &mut camp.stone,
                    _ => &mut camp.berries,
                };
                if *count > 97 {
                    return Full;
                }
                *count += 2;
                state.renew[index] = self.wildlife.tick() + REPLENISH;
                Gathered
            }
            Kind::Post => Reached,
            Kind::Forge => {
                if camp.gear {
                    return AlreadyDone;
                }
                if !camp.spend(self.mission.costs.gear) {
                    return Shortage;
                }
                camp.gear = true;
                state.progress.gear = Some(state.tick);
                Forged
            }
            Kind::Hearth => {
                if camp.fire {
                    return AlreadyDone;
                }
                if !camp.spend(self.mission.costs.fire) {
                    return Shortage;
                }
                camp.fire = true;
                state.progress.fire = Some(state.tick);
                Built
            }
            Kind::Den => {
                if state.stage == Stage::Return {
                    return AlreadyDone;
                }
                if !camp.gear {
                    return NeedGear;
                }
                if !camp.fire {
                    return NeedFire;
                }
                if !state
                    .team
                    .iter()
                    .all(|p| dist2(p.at, units(site.at)) <= i64::from(REACH).pow(2))
                {
                    return NeedParty;
                }
                state.stage = Stage::Encounter;
                state.progress.entered = Some(state.tick);
                Entered
            }
            Kind::Beacon => {
                if !camp.seal {
                    return NeedSeal;
                }
                camp.seal = false;
                camp.delivered = true;
                state.progress.delivered = Some(state.tick);
                state.stage = Stage::Won;
                Delivered
            }
        }
    }

    fn eat(&mut self, i: usize) -> Effect {
        let warmth = &mut self.state.team[i].warmth;
        let berries = &mut self.state.camp.berries;
        if *berries == 0 {
            return Effect::NoFood;
        }
        if *warmth == 100 {
            return Effect::Warm;
        }
        *berries -= 1;
        *warmth = (*warmth + 35).min(100);
        Effect::Ate
    }

    fn move_party(&mut self, commands: Commands, e: &mut Events) -> Result<()> {
        let land = &self.mission.land;
        let steps = std::array::from_fn(|slot| {
            let p = self.state.team[slot];
            let input = commands[slot];
            let mut at = p.at;
            let wet = land.elevation(p.at) < 0;
            let diagonal = input.x != 0 && input.z != 0;
            let speed = match (diagonal, wet) {
                (false, false) => 512,
                (false, true) => 256,
                (true, false) => 362,
                (true, true) => 181,
            };
            for (axis, direction) in [input.x, input.z].into_iter().enumerate() {
                if direction == 0 {
                    continue;
                }
                let mut to = at;
                to[axis] += i32::from(direction) * speed;
                to = land.clamp(to);
                if let Some(i) = land.props.iter().position(|p| {
                    let centre = units(p.at);
                    let mut nearest = at;
                    nearest[axis] =
                        centre[axis].clamp(at[axis].min(to[axis]), at[axis].max(to[axis]));
                    dist2(centre, nearest) < i64::from(p.clearance()).pow(2)
                }) {
                    e.blocked[slot] = Some(i);
                } else {
                    at = to;
                }
            }
            [(at[0] - p.at[0]) as i16, (at[1] - p.at[1]) as i16]
        });
        self.wildlife.walk_party(steps)?;
        for (i, p) in self.state.team.iter_mut().enumerate() {
            p.at = self.wildlife.position(i as u8).unwrap();
            if let Some(job) = self.routes[i].jobs.get(p.job)
                && p.corner + 1 < job.points.len()
                && job.direction(p.at, p.corner) == [0, 0]
            {
                p.corner += 1;
            }
        }
        Ok(())
    }
    fn complete(&mut self, i: usize, site: usize) {
        if self.next_site(i) == Some(site) {
            self.state.team[i].job += 1;
            self.state.team[i].corner = 0;
        }
    }
    pub(super) fn explore(&mut self, commands: Commands, e: &mut Events) -> Result<()> {
        self.move_party(commands, e)?;
        if self
            .wildlife
            .tick()
            .is_multiple_of(self.mission.chill_ticks)
        {
            for i in 0..4 {
                let sheltered = self.sheltered(i);
                let p = &mut self.state.team[i];
                p.warmth = if sheltered {
                    (p.warmth + 6).min(100)
                } else {
                    p.warmth
                        .saturating_sub(if self.mission.land.elevation(p.at) < 0 {
                            4
                        } else {
                            1
                        })
                };
                if p.warmth == 0 && e.frozen.is_none() {
                    e.frozen = Some(i as u8);
                }
            }
            if e.frozen.is_some() {
                self.state.stage = Stage::Frozen;
                self.state.progress.frozen = Some(self.state.tick);
                return Ok(());
            }
        }
        for (i, input) in commands.into_iter().enumerate() {
            let (site, effect) = match input.button {
                Button::Use => {
                    let k = self.nearby(i);
                    let effect = if let Some(site) = k {
                        let effect = self.action(site);
                        if effect == Effect::Entered {
                            for slot in 0..4 {
                                self.complete(slot, site);
                            }
                        } else if effect.advances() {
                            self.complete(i, site);
                        }
                        effect
                    } else {
                        Effect::Nothing
                    };
                    (k, effect)
                }
                Button::Eat => (None, self.eat(i)),
                _ => continue,
            };
            e.actions.push(Receipt {
                slot: i as u8,
                site,
                effect,
            });
            if matches!(effect, Effect::Entered | Effect::Delivered) {
                break;
            }
        }
        Ok(())
    }
}
