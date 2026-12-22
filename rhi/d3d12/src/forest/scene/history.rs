use super::{CAMERA_BYTES, CAMERA_STEP};

// The shader consumes five vec4s after the regular camera. The key includes
// settings that can change without advancing the simulation.
#[derive(Default)]
pub(super) struct History {
    previous: Option<[u8; CAMERA_BYTES]>,
    pub next: usize,
    pub accepted: bool,
}

fn read(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..][..4].try_into().unwrap())
}

fn compatible(now: &[u8], old: &[u8]) -> bool {
    let dt = read(now, 112) - read(old, 112);
    let distance2: f32 = [0, 4, 8]
        .into_iter()
        .map(|i| (read(now, i) - read(old, i)).powi(2))
        .sum();
    let forward: f32 = [48, 52, 56]
        .into_iter()
        .map(|i| read(now, i) * read(old, i))
        .sum();
    // Several presents can share a 60 Hz simulation tick. A repeated
    // tick is valid unless the caller explicitly cut to another view.
    (0.0..=0.075).contains(&dt)
        && distance2 <= 0.75 * 0.75
        && forward >= 0.98
        // Focus levels, sun and lens, lighting, water and sky, bounce and
        // reflection settings, then aperture and diagnostic toggles.
        // The per-view water visibility flag at 188 only affects the final
        // composite, after the stored HDR history has been written.
        && [76..112, 120..144, 176..188, 192..208, 220..224, 236..240, 420..432]
            .into_iter()
            .all(|r| now[r.clone()] == old[r])
}

impl History {
    pub fn reset(&mut self) {
        self.previous = None;
        self.accepted = false;
    }

    pub fn prepare(&mut self, camera: &mut [u8]) {
        let (now, tail) = camera[..CAMERA_STEP].split_at_mut(CAMERA_BYTES);
        let prev = self
            .previous
            .as_ref()
            .filter(|prev| compatible(now, &prev[..]));
        let source = prev.map_or(&now[..], |b| &b[..]);
        tail[..64].copy_from_slice(&source[..64]);
        tail[64..76].copy_from_slice(&source[64..76]);
        tail[76..80].copy_from_slice(&source[112..116]);
        self.accepted = prev.is_some();
        tail[12..16].copy_from_slice(&f32::from(self.accepted).to_le_bytes());
        self.previous = Some(now.try_into().unwrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(t: f32, x: f32, dir: f32) -> [u8; CAMERA_STEP] {
        let mut out = [0; CAMERA_STEP];
        for (i, value) in [(0, x), (56, dir), (96, 1.9), (112, t)] {
            out[i..i + 4].copy_from_slice(&value.to_le_bytes());
        }
        out
    }

    #[test]
    fn water_visibility_keeps_history_but_changing_reflections_resets_it() {
        let old = view(0., 0., 1.);
        let mut active = view(0.02, 0., 1.);
        active[188..192].copy_from_slice(&1f32.to_le_bytes());
        assert!(compatible(&active, &old));
        active[236..240].copy_from_slice(&1f32.to_le_bytes());
        assert!(!compatible(&active, &old));
    }

    #[test]
    fn accepts_repeated_ticks_and_rejects_cuts_seeks_and_setting_changes() {
        let mut state = History::default();
        let mut test = |t, x, dir, offset: Option<usize>| {
            let mut cam = view(t, x, dir);
            if let Some(offset) = offset {
                cam[offset] = 1;
            }
            let before = cam;
            state.prepare(&mut cam);
            assert_eq!(cam[..CAMERA_BYTES], before[..CAMERA_BYTES]);
            assert_eq!(state.accepted, read(&cam, CAMERA_BYTES + 12) == 1.);
            (read(&cam, CAMERA_BYTES + 12), read(&cam, CAMERA_BYTES))
        };
        assert_eq!(test(0., 2., 1., None), (0., 2.));
        assert_eq!(test(0.02, 2.1, 1., None), (1., 2.));
        assert_eq!(test(0.02, 2.2, 1., None).0, 1.);
        assert_eq!(test(0., 2.3, 1., None).0, 0.);
        assert_eq!(test(1., 2.3, 1., None).0, 0.);
        assert_eq!(test(1.01, 4., 1., None).0, 0.);
        assert_eq!(test(1.02, 4., -1., None).0, 0.);
        assert_eq!(test(1.03, 4., -1., Some(96)).0, 0.);
        assert_eq!(test(1.04, 4., -1., Some(120)).0, 0.);
        state.reset();
        assert!(!state.accepted);
        let mut cam = view(1.05, 4., -1.);
        cam[120] = 1;
        state.prepare(&mut cam);
        assert_eq!(read(&cam, CAMERA_BYTES + 12), 0.);
    }
}
