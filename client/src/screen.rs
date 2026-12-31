use std::{
    error::Error,
    iter::successors,
    time::{Duration, Instant},
};
use taktvale_frame::Fault;
use taktvale_gpu::{self as gpu, Acquired, Device, Surface};
use taktvale_shell::input::Input;

pub type Failure = Box<dyn Error + Send + Sync>;

/// Signalled when the display takes one more frame.
#[cfg(windows)]
pub type Ready = std::os::windows::io::OwnedHandle;
#[cfg(not(windows))]
#[derive(Debug)]
pub enum Ready {}

pub trait Paced: Device {
    /// `None` where presenting a frame waits for the display.
    fn paced(&self, surface: Surface) -> Option<Ready>;
}
#[cfg(all(windows, feature = "d3d12"))]
impl Paced for taktvale_d3d12::Direct3d12 {
    fn paced(&self, surface: Surface) -> Option<Ready> {
        self.frame_ready(surface).ok()
    }
}
#[cfg(feature = "vulkan")]
impl Paced for taktvale_vulkan::Vulkan {
    fn paced(&self, _: Surface) -> Option<Ready> {
        None
    }
}

/// How long to wait before the input of the next frame is read. The default does
/// not wait.
#[derive(Default, Debug)]
pub struct Wait {
    pub ready: Option<Ready>,
    /// The longest wait, also when `ready` is never signalled.
    pub rest: Duration,
}

pub struct Open<D, R> {
    pub device: D,
    pub surface: Surface,
    /// What the game made on the device.
    pub content: R,
}

const TRIES: u32 = 5;
const PAUSE: Duration = Duration::from_millis(300);
const LONGEST: Duration = Duration::from_secs(1);
const AWAY: Duration = Duration::from_secs(60);
const STABLE: u32 = 60;
const SHOWN: Duration = Duration::from_secs(1);
const SKIPPED: Duration = Duration::from_millis(10);
const HIDDEN: Duration = Duration::from_millis(16);

type Make<'w, D, R> = Box<dyn FnMut() -> Result<Open<D, R>, Failure> + 'w>;

/// The device of a window and everything on it. After a loss it makes all of it
/// again.
pub struct Screen<'w, D, R> {
    make: Make<'w, D, R>,
    open: Option<Open<D, R>>,
    fitted: [u32; 2],
    drawn: u32,
    tries: u32,
    away: Duration,
    again: Instant,
    cause: Option<String>,
    answer: Option<Acquired>,
}

impl<'w, D: Paced, R> Screen<'w, D, R> {
    /// Calls `make` now and after every loss. An error of the first call comes
    /// back at once.
    pub fn open(
        mut make: impl FnMut() -> Result<Open<D, R>, Failure> + 'w,
    ) -> Result<Self, Failure> {
        Ok(Self {
            open: Some(make()?),
            make: Box::new(make),
            fitted: [0; 2],
            drawn: 0,
            tries: 0,
            away: Duration::ZERO,
            again: Instant::now(),
            cause: None,
            answer: Some(Acquired::Ready),
        })
    }

    /// `None` while the device is lost. The player sees nothing new then, so a
    /// game that can stop its clock should do so, and leave out the first step
    /// after that, which holds the time it took to open the device.
    pub fn get(&mut self) -> Option<&mut Open<D, R>> {
        self.open.as_mut()
    }
    /// Why the device was last lost. What fails before the new one has drawn for
    /// a while does not replace it.
    pub fn cause(&self) -> Option<&str> {
        self.cause.as_deref()
    }

    /// Fits the surface to the window and calls `draw`, unless the window is
    /// hidden. A lost device or one without memory counts as `Skip`. The next
    /// calls open it again instead of drawing, with growing pauses, also after an
    /// error of `make`. The error comes back when that fails too often, or after a
    /// minute while no device can be opened, as during the update of a driver.
    /// Every other error of `draw` comes back at once.
    pub fn draw(
        &mut self,
        input: &Input,
        draw: impl FnOnce(&mut Open<D, R>) -> Result<Acquired, Failure>,
    ) -> Result<Acquired, Failure> {
        self.answer = None;
        if input.hidden {
            return Ok(Acquired::Skip);
        }
        let Some(open) = &mut self.open else {
            return self.reopen();
        };
        let attempt = || {
            if self.fitted != input.size {
                open.device.resize_surface(open.surface, input.size)?;
                self.fitted = input.size
            }
            draw(open)
        };
        let answer = match attempt() {
            Err(why) if ended(&*why) => return self.lose(why),
            answer => answer?,
        };
        self.answer = Some(answer);
        match answer {
            Acquired::Ready => {
                self.drawn = self.drawn.saturating_add(1);
                if self.drawn >= STABLE {
                    self.tries = 0
                }
            }
            Acquired::Resize => self.fitted = [0; 2],
            Acquired::Skip => {}
        }
        Ok(answer)
    }

