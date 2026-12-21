//! Associate page delivery and transfer work with the submission that used it.
use super::{Run, forest, stream::Activity, timing};
use crate::gpu::distribution;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize, Default)]
struct Row {
    tick: u32,
    #[serde(flatten)]
    activity: Activity,
    wind_updated: bool,
    upload_pages: u32,
    upload_bytes: u64,
    prepare_ns: u64,
    upload_ns: u64,
    index_ns: u64,
    encode_ns: u64,
    frame_ns: u64,
    gpu: Option<Intervals>,
}

#[derive(Serialize)]
struct Intervals {
    wind_ns: u64,
    mesh_ns: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    history_ns: Option<u64>,
    including_transfers_ns: u64,
}

pub(super) struct Stream {
    timestamps: bool,
    rows: Vec<Row>,
}

impl Stream {
    pub fn new(request: timing::Request) -> Self {
        Self {
            timestamps: request.timestamps,
            rows: Vec::with_capacity(request.frames as usize + 1),
        }
    }

    pub fn push(
        &mut self,
        tick: u32,
        run: &Run,
        work: forest::PageWork,
        wind_updated: bool,
        cpu: &timing::Instants,
    ) {
        self.rows.push(Row {
            tick,
            activity: run.stream.activity,
            wind_updated,
            upload_pages: work.pages,
            upload_bytes: work.bytes,
            upload_ns: work.upload_ns,
            index_ns: work.index_ns,
            prepare_ns: run.prepare_ns,
            encode_ns: cpu.encoded.duration_since(cpu.acquired).as_nanos() as u64,
            frame_ns: cpu.end.duration_since(cpu.start).as_nanos() as u64,
            gpu: None,
        });
    }

    pub fn retire(&mut self, frame: forest::MeasuredFrame) -> Result<()> {
        let item = self
            .rows
            .get_mut(frame.row)
            .context("Missing streaming row")?;
        ensure!(
            self.timestamps && item.gpu.is_none(),
            "Unexpected streaming timestamp"
        );
        item.gpu = Some(Intervals {
            wind_ns: frame.wind_ns,
            mesh_ns: frame.pages_ns,
            history_ns: frame.history_ns,
            including_transfers_ns: frame.wind_ns + frame.pages_ns + frame.passes_ns[10],
        });
        Ok(())
    }

    pub fn finish(self) -> Result<Value> {
        let (warmup, measured) = self.rows.split_first().context("No streaming samples")?;
        ensure!(
            !measured.is_empty() && self.rows.iter().all(|r| r.gpu.is_some() == self.timestamps),
            "Incomplete streaming samples"
        );
        let groups = |upload: bool| {
            let rows: Vec<_> = measured
                .iter()
                .filter(|r| (r.upload_pages != 0) == upload)
                .collect();
            if rows.is_empty() {
                return json!({"frames":0});
            }
            let cpu = |f: fn(&Row) -> u64| distribution(rows.iter().map(|r| f(r)).collect());
            let gpu = |f: fn(&Intervals) -> u64| {
                self.timestamps.then(|| {
                    distribution(rows.iter().filter_map(|r| r.gpu.as_ref().map(f)).collect())
                })
            };
            json!({
                "frames":rows.len(),
                "pages":rows.iter().map(|r|u64::from(r.upload_pages)).sum::<u64>(),
                "bytes":rows.iter().map(|r|r.upload_bytes).sum::<u64>(),
                "cpu_ns":{"prepare":cpu(|r|r.prepare_ns),"upload":cpu(|r|r.upload_ns),
                    "index":cpu(|r|r.index_ns),"encode":cpu(|r|r.encode_ns),"frame":cpu(|r|r.frame_ns)},
                "gpu_ns":{"wind":gpu(|g|g.wind_ns),"mesh":gpu(|g|g.mesh_ns),
                    "history":rows.iter().map(|r|r.gpu.as_ref()?.history_ns).collect::<Option<Vec<_>>>().map(distribution),
                    "including_transfers":gpu(|g|g.including_transfers_ns)}
            })
        };
        Ok(json!({"version":1,"warmup":warmup,"samples":measured,
            "with_upload":groups(true),"without_upload":groups(false)}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(timestamps: bool) -> Stream {
        let mut stream = Stream::new(timing::Request::new(16, timestamps).unwrap());
        stream.rows = vec![
            Row {
                tick: 0,
                upload_pages: 5,
                upload_bytes: 999,
                ..Default::default()
            },
            Row {
                tick: 0,
                upload_pages: 1,
                upload_bytes: 17,
                ..Default::default()
            },
            Row {
                tick: 2,
                ..Default::default()
            },
            Row {
                tick: 2,
                ..Default::default()
            },
        ];
        stream
    }
    fn frame(row: usize) -> forest::MeasuredFrame {
        let mut passes_ns = [0; 11];
        passes_ns[10] = 41;
        forest::MeasuredFrame {
            row,
            wind_ns: 1,
            pages_ns: row as u64,
            history_ns: None,
            passes_ns,
        }
    }

    #[test]
    fn retirement_uses_row_numbers_even_when_ticks_repeat() -> Result<()> {
        let mut s = stream(true);
        assert!(s.retire(frame(4)).is_err());
        for row in [0, 3, 1, 2] {
            s.retire(frame(row))?;
        }
        assert!(s.retire(frame(1)).is_err());
        let report = s.finish()?;
        assert_eq!(report["samples"][2]["gpu"]["mesh_ns"], 3);
        assert_eq!(report["with_upload"]["bytes"], 17);
        assert_eq!(report["without_upload"]["frames"], 2);
        assert_eq!(
            report["with_upload"]["gpu_ns"]["including_transfers"]["p50"],
            43
        );
        Ok(())
    }

    #[test]
    fn empty_groups_and_disabled_timestamps_have_no_invented_durations() -> Result<()> {
        let mut s = stream(false);
        assert!(s.retire(frame(0)).is_err());
        s.rows[1] = Row::default();
        let report = s.finish()?;
        assert_eq!(report["with_upload"], json!({"frames":0}));
        assert!(report["without_upload"]["gpu_ns"]["mesh"].is_null());
        assert!(report["without_upload"]["gpu_ns"]["history"].is_null());
        assert!(report["samples"][0]["gpu"].is_null());
        assert!(stream(true).finish().is_err());
        Ok(())
    }
}
