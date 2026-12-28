//! One swap chain for the depot, the trail and the guardian.
use super::*;
use crate::{
    Image, Take,
    road::{Road, Tour},
};
use std::path::Path;

pub(super) fn backdrop(game: &Session, tape: &Playback, size: [u32; 2]) -> Result<Image> {
    use taktvale_bellback::{journey::Trip, math::Y};
    let camera = game
        .scene
        .shots
        .iter()
        .find(|s| s.id == "supply-camp")
        .map_or(
            Camera {
                focus: crate::scene::Focus::Player,
                subject: None,
                azimuth: 56.,
                elevation: 13.,
                distance: 10.6,
                height: 1.35,
                fov: 46.,
            },
            |s| s.camera,
        );
    let trip = Trip::new(tape.trip.game(), game.scene.seat)?;
    let mut lens = camera.road(&trip, size, &game.scene.landmarks);
    // Frame the seat in the uncovered part of the view without moving
    // the collision-tested eye or changing any of the play cameras.
    let shift = 0.245 * lens.aspect.min(1.8) / lens.focal;
    lens.forward = (lens.forward - lens.right * shift).unit();
    lens.right = lens.forward.cross(Y).unit();
    lens.up = lens.right.cross(lens.forward);
    game.compose(tape, camera, size, Mode::Colour, false, Some(lens))
}

pub(crate) fn preview(game: &Session, road: Road<'_>, output: &Path) -> Result<Value> {
    let size = game.scene.size;
    let image = backdrop(game, &Playback::new(&game.take)?, size)?;
    let mut report = road.report();
    let overlay = hud::road::draw(size, &report, Default::default());
    report["preview"] = crate::display::shot(game, 0, &image, &overlay.data, output)?;
    Ok(report)
}

struct Caravan<'a, 'b> {
    p: Player<&'a mut Session>,
    road: Road<'b>,
    out: &'a Path,
    tour: Option<Tour<'a>>,
    home: Option<Take>,
    boards: u32,
}

impl Caravan<'_, '_> {
    fn change(&mut self, tape: Playback) -> Result<()> {
        let p = &mut self.p;
        let terrain = ground(p.session)?;
        p.view
            .as_mut()
            .context("No campaign window")?
            .stage
            .replace_painted(&terrain.data)?;
        p.release();
        p.tape = tape;
        p.last = p.session.take.local().tick;
        p.camera = p.session.scene.camera;
        p.paused = true;
        p.guide = false;
        p.zones = false;
        p.marks = false;
        p.control = None;
        p.pacer.invalidate();
        Ok(())
    }
    fn depart(&mut self, guide: bool) -> Result<()> {
        let (take, tape) = self
            .road
            .departure_with(|take| self.p.session.playback(take))?;
        self.home = Some(std::mem::replace(&mut self.p.session.take, take));
        self.change(tape)?;
        self.p.take()?;
        if guide {
            self.p.input(KeyCode::KeyG, true)?;
        }
        Ok(())
    }
    fn record(&mut self) -> Result<()> {
        let p = &self.p;
        self.road.store(
            self.out,
            &p.session.take,
            &p.tape,
            p.control.as_ref().context("No active party")?,
        )
    }
    fn dock(&mut self) -> Result<()> {
        ensure!(self.p.done(), "The party is still on the trail");
        self.record()?;
        self.p.session.take = self.home.take().context("Missing home camp")?;
        self.change(Playback::new(&self.p.session.take)?)
    }
    fn board(&mut self) -> Result<()> {
        let p = &mut self.p;
        let now = Instant::now();
        if !p.smoke && p.wake(now) != Wake::Draw {
            return Ok(());
        }
        p.pacer.began(now, p.state());
        let image = backdrop(p.session, &p.tape, p.size)?;
        let overlay = (!p.menu.visible())
            .then(|| hud::road::draw(p.size, &self.road.report(), Some(&p.menu)));
        p.present(0, &image, overlay.as_ref())?;
        let v = p.view.as_ref().unwrap();
        let name = self.road.status["title"].as_str().unwrap();
        let tag = p.menu.language().tag();
        let title = hud::road::title("", name).render(tag);
        let camp = crate::game_text::Message::SupplyCamp.render(tag);
        v.window
            .set_title(&format!("Taktvale   /   {title}   /   {camp}"));
        self.boards += 1;
        Ok(())
    }
    fn key(&mut self, key: KeyCode) -> Result<()> {
        match key {
            KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                if self.road.cycle(key == KeyCode::ArrowRight) {
                    self.p.pacer.invalidate();
                }
            }
            KeyCode::Enter | KeyCode::KeyG
                if self.road.choice().is_some_and(|c| c["ready"] == true) =>
            {
                self.depart(key == KeyCode::KeyG)?;
            }
            _ => {}
        }
        Ok(())
    }
    fn handle(&mut self, event: &ActiveEventLoop, message: WindowEvent) -> Result<()> {
        if self.p.smoke {
            return Ok(());
        }
        if self.home.is_some() {
            self.p.handle(event, message)?;
            if self.p.done() {
                self.dock()?
            }
            return Ok(());
        }
        match message {
            WindowEvent::RedrawRequested => self.board(),
            WindowEvent::KeyboardInput { event: ref key, .. }
                if self.p.menu.visible() || key.physical_key == PhysicalKey::Code(KeyCode::F4) =>
            {
                self.p.handle(event, message)
            }
            WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
                if self.p.menu.visible() =>
            {
                self.p.handle(event, message)
            }
            WindowEvent::KeyboardInput {
                event: k,
                is_synthetic: false,
                ..
            } if self.p.active && !k.repeat && k.state.is_pressed() => {
                if self.p.menu.mouse() {
                    self.p.pacer.invalidate();
                }
                match k.physical_key {
                    PhysicalKey::Code(KeyCode::Escape) => event.exit(),
                    PhysicalKey::Code(key) => self.key(key)?,
                    _ => {}
                }
                Ok(())
            }
            WindowEvent::CloseRequested
            | WindowEvent::Resized(_)
            | WindowEvent::Focused(_)
            | WindowEvent::Occluded(_) => self.p.handle(event, message),
            _ => Ok(()),
        }
    }
    fn schedule(&mut self, event: &ActiveEventLoop) -> Result<()> {
        if let Some(key) = self.p.controls(self.home.is_none())? {
            self.key(key)?;
        }
        self.p.schedule(event)?;
        if self.home.is_some() && self.p.done() && !event.exiting() {
            self.dock()?;
        }
        Ok(())
    }

    fn rehearse(&mut self, tour: &Tour<'_>) -> Result<()> {
        for (i, id) in tour.legs.iter().enumerate() {
            self.road.select(id)?;
            self.board()?;
            self.key(KeyCode::KeyG)?;
            ensure!(self.p.guide, "Supplies missing for {id}");
            let start = self.p.tape.boundary();
            let stop = tour.target(i, start)?;
            let end = stop.unwrap_or(self.p.session.take.local().mission.ticks);
            self.p.paint()?;
            let middle = start + (end - start).min(1024);
            self.p.advance(middle - start)?;
            self.p.paint()?;
            if !self.p.done() && middle < end {
                self.p.advance(end - middle)?;
                self.p.paint()?;
            }
            if stop.is_some() {
                ensure!(
                    !self.p.done(),
                    "Choose a stop before the end of the chapter"
                );
                return Ok(());
            }
            self.dock()?;
            if self.road.failed {
                break;
            }
        }
        self.board()
    }
}