    fn reopen(&mut self) -> Result<Acquired, Failure> {
        self.answer = Some(Acquired::Skip);
        let start = Instant::now();
        if start < self.again {
            return Ok(Acquired::Skip);
        }
        match (self.make)() {
            Ok(open) => {
                self.open = Some(open);
                (self.fitted, self.drawn) = ([0; 2], 0);
                self.away = Duration::ZERO;
                self.answer = Some(Acquired::Ready);
                Ok(Acquired::Skip)
            }
            Err(why) if absent(&*why) => {
                self.away += start.elapsed();
                if self.away >= AWAY {
                    return Err(self.over(why.to_string()));
                }
                let pause = (self.away + PAUSE).min(LONGEST);
                self.again = Instant::now() + pause;
                self.away += pause;
                Ok(Acquired::Skip)
            }
            Err(why) => self.lose(why),
        }
    }

    fn lose(&mut self, why: Failure) -> Result<Acquired, Failure> {
        (self.open, self.answer) = (None, Some(Acquired::Skip));
        let why = why.to_string();
        if self.tries == TRIES {
            return Err(self.over(why));
        }
        if self.tries == 0 {
            self.cause = Some(why)
        }
        self.again = Instant::now() + PAUSE * self.tries;
        self.tries += 1;
        Ok(Acquired::Skip)
    }
    fn over(&self, why: String) -> Failure {
        match &self.cause {
            Some(first) if *first != why => format!("{first}; {why}").into(),
            _ => why.into(),
        }
    }

    /// What the next frame waits for. That includes the first one on a device.
    pub fn wait(&self) -> Wait {
        let rest = |rest| Wait { ready: None, rest };
        match self.answer {
            None => rest(HIDDEN),
            Some(Acquired::Skip) => rest(SKIPPED),
            Some(Acquired::Resize) => Wait::default(),
            Some(Acquired::Ready) => {
                let open = self.open.as_ref();
                let ready = open.and_then(|o| o.device.paced(o.surface));
                Wait {
                    rest: if ready.is_some() {
                        SHOWN
                    } else {
                        Duration::ZERO
                    },
                    ready,
                }
            }
        }
    }
}

