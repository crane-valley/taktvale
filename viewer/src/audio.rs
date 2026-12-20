use std::{
    io::Write,
    process::{Command, Stdio},
    sync::mpsc::{self, SyncSender},
    thread,
};

fn tones(events: [u8; 2]) -> Vec<u8> {
    let mut notes = Vec::new();
    if events[0] != 0 {
        notes.push(if events[0] == 2 { 660.0 } else { 330.0 });
    }
    if events[1] != 0 {
        notes.extend([784.0, 988.0, 1175.0]);
    }
    let mut pcm = Vec::new();
    for hz in notes {
        for i in 0..4800 {
            let t = i as f32 / 4800.0;
            let phase = std::f32::consts::TAU * hz * t * 0.1;
            let level = (t * 40.0).min(1.0) * (1. - t).powi(2);
            let sample = (phase.sin() + 0.2 * (phase * 2.).sin()) * level * 4600.;
            pcm.extend((sample as i16).to_le_bytes());
        }
    }
    pcm
}

pub fn output() -> SyncSender<[u8; 2]> {
    let (tx, rx) = mpsc::sync_channel(12);
    thread::spawn(move || {
        for events in rx {
            let Ok(mut child) = Command::new("pacat")
                .args([
                    "--playback",
                    "--raw",
                    "--format=s16le",
                    "--rate=48000",
                    "--channels=1",
                    "--latency-msec=30",
                ])
                .stdin(Stdio::piped())
                .spawn()
            else {
                eprintln!("Audio unavailable. Install pulseaudio-utils for sound.");
                break;
            };
            let written = child.stdin.take().unwrap().write_all(&tones(events));
            if written.is_err() || !child.wait().is_ok_and(|s| s.success()) {
                let _ = child.wait();
                eprintln!("Audio playback failed");
                break;
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    #[test]
    fn toggle_precedes_clear() {
        let toggle = super::tones([2, 0]);
        let clear = super::tones([0, 1]);
        assert_ne!(toggle, super::tones([1, 0]));
        assert_eq!(super::tones([2, 1]), [toggle, clear].concat());
        assert!(super::tones([0, 0]).is_empty());
    }
}
