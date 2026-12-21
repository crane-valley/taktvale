use super::{
    decorate,
    editor::Editor,
    ink::{Fonts, Pt, SIDE},
    ui,
    ui::{Entry, Layout, Size},
};
use crate::{
    actors, capture,
    gpu::{
        Frame,
        panel::{Board, SCREEN},
    },
    world::Stage,
};
use anyhow::{Result, ensure};
use std::{path::Path, sync::Arc};
use winit::window::Window;

pub(super) struct Preview {
    pub board: Board,
    stage: Stage,
    pub fonts: Fonts,
}
impl Preview {
    pub fn new(ed: &Editor, window: Option<Arc<Window>>) -> Result<Self> {
        let stage = Stage::build(&ed.p().garden.base())?;
        ensure!(stage.origin == [0; 3], "Expected local studio coordinates");
        let fonts = Fonts::load()?;
        let board = Board::open(window, &stage.geometry, &fonts.atlas, SIDE)?;
        Ok(Self {
            board,
            stage,
            fonts,
        })
    }
    pub fn panel(&self, ed: &Editor, size: Size, cursor: Pt, edit: Option<&Entry>) -> Layout {
        ui::draw(&self.fonts, size, ed, cursor, edit)
    }
    fn frame<T>(
        &mut self,
        ed: &Editor,
        submit: impl FnOnce(&Board, &Frame<'_>) -> Result<T>,
    ) -> Result<T> {
        let lens = ed.view()?;
        let mut moving = actors::actors(&ed.s.track.room, &self.stage, &ed.s.play, ed.mode);
        decorate(&ed.p().props, &mut moving);
        self.board.gpu.set_light(ed.p().light as u8);
        submit(
            &self.board,
            &Frame {
                lens,
                focus: self.stage.focus,
                seconds: ed.s.play.state().tick as f32 / 60.,
                mode: ed.mode,
                moving: &moving,
                overlay: &[],
            },
        )
    }
    pub fn show(&mut self, ed: &Editor, layout: &Layout) -> Result<bool> {
        self.frame(ed, |board, frame| board.present(frame, &layout.data))
    }
    pub fn save(&mut self, ed: &Editor, out: &Path) -> Result<()> {
        let layout = self.panel(ed, Size::new(SCREEN, 1.), [-1., -1.], None);
        let (panel, scene) = self.frame(ed, |board, frame| board.pixels(frame, &layout.data))?;
        ed.s.export(out)?;
        capture::png_at(&out.join("studio.png"), &panel, SCREEN)?;
        capture::png(&out.join("view.png"), &scene)?;
        super::proof::record(&ed.s, ed.mode, &self.board.gpu, out, &scene, Some(&panel))
    }
}
