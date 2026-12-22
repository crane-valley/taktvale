use super::*;
impl Trip<'_> {
    pub(super) fn held(&mut self) -> Input {
        let v = self.controls.input(self.camera);
        let held = |k| self.controls.keys.contains(&k);
        let button = if self.fighting() && held(Key::KeyK) {
            Button::Heavy
        } else if self.fighting() && (held(Key::KeyJ) || self.pressed) {
            Button::Light
        } else {
            Button::Wait
        };
        Input {
            x: v.x,
            z: v.z,
            button,
        }
    }
    fn hand(&mut self) -> Input {
        let mut input = self.held();
        if self.button != Button::Wait {
            input.button = std::mem::take(&mut self.button);
        }
        input
    }
    pub(super) fn store(&self, out: Option<&Path>) -> Result<()> {
        if let Some(p) = out {
            let save = self.journal.save();
            let verified = save.verify().map_err(|e| anyhow!(e))?;
            ensure!(
                verified.game().report() == self.game().report(),
                "Playback mismatch"
            );
            let placement = self.link.as_ref().and_then(|link| link.placement);
            let recording = frontier::crew::Recording::capture(verified, placement)?;
            write(p, &serde_json::to_vec(&recording)?)?;
        }
        Ok(())
    }
    pub(super) fn orders(&mut self) -> Result<Commands> {
        if let Some(r) = self.record {
            return r.at(self.at()).map_err(|e| anyhow!(e));
        }
        let mut commands = self.game().scripted();
        if self.pilot == Pilot::Local {
            commands[self.slot] = self.hand();
        }
        Ok(commands)
    }
    fn next(&mut self) -> Result<()> {
        if self.done() {
            self.paused = true;
            return Ok(());
        }
        let orders = self.orders()?;
        self.advance(orders)?;
        if self.done() {
            self.paused = true;
        }
        Ok(())
    }
}

impl Screen for Trip<'_> {
    fn title(&self) -> &'static str {
        "Taktvale  |  Emberford"
    }
    fn controls(&mut self) -> &mut Controls {
        &mut self.controls
    }
    fn camera(&mut self) -> &mut Camera {
        &mut self.camera
    }
    fn geometry(&self) -> &Mesh {
        &self.sky
    }
    fn tick(&self) -> u32 {
        self.clock
    }
    fn hidden(&self) -> bool {
        self.march || self.link.as_ref().is_some_and(|net| net.hidden)
    }
    fn background(&self) -> bool {
        self.link.is_some()
    }
    fn finished_run(&self) -> bool {
        (self.march && self.done())
            || self
                .link
                .as_ref()
                .is_some_and(|net| net.failure.is_some() || net.hidden && net.finished.is_some())
    }
    fn primary(&mut self, pressed: bool) {
        self.pressed = pressed;
        if pressed && self.pilot == Pilot::Local {
            self.button = if self.fighting() {
                Button::Light
            } else {
                Button::Use
            };
        }
    }
    fn blur(&mut self) {
        self.pressed = false;
        self.button = Button::Wait;
        self.controls = Controls::empty();
        if let Some(link) = &self.link {
            link.reset(self.pilot == Pilot::Guide);
        }
    }
    fn drag(&mut self, x: f32, y: f32) {
        self.camera.orbit(x, y);
        if self.fighting() {
            self.locked = false;
        }
    }
    fn button(&mut self, key: Key) -> Result<()> {
        match key {
            Key::KeyP | Key::Tab if self.link.is_none() && !self.done() => {
                self.paused = !self.paused
            }
            Key::Period if self.paused => self.next()?,
            Key::KeyG if matches!(self.pilot, Pilot::Local | Pilot::Guide) => {
                self.pilot = if self.pilot == Pilot::Local {
                    Pilot::Guide
                } else {
                    Pilot::Local
                };
                self.blur();
            }
            Key::KeyL if self.fighting() => {
                self.locked = !self.locked;
                if self.locked {
                    self.move_lens();
                }
            }
            Key::KeyC => {
                self.camera.view = if self.camera.view == View::Fixed {
                    View::Orbit
                } else {
                    View::Fixed
                }
            }
            Key::F1 => self.hide = !self.hide,
            Key::F2 | Key::F3 => {
                let mode = if key == Key::F2 {
                    Mode::Depth
                } else {
                    Mode::Contact
                };
                self.mode = if self.mode == mode {
                    Mode::Colour
                } else {
                    mode
                };
            }
            _ if self.pilot == Pilot::Local => {
                self.button = match (self.fighting(), key) {
                    (false, Key::KeyE) => Button::Use,
                    (false, Key::KeyQ) => Button::Eat,
                    (true, Key::KeyJ) => Button::Light,
                    (true, Key::KeyK) => Button::Heavy,
                    (true, Key::ShiftLeft) => Button::Dodge,
                    (true, Key::Space) => Button::Jump,
                    _ => self.button,
                };
            }
            _ => {}
        }
        Ok(())
    }
    fn update(&mut self, elapsed: Duration) -> Result<()> {
        if self.link.is_some() {
            return self.network_step();
        }
        if self.march {
            for _ in 0..2 {
                if self.done() {
                    break;
                }
                self.next()?;
                self.clock += 1;
            }
            return Ok(());
        }
        self.elapsed += elapsed.as_nanos().min(250_000_000) as u64 * 60;
        while self.elapsed >= 1_000_000_000 {
            self.elapsed -= 1_000_000_000;
            self.clock = self.clock.saturating_add(1);
            if !self.paused {
                self.next()?;
            }
        }
        Ok(())
    }
    fn present(&self, gpu: &Gpu) -> Result<bool> {
        let hud = !self.hide && !lighting::get().clean;
        self.frame(self.camera_view(gpu.aspect()), hud, hud, |f| gpu.present(f))
    }
}
pub(super) fn launch(
    m: &Mission,
    slot: usize,
    op: &str,
    tape: Option<&Save>,
    out: Option<&Path>,
) -> Result<()> {
    if let Some(p) = out {
        ensure!(!p.try_exists()?, "Choose a new recording path");
    }
    let mut trip = Trip::new(m, slot)?;
    if let Some(save) = tape {
        trip.record = Some(save);
        if op == "resume" {
            trip.seek(save.tick)?;
            trip.record = None;
            ensure!(!trip.done(), "This expedition has already ended");
        }
    }
    trip.pilot = match op {
        "replay" => Pilot::Replay,
        "demo" | "smoke" | "march" => Pilot::Demo,
        _ => Pilot::Local,
    };
    trip.paused = op == "smoke";
    trip.march = op == "march";
    let trip = shell::run(trip, op == "smoke")?;
    trip.store(out)?;
    println!("{}", trip.game().report());
    Ok(())
}