fn of_device<'a>(why: &'a (dyn Error + 'static)) -> Option<&'a gpu::Error> {
    successors(Some(why), |&e| e.source()).find_map(|e| match e.downcast_ref() {
        Some(Fault::Device(e)) => Some(e),
        _ => e.downcast_ref(),
    })
}
fn ended(why: &(dyn Error + 'static)) -> bool {
    let known = of_device(why);
    known.is_some_and(|e| matches!(e, gpu::Error::Lost(_) | gpu::Error::OutOfMemory(_)))
}
fn absent(why: &(dyn Error + 'static)) -> bool {
    let known = of_device(why);
    known.is_some_and(|e| matches!(e, gpu::Error::Lost(_) | gpu::Error::Unsupported(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, thread::sleep};
    use taktvale_gpu::Format;
    use taktvale_gpu_null::{Config, NullDevice};

    impl Paced for NullDevice {
        fn paced(&self, _: Surface) -> Option<Ready> {
            None
        }
    }

    fn made(content: u32) -> Result<Open<NullDevice, u32>, Failure> {
        let mut device = NullDevice::new(Config::default())?;
        let surface = device.create_surface(Format::Rgba8Unorm, [1; 2])?;
        Ok(Open {
            device,
            surface,
            content,
        })
    }
    fn window(size: [u32; 2]) -> Input {
        Input {
            size,
            ..Default::default()
        }
    }

    #[test]
    fn the_surface_follows_the_window_and_a_hidden_one_draws_nothing() {
        let mut screen = Screen::open(|| made(0)).unwrap();
        for size in [[320, 200], [400, 300]] {
            screen.draw(&window(size), |_| Ok(Acquired::Skip)).unwrap();
            let open = screen.get().unwrap();
            assert_eq!(open.device.surface(open.surface).unwrap().size, size)
        }
        let hidden = Input {
            hidden: true,
            ..window([400, 300])
        };
        let answer = screen.draw(&hidden, |_| panic!("drawn"));
        assert_eq!(answer.unwrap(), Acquired::Skip);
        assert_eq!(screen.wait().rest, HIDDEN)
    }

    #[test]
    fn a_lost_device_comes_back_with_new_content() {
        let count = Cell::new(0);
        let make = || {
            count.set(count.get() + 1);
            made(count.get())
        };
        let mut screen = Screen::open(make).unwrap();
        assert_eq!(screen.wait().rest, Duration::ZERO);
        let input = window([8; 2]);
        for wrap in [|e| Failure::from(Fault::Device(e)), |e| Failure::from(e)] {
            let before = screen.get().unwrap().content;
            let lost = screen.draw(&input, |open| {
                open.device.lose("unplugged");
                Err(wrap(open.device.record().map(|_| ()).unwrap_err()))
            });
            assert_eq!(lost.unwrap(), Acquired::Skip);
            assert!(screen.get().is_none());
            assert!(screen.cause().unwrap().contains("unplugged"));
            screen.again = Instant::now();
            let opened = screen.draw(&input, |_| panic!("drawn"));
            assert_eq!(opened.unwrap(), Acquired::Skip);
            assert_eq!(screen.get().unwrap().content, before + 1);
            assert_eq!(screen.wait().rest, Duration::ZERO);
            let drawn = screen.draw(&input, |_| Ok(Acquired::Ready));
            assert_eq!(drawn.unwrap(), Acquired::Ready)
        }
    }

    #[test]
    fn content_that_fails_too_often_ends_the_game_with_both_reasons() {
        let asset = || Failure::from("no such asset");
        let memory = || Failure::from(gpu::Error::OutOfMemory("content".into()));
        for why in [asset, memory] {
            let first = Cell::new(true);
            let make = || match first.replace(false) {
                true => made(0),
                false => Err(why()),
            };
            let mut screen = Screen::open(make).unwrap();
            let input = window([8; 2]);
            let mut answer = screen.draw(&input, |_| Err(gpu::Error::Lost("driver".into()).into()));
            for _ in 0..TRIES {
                assert_eq!(answer.unwrap(), Acquired::Skip);
                assert!(screen.wait().rest <= SKIPPED);
                screen.again = Instant::now();
                answer = screen.draw(&input, |_| panic!("drawn"))
            }
            let said = answer.unwrap_err().to_string();
            assert_eq!(
                said,
                format!("{}; {}", gpu::Error::Lost("driver".into()), why())
            )
        }
    }

    #[test]
    fn a_device_may_stay_away_for_a_minute_after_every_loss() {
        let there = Cell::new(true);
        let make = || match there.get() {
            true => made(0),
            false => Err(gpu::Error::unsupported("no adapter").into()),
        };
        let mut screen = Screen::open(make).unwrap();
        let input = window([8; 2]);
        let lose = |screen: &mut Screen<_, _>| {
            let lost = |_: &mut _| Err(gpu::Error::Lost("driver".into()).into());
            assert_eq!(screen.draw(&input, lost).unwrap(), Acquired::Skip)
        };
        let again = |screen: &mut Screen<_, _>| {
            screen.again = Instant::now();
            let answer = screen.draw(&input, |_| panic!("drawn"));
            let pause = screen.again.saturating_duration_since(Instant::now());
            assert!(pause <= LONGEST);
            answer.map(|_| pause)
        };
        for _ in 0..2 {
            lose(&mut screen);
            there.set(false);
            for _ in 0..50 {
                again(&mut screen).unwrap();
                assert!(screen.get().is_none())
            }
            there.set(true);
            again(&mut screen).unwrap();
            assert!(screen.get().is_some())
        }
        lose(&mut screen);
        there.set(false);
        let mut rested = Duration::ZERO;
        let said = loop {
            match again(&mut screen) {
                Ok(pause) => rested += pause,
                Err(why) => break why.to_string(),
            }
            assert!(rested <= AWAY + LONGEST)
        };
        assert!(rested > AWAY - LONGEST, "{rested:?}");
        assert!(
            said.contains("driver") && said.contains("no adapter"),
            "{said}"
        )
    }

    #[test]
    fn a_pause_comes_before_the_second_try() {
        let mut screen = Screen::open(|| made(0)).unwrap();
        let input = window([8; 2]);
        let lose = |screen: &mut Screen<_, _>| {
            let lost = |_: &mut _| Err(gpu::Error::Lost("driver".into()).into());
            screen.draw(&input, lost).unwrap()
        };
        let again = |screen: &mut Screen<_, _>| {
            let answer = screen.draw(&input, |_| panic!("drawn"));
            assert_eq!(answer.unwrap(), Acquired::Skip);
            screen.get().is_some()
        };
        lose(&mut screen);
        assert!(again(&mut screen));
        lose(&mut screen);
        assert!(!again(&mut screen));
        sleep(PAUSE);
        assert!(again(&mut screen))
    }

    #[test]
    fn a_mistake_is_no_loss() {
        assert!(Screen::<NullDevice, ()>::open(|| Err("no window".into())).is_err());
        let mut screen = Screen::open(|| made(0)).unwrap();
        for why in [
            Failure::from("no such asset"),
            Fault::Misuse("a cycle".into()).into(),
            gpu::Error::invalid("a stale handle").into(),
        ] {
            let said = why.to_string();
            let answer = screen.draw(&window([8; 2]), |_| Err(why));
            assert_eq!(answer.unwrap_err().to_string(), said);
            assert!(screen.get().is_some())
        }
    }
}
