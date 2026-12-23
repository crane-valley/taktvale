pub use crate::mesh::Mode;

#[path = "../../src/expedition/battle/beast.rs"]
#[allow(dead_code, reason = "The viewer also uses standalone guardian studies")]
mod beast;
#[path = "../../src/expedition/battle/kinetics.rs"]
pub mod kinetics;
#[path = "../../src/expedition/battle/models.rs"]
pub mod models;
pub mod physics;
#[path = "../../src/expedition/battle/space.rs"]
mod space;
#[path = "../../src/expedition/battle/streak.rs"]
mod streak;
#[path = "../../src/expedition/battle/tells.rs"]
mod tells;

use space::{aim, units};

impl models::Encounter {
    /// The second value delimits the guardian geometry for line-of-sight tests.
    pub fn present_parts(
        &self,
        h: &taktvale_action::hunt::Hunt,
        slot: usize,
        mode: Mode,
        markers: bool,
        motion: models::Presentation<'_>,
    ) -> (crate::mesh::Mesh, u32) {
        self.team(h, slot).compose_parts(mode, markers, motion)
    }
}

#[cfg(test)]
mod tests {
    use super::{Mode, models::Encounter};
    use crate::{
        rig::{Batch, Book},
        wind::{Volume, Weather},
    };
    use anyhow::Result;
    use taktvale_action::hunt::{self, Hunt, Script};

    fn word(bytes: &[u8], i: usize) -> u32 {
        u32::from_le_bytes(bytes[4 * i..4 * (i + 1)].try_into().unwrap())
    }

    fn check_batch(batch: &Batch, poses: usize) {
        assert_eq!(batch.poses.len(), poses * 112);
        let mut offset = 0;
        let mut tile = 0;
        for (i, p) in batch.poses.as_chunks::<112>().0.iter().enumerate() {
            assert_eq!(word(p, 1), offset);
            assert_eq!(word(p, 3), tile);
            let count = word(p, 2);
            assert!(count > 0);
            offset += count;
            for _ in 0..count.div_ceil(128) {
                assert_eq!(word(&batch.tiles, tile as usize), i as u32);
                tile += 1;
            }
        }
        assert_eq!(batch.vertices, offset);
        assert_eq!(batch.tiles.len(), tile as usize * 4);
    }

    #[test]
    fn real_parts_pose_four_travelers_and_the_guardian() -> Result<()> {
        let book = Book::new()?;
        assert!(!book.bytes.is_empty());
        let spans: Vec<_> = book.spans().collect();
        assert!(spans.len() > 20);
        for (first, count) in spans {
            assert!((first + count) as usize * 4 <= book.bytes.len());
            for word_index in first..first + count {
                assert!(
                    (word(&book.bytes, word_index as usize) as usize + 4) * 4 <= book.bytes.len()
                );
            }
        }
        let hunt = Hunt::new(Script::read(hunt::SAMPLE.as_bytes())?)?;
        let mesh = Encounter::default().compose(&hunt, 0, Mode::Colour, true);
        assert!(!mesh.data.is_empty());
        assert_eq!(mesh.draws.iter().filter(|p| p.name() == "tunic").count(), 4);
        assert!(mesh.draws.iter().any(|p| p.name() == "visor"));
        let calm = book.batch(&mesh, &Volume::default())?;
        check_batch(&calm, mesh.draws.len());
        let mut wind = Volume::default();
        wind.refresh(
            Weather::read("gale")?,
            0.5,
            mesh.draws[0].point(Default::default()),
            &mesh.gusts,
        );
        let moving = book.batch(&mesh, &wind)?;
        assert_ne!(moving.poses, calm.poses);
        assert_eq!(moving.tiles, calm.tiles);
        Ok(())
    }

    #[test]
    fn builds_weapon_and_contact_geometry_from_real_combat() -> Result<()> {
        let mut hunt = Hunt::new(Script::read(hunt::SAMPLE.as_bytes())?)?;
        let mut encounter = Encounter::default();
        let mut cast = false;
        for _ in 0..180 {
            let before = *hunt.state();
            let (_, checks) = hunt.inspect(hunt.scripted())?;
            encounter.advance(&before, &hunt, &checks);
            cast |= hunt.state().boss.cast.is_some();
            if checks
                .iter()
                .any(|check| check.result == hunt::Decision::Hit)
            {
                let mesh = encounter.compose(&hunt, 0, Mode::Colour, true);
                assert!(!mesh.sources.is_empty());
                assert!(!mesh.gusts.is_empty());
                assert!(!mesh.data.is_empty());
                let book = Book::new()?;
                check_batch(&book.batch(&mesh, &Volume::default())?, mesh.draws.len());
                let contact = encounter.compose(&hunt, 0, Mode::Contact, true);
                assert!(contact.draws.is_empty());
                assert!(!contact.data.is_empty());
                return Ok(());
            }
        }
        anyhow::bail!("Expected a combat contact in the sample (guardian cast: {cast})");
    }
}