impl ApplicationHandler<Notice> for Caravan<'_, '_> {
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if let Err(error) = self.p.open(event) {
            self.p.stop(event, error);
        }
    }
    fn suspended(&mut self, event: &ActiveEventLoop) {
        self.p.suspended(event);
    }
    fn window_event(&mut self, event: &ActiveEventLoop, _: WindowId, message: WindowEvent) {
        if !event.exiting()
            && let Err(error) = self.handle(event, message)
        {
            self.p.stop(event, error);
        }
    }
    fn about_to_wait(&mut self, event: &ActiveEventLoop) {
        if !event.exiting() && self.p.view.is_some() {
            if let Some(tour) = self.tour.take() {
                if let Err(error) = self.rehearse(&tour) {
                    self.p.stop(event, error);
                }
                event.exit();
            } else if let Err(error) = self.schedule(event) {
                self.p.stop(event, error);
            }
        }
        if event.exiting() {
            event.set_control_flow(ControlFlow::Poll);
        }
    }
}

pub(crate) fn play(
    mut game: Session,
    road: Road<'_>,
    out: &Path,
    tour: Option<Tour<'_>>,
) -> Result<Value> {
    let smoke = tour.is_some();
    let tape = Playback::new(&game.take)?;
    let mut p = Player::new(&mut game, tape, None, smoke)?;
    p.paused = true;
    let mut trip = Caravan {
        p,
        road,
        out,
        tour,
        home: None,
        boards: 0,
    };
    let events = EventLoop::<Notice>::with_user_event().build()?;
    std::fs::create_dir(out).context("Choose a new journey folder")?;
    let run = events.run_app(&mut trip);
    if let Some(error) = trip.p.error.take() {
        return Err(error);
    }
    if trip.home.is_some() {
        trip.record()?
    }
    let mut report = trip.road.close(out)?;
    run?;
    let p = &mut trip.p;
    let view = p.view.as_mut().context("Window did not open")?;
    report["display"] = json!({"renderer":finish(&mut view.stage)?,"frames":p.frames,
        "boards":trip.boards,"occluded":p.occluded,"size":p.size,"tour":smoke});
    if smoke {
        ensure!(
            trip.tour.is_none() && trip.boards > 0,
            "Road tour interrupted"
        );
        report["ok"] = json!(!trip.road.failed);
    }
    Ok(report)
}
