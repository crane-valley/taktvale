use super::*;

impl Hunt {
    fn nearest(&self, state: &State) -> Option<Point> {
        let from = state.boss.at;
        let crown = self.zones(state.boss, state.tick).crown.at;
        state
            .members
            .iter()
            .enumerate()
            .filter(|(_, p)| p.hp > 0)
            .map(|(slot, p)| (slot, p.body.feet().world()))
            .min_by_key(|(slot, at)| {
                let center = length2(difference(from, *at));
                // Pushing a fighter out of the jaw puts them farther from the
                // body centre. Include the current head to avoid turning away
                // from the very player touching it on the next step.
                let distance = if self.script.rules >= 2 {
                    center.min(length2(difference(crown, *at)))
                } else {
                    center
                };
                (distance, *slot)
            })
            .map(|(_, at)| at)
    }
    pub(super) fn advance_boss(&self, state: &mut State) {
        let tick = state.tick;
        if let Some(c) = state.boss.cast {
            if tick - c.start < self.pattern(c.index).duration() {
                return;
            }
            state.boss.cast = None;
            state.boss.next = tick + u32::from(self.script.boss.approach);
        }
        let Some(target) = self.nearest(state) else {
            return;
        };
        let boss = &mut state.boss;
        let d = difference(boss.at, target);
        boss.aim = direction(d, boss.aim);
        if tick >= boss.next {
            let index = self.script.boss.select(boss, tick);
            let pattern = self.pattern(index);
            let distance = length2(d).isqrt().min(pattern.reach);
            let mark = base(boss.at, boss.aim, 0, 0, distance);
            boss.cast = Some(Cast {
                start: tick,
                index,
                mark,
                hit: 0,
            });
            boss.pattern += 1;
        } else if length2(d) > (3 * METRE).pow(2) {
            let next = base(boss.at, boss.aim, 0, 0, self.script.boss.pace);
            boss.at = next.map(|v| v.clamp(-10 * METRE, 10 * METRE));
        }
    }
    pub(super) fn advance_team(
        &mut self,
        s: &mut State,
        orders: Orders,
        e: &mut Events,
    ) -> Result<(), Error> {
        if self.script.rules >= 2 {
            self.prepare_guardian(s.boss, s.tick)?;
        }
        for (slot, m) in s.members.iter_mut().enumerate() {
            let t = s.tick;
            if m.hp == 0 {
                if t < m.recover_at {
                    continue;
                }
                m.hp = 100;
                m.stamina = 100;
                m.recover_at = 0;
                m.body = self.space.spawn(SPAWNS[slot]).map_err(|_| Error::Motion)?;
                e.stood.push(slot as u8);
            }
            if let Some(a) = m.swing
                && t - a.start >= self.weapon(a.heavy).duration()
            {
                m.swing = None
            }
            let command = if m.online {
                orders.commands[slot]
            } else {
                Command::default()
            };
            let mut input = Input {
                x: command.x,
                z: command.z,
                jump: false,
            };
            if m.swing.is_none() && t >= m.dodge_until {
                let toward = direction(difference(m.body.feet().world(), s.boss.at), m.aim);
                m.aim = toward;
                match command.button {
                    Button::Dodge if m.stamina >= DODGE_COST && t >= m.dodge_ready => {
                        m.stamina -= DODGE_COST;
                        m.dodge_until = t + DODGE_TICKS;
                        m.dodge_ready = t + 40;
                        e.starts[slot] = Some(Button::Dodge);
                        e.dodges.push(slot as u8);
                    }
                    Button::Light | Button::Heavy => {
                        let heavy = command.button == Button::Heavy;
                        let cost = self.weapon(heavy).cost;
                        if m.stamina >= cost {
                            m.stamina -= cost;
                            e.starts[slot] = Some(command.button);
                            m.swing = Some(Swing {
                                start: t,
                                heavy,
                                aim: toward,
                                hit: 0,
                            });
                        }
                    }
                    Button::Jump => input.jump = true,
                    _ => {}
                }
            }
            if m.swing.is_some() {
                input = Input::default()
            }
            if t >= m.dodge_until && m.swing.is_none() && t.is_multiple_of(2) {
                m.stamina = (m.stamina + 1).min(100)
            }
            let takeoff = input.jump && m.body.support().is_some();
            let intended = self
                .space
                .advance(m.body, input)
                .map_err(|_| Error::Motion)?
                .0;
            m.body = if let Some(obstacle) = &self.guardian {
                self.move_against_guardian(&obstacle.world, m.body, intended)?
            } else {
                intended
            };
            if takeoff && m.body.support().is_none() && m.body.vertical() > 0 {
                e.starts[slot] = Some(Button::Jump);
            }
        }
        Ok(())
    }

    /// Produce the four independent default commands for this boundary.
    pub fn agents(&self) -> [Command; PLAYERS] {
        std::array::from_fn(|i| self.bot(i))
    }
    fn bot(&self, i: usize) -> Command {
        let s = &self.state;
        let m = &s.members[i];
        if s.boss.hp == 0 || m.hp == 0 {
            return Command::default();
        }
        let d = difference(m.body.feet().world(), s.boss.at);
        let distance = length2(d).isqrt();
        let travel = |n: i64| {
            if n.abs() * 4 < distance {
                0
            } else {
                n.signum() as i8
            }
        };
        // A planted guardian can hold a frontal fighter outside the old
        // centre-distance threshold while its crown is still in reach.
        let at_face = self.script.rules >= 2 && s.boss.cast.is_some() && {
            let head = self.zones(s.boss, s.tick).crown;
            length2(difference(m.body.feet().world(), head.at)) <= (METRE * 9 / 4).pow(2)
        };
        let moving = distance > 14200 && !at_face;
        let mut c = Command {
            x: if moving { travel(d[0]) } else { 0 },
            z: if moving { travel(d[1]) } else { 0 },
            button: Button::Wait,
        };
        if let Some(cast) = s.boss.cast {
            let step = self.pattern(cast.index);
            let onset = cast.start + u32::from(step.windup);
            let end = onset + u32::from(step.active);
            if s.tick < end && s.tick + 22 >= onset {
                if step.kind == Pattern::Ripple && s.tick + 2 == onset {
                    c.button = Button::Jump;
                }
                if step.kind != Pattern::Ripple && s.tick + 2 == onset && i != 3 {
                    c.button = Button::Dodge;
                }
                if s.tick < onset + 6 {
                    return c;
                }
            }
        }
        if !moving {
            c.button = if (s.tick / 180 + i as u32).is_multiple_of(3) && m.stamina >= 60 {
                Button::Heavy
            } else {
                Button::Light
            };
        }
        c
    }
    pub fn scripted(&self) -> Orders {
        let tick = self.state.tick;
        let mut commands = self.agents();
        let mut online = [true; PLAYERS];
        for row in &self.script.overrides {
            if (row.tick..row.tick + row.ticks).contains(&tick) {
                commands[row.slot as usize] = row.command;
            }
        }
        for row in &self.script.offline {
            if (row.tick..row.tick + row.ticks).contains(&tick) {
                online[row.slot as usize] = false;
                commands[row.slot as usize] = Command::default();
            }
        }
        Orders { online, commands }
    }
}
