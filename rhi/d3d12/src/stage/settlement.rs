//! Settlement-specific bindings in the second frame block.
mod wind;
use super::{Frame, Output, Pose, Presentation, ScopedStage, Shading};
use anyhow::{Result, ensure};
pub(super) use wind::Wind;
pub use wind::WindField;

/// An unshadowed local light with a finite radius in metres.
#[derive(Clone, Copy, Debug)]
pub struct PointLight {
    pub position: [f32; 3],
    pub radius: f32,
    pub intensity: [f32; 3],
}

/// Ground contacts are (x, y, z, radius) in metres. Set a focus only for
/// follow cameras. A depth inspection always displays the full scene.
#[derive(Default, Debug)]
pub struct SettlementView<'a> {
    pub contacts: &'a [[f32; 4]],
    pub lights: &'a [PointLight],
    pub focus: Option<[f32; 3]>,
    pub depth: bool,
    pub wind: Option<WindField<'a>>,
    pub lamp_spread: f32,
}

impl SettlementView<'_> {
    pub(super) fn pack(&self) -> Result<[u8; 256]> {
        ensure!(
            self.contacts.len() <= 4 && self.lights.len() <= 4,
            "Expected at most four contacts and four fill lights"
        );
        let mut rows = [[0_f32; 4]; 16];
        for (dst, &[x, y, z, r]) in rows.iter_mut().zip(self.contacts) {
            ensure!((0.01..=4.).contains(&r), "Invalid contact radius");
            *dst = [x, y, z, (r * r).recip()];
        }
        // Leave row four zero so the shared contact loop always stops before the lights.
        for (pair, light) in rows[5..13]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(self.lights)
        {
            let [x, y, z] = light.position;
            let [r, g, b] = light.intensity;
            ensure!(
                (0.01..=256.).contains(&light.radius) && light.intensity.iter().all(|&c| c >= 0.),
                "Invalid fill light"
            );
            pair[0] = [x, y, z, light.radius.recip().powi(2)];
            pair[1] = [r, g, b, 0.];
        }
        ensure!(
            (0.0..=1.0).contains(&self.lamp_spread),
            "Invalid lamp spread"
        );
        let [x, y, z] = self.wind.map_or([0.; 3], |v| v.origin_cell);
        rows[13] = [x, y, z, self.lamp_spread];
        rows[14][0] = if self.depth { 1. } else { 0. };
        if let Some([x, y, z]) = self.focus {
            rows[15] = [x, y, z, 1.];
        }
        let mut out = [0; 256];
        for (&v, slot) in rows.as_flattened().iter().zip(out.as_chunks_mut::<4>().0) {
            ensure!(v.is_finite(), "Invalid settlement frame data");
            *slot = v.to_le_bytes();
        }
        Ok(out)
    }
}

impl ScopedStage<'_> {
    pub fn present_settlement(
        &mut self,
        frame: &Frame<'_>,
        pose: Pose<'_>,
        view: &SettlementView<'_>,
    ) -> Result<Presentation> {
        ensure!(
            matches!(self.0.resources.output, Output::Display(_))
                && self.0.resources.shading == Shading::Settlement,
            "Expected a settlement window"
        );
        self.render(frame, pose.into(), false, Some(view), &[])
    }
    pub fn capture_settlement(
        &mut self,
        frame: &Frame<'_>,
        pose: Pose<'_>,
        view: &SettlementView<'_>,
    ) -> Result<Vec<u8>> {
        ensure!(
            self.0.resources.shading == Shading::Settlement,
            "Expected a settlement stage"
        );
        self.read_frame(frame, pose.into(), Some(view), &[])
    }
    pub fn wind_uploads(&self) -> u64 {
        self.0
            .resources
            .targets
            .wind
            .as_ref()
            .map_or(0, |v| v.uploads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contacts_terminate_before_lights_and_bad_data_is_rejected() -> Result<()> {
        let bulb = PointLight {
            position: [1., 2., 3.],
            radius: 2.,
            intensity: [2., 4., 1.],
        };
        let mut view = SettlementView {
            contacts: &[[1., 2., 3., 0.5]; 4],
            lights: std::slice::from_ref(&bulb),
            focus: Some([9., 0., 4.]),
            depth: true,
            lamp_spread: 0.125,
            wind: None,
        };
        let bytes = view.pack()?;
        let row = |n: usize| {
            bytes.as_chunks::<16>().0[n]
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(f32::from_le_bytes)
                .collect::<Vec<_>>()
        };
        assert_eq!(row(3), [1., 2., 3., 4.]);
        assert_eq!(row(4), [0.; 4]);
        assert_eq!(row(5), [1., 2., 3., 0.25]);
        assert_eq!(row(6), [2., 4., 1., 0.]);
        assert_eq!(row(13), [0., 0., 0., 0.125]);
        assert_eq!(row(14)[0], 1.);
        view.lamp_spread = f32::INFINITY;
        assert!(view.pack().is_err());
        view.lamp_spread = 0.;
        assert_eq!(row(15), [9., 0., 4., 1.]);
        view.focus = Some([f32::NAN; 3]);
        assert!(view.pack().is_err());
        view.focus = None;
        view.contacts = &[[0., 0., 0., 1.]; 5];
        assert!(view.pack().is_err());
        view.contacts = &[];
        let lights = [bulb; 5];
        view.lights = &lights;
        assert!(view.pack().is_err());
        Ok(())
    }
}
