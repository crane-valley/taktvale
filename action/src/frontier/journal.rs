//! A portable replay prefix. The world is rebuilt only from admitted commands.
use super::*;
pub const MAX_SAVE: usize = MAX_BYTES + 4 * MAX_TICKS as usize + 4096;
const GLYPHS: &[u8; 63] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-";
const BUTTONS: [Button; 7] = [
    Button::Wait,
    Button::Use,
    Button::Eat,
    Button::Light,
    Button::Heavy,
    Button::Dodge,
    Button::Jump,
];

impl Input {
    pub fn code(self) -> Result<u8> {
        if !self.valid() {
            return Err("invalid_control");
        }
        let index = BUTTONS
            .iter()
            .position(|v| *v == self.button)
            .ok_or("invalid_control")?;
        Ok((index as u8) * 9 + ((self.z + 1) * 3 + self.x + 1) as u8)
    }
    pub fn unpack(code: u8) -> Result<Self> {
        let button = BUTTONS
            .get(usize::from(code / 9))
            .copied()
            .ok_or("invalid_control")?;
        Ok(Self {
            x: (code % 3) as i8 - 1,
            z: (code / 3 % 3) as i8 - 1,
            button,
        })
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    pub version: u8,
    pub mission: Mission,
    pub source: String,
    pub tick: u32,
    pub lanes: [String; 4],
    pub trace: String,
    pub state: String,
}
impl Save {
    pub fn read(data: &[u8]) -> Result<Self> {
        if data.len() > MAX_SAVE {
            return Err("input_limit");
        }
        let s: Self = serde_json::from_slice(data).map_err(|_| "invalid_save")?;
        if serde_json::from_slice::<serde_json::Value>(data).map_err(|_| "invalid_save")?
            != serde_json::json!(s)
        {
            return Err("invalid_save");
        }
        s.check()?;
        Ok(s)
    }
    fn check(&self) -> Result<()> {
        if self.version != 1 {
            return Err("save_version");
        }
        if self.tick > MAX_TICKS
            || self.tick > self.mission.ticks
            || self.lanes.iter().any(|s| s.len() != self.tick as usize)
        {
            return Err("invalid_lanes");
        }
        if serde_json::to_vec(&self.mission).unwrap().len() > MAX_BYTES {
            return Err("input_limit");
        }
        if self.mission.digest() != self.source {
            return Err("mission_changed");
        }
        Ok(())
    }
    pub fn at(&self, tick: u32) -> Result<Commands> {
        if tick >= self.tick {
            return Err("end_of_tape");
        }
        let mut frame = [Input::default(); 4];
        for (lane, out) in self.lanes.iter().zip(&mut frame) {
            let symbol = lane.as_bytes().get(tick as usize).ok_or("invalid_lanes")?;
            let index = GLYPHS
                .iter()
                .position(|c| c == symbol)
                .ok_or("invalid_lanes")?;
            *out = Input::unpack(index as u8)?;
        }
        Ok(frame)
    }
    pub(super) fn begin_replay(&self) -> Result<Journal> {
        self.check()?;
        let log = Journal::new(self.mission.clone())?;
        if log.game.mission() != &self.mission {
            return Err("noncanonical_mission");
        }
        Ok(log)
    }
    pub(super) fn check_replay(&self, log: &Journal) -> Result<()> {
        if log.game.trace() != self.trace || log.game.digest() != self.state {
            return Err("replay_diverged");
        }
        Ok(())
    }
    pub fn verify(&self) -> Result<Journal> {
        self.verify_with((), |_, _, _| {}).map(|(log, ())| log)
    }

    /// Build a private index during replay. Only use it after the final digests agree.
    pub fn verify_with<T>(
        &self,
        mut index: T,
        mut observe: impl FnMut(&mut T, &Game, &Events),
    ) -> Result<(Journal, T)> {
        let mut log = self.begin_replay()?;
        for t in 0..self.tick {
            let events = log.step(self.at(t)?)?;
            observe(&mut index, log.game(), &events);
        }
        self.check_replay(&log)?;
        Ok((log, index))
    }
}

pub struct Journal {
    game: Game,
    lanes: [String; 4],
}
impl Journal {
    pub fn new(mission: Mission) -> Result<Self> {
        let game = Game::new(mission)?;
        if serde_json::to_vec(game.mission()).unwrap().len() > MAX_BYTES {
            return Err("input_limit");
        }
        Ok(Self {
            game,
            lanes: Default::default(),
        })
    }
    pub fn game(&self) -> &Game {
        &self.game
    }
    fn append(&mut self, commands: Commands) {
        for (lane, c) in self.lanes.iter_mut().zip(commands) {
            lane.push(GLYPHS[c.code().expect("admitted input") as usize] as char);
        }
    }
    pub fn step(&mut self, commands: Commands) -> Result<Events> {
        let e = self.game.step(commands)?;
        self.append(commands);
        Ok(e)
    }
    pub fn inspect(&mut self, commands: Commands) -> Result<(Events, Vec<hunt::Check>)> {
        let result = self.game.inspect(commands)?;
        self.append(commands);
        Ok(result)
    }
    pub fn save(&self) -> Save {
        Save {
            version: 1,
            mission: self.game.mission().clone(),
            source: self.game.mission().digest(),
            tick: self.game.state().tick,
            lanes: self.lanes.clone(),
            state: self.game.digest(),
            trace: self.game.trace(),
        }
    }
}
