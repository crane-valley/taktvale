use super::*;

fn nearby(film: &Recording, view: &View) -> Result<Vec<Actor>> {
    let eye = camera::actor(view, camera::observer_id(film))?;
    let mut list: Vec<_> = view
        .actors()
        .iter()
        .copied()
        .filter(|&a| camera::distance(eye, a) <= camera::NEAR)
        .collect();
    list.sort_unstable_by_key(|&a| (camera::distance(eye, a), a.body.id));
    Ok(list)
}

fn preferred(list: &[Actor], brief: &Brief, sticky: Option<u64>) -> u64 {
    let id = sticky.or(brief.subject);
    list.iter()
        .find(|a| Some(a.body.id) == id)
        .or_else(|| list.iter().find(|a| a.body.kind == brief.kind))
        .unwrap_or(&list[0])
        .body
        .id
}

fn suggest(film: &Recording, index: usize, id: u64) -> Result<Script> {
    camera::track(film, id, &film.views()[index].tick().to_string())
}

pub(super) fn initial(film: &Recording, brief: &Brief) -> Result<Script> {
    let list = nearby(film, &film.views()[0])?;
    suggest(film, 0, preferred(&list, brief, None))
}

impl Trip<'_> {
    pub(super) fn index_of(&self, tick: u32) -> Result<usize> {
        self.film
            .views()
            .binary_search_by_key(&tick, View::tick)
            .ok()
            .context("Requested boundary is absent")
    }
    pub(super) fn jump(&mut self, index: usize) -> Result<()> {
        if self.index == index {
            self.notice = "AT THIS VIEW";
            return Ok(());
        }
        let view = &self.film.views()[index];
        let list = nearby(self.film, view)?;
        let old = self.cue();
        let sticky = old.subject;
        let next = preferred(&list, &self.brief, Some(sticky));
        // Carry a lens edit with the animal. If the bank would rise above
        // the eye at a later tick, fall back to a fresh angle.
        let cue = Cue {
            tick: view.tick(),
            ..old
        };
        if next == old.subject && cue.camera(self.film).is_ok() {
            self.camera.cues[0] = cue;
        } else {
            self.camera = suggest(self.film, index, next)?;
            self.notice = if next != sticky {
                "SUBJECT AWAY"
            } else {
                "REFRAMED"
            };
        }
        self.index = index;
        Ok(())
    }
    pub(super) fn next_motion(&mut self) -> Result<()> {
        let who = self.actor()?.body;
        for (i, view) in self.film.views().iter().enumerate().skip(self.index + 1) {
            if let Some(&a) = view.actors().iter().find(|a| a.body.id == who.id)
                && a.body.motion != who.motion
                && camera::distance(a, camera::actor(view, camera::observer_id(self.film))?)
                    <= camera::NEAR
            {
                return self.jump(i);
            }
        }
        self.notice = "NO LATER CHANGE";
        Ok(())
    }
    pub(super) fn track(&mut self) -> Result<()> {
        let list = nearby(self.film, self.view())?;
        let id = self.taken.first().map(|c| c.subject).or(self.brief.subject);
        let target = preferred(&list, &self.brief, id);
        if id.is_some_and(|i| i != target) {
            self.notice = "SUBJECT AWAY"
        } else {
            self.look(target)?
        }
        Ok(())
    }
    pub(super) fn look(&mut self, id: u64) -> Result<()> {
        self.camera = suggest(self.film, self.index, id)?;
        Ok(())
    }
    pub(super) fn cycle(&mut self, back: bool) -> Result<()> {
        let list = nearby(self.film, self.view())?;
        let i = list
            .iter()
            .position(|a| a.body.id == self.cue().subject)
            .context("Missing current subject")?;
        let n = list.len();
        let next = if back { (i + n - 1) % n } else { (i + 1) % n };
        self.look(list[next].body.id)
    }
    pub(super) fn adjust(&mut self, action: Action) {
        use Action::*;
        let mut cue = self.cue();
        match action {
            OrbitLeft | OrbitRight => {
                let [x, y, z] = cue.eye_m;
                let (s, c) = if action == OrbitLeft {
                    (-0.17364818, 0.9848077)
                } else {
                    (0.17364818, 0.9848077)
                };
                cue.eye_m = [c * x + s * z, y, c * z - s * x];
            }
            Higher => cue.eye_m[1] += 0.32,
            Lower => cue.eye_m[1] -= 0.32,
            Wider => cue.fov_y += 3.,
            Closer => cue.fov_y -= 3.,
            _ => unreachable!(),
        }
        if cue.eye_m[1] < -0.8 || cue.eye_m[1] > 8.0 || cue.camera(self.film).is_err() {
            self.notice = "LENS LIMIT"
        } else {
            self.camera.cues[0] = cue;
        }
    }
}
