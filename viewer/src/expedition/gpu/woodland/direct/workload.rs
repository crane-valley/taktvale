//! Synchronous, single-view inspection. The trace path never opens these queries.
use super::*;
use std::collections::BTreeMap;

const VIEWS: [&str; 4] = ["main", "reflection", "near_shadow", "far_shadow"];

#[derive(Clone, Copy, Default, serde::Serialize)]
struct Totals {
    draws: usize,
    triangles: u64,
    ia_vertices: u64,
    vs_invocations: u64,
    clipper_output: u64,
    ps_invocations: u64,
    instrumented_ns: u64,
}

impl Totals {
    fn add(&mut self, draw: &forest::DrawStats) {
        self.draws += 1;
        self.triangles += draw.ia_primitives;
        self.ia_vertices += draw.ia_vertices;
        self.vs_invocations += draw.vs_invocations;
        self.clipper_output += draw.clipped_primitives;
        self.ps_invocations += draw.ps_invocations;
        self.instrumented_ns += draw.ns;
    }
}

impl Device {
    pub(crate) fn workload(&self, warm: &Frame<'_>, subject: &Frame<'_>) -> Result<Value> {
        let mut run = self.run.borrow_mut();
        let mut options = RenderOptions {
            wait: true,
            ..Default::default()
        };
        run.draw(&self.settings, warm, true, None, options)?;
        options.measure_draws = true;
        let frame = run.draw(&self.settings, subject, true, None, options)?;
        ensure!(
            run.stream.activity.pending == 0 && run.stream.activity.fallback_instances == 0,
            "Inspection needs settled geometry"
        );

        let mut pages = BTreeMap::new();
        for (model, asset) in &run.site.pack.index.models {
            for (level, page) in asset.levels.iter().enumerate() {
                pages.insert(page.region.start, (model.as_str(), level));
            }
        }
        describe(&frame.indexed, &pages, run.stream.triangles())
    }
}

fn describe(
    draws: &[forest::DrawStats],
    pages: &BTreeMap<u64, (&str, usize)>,
    triangles: [u64; 4],
) -> Result<Value> {
    let mut views = [Totals::default(); 4];
    let mut rows = Vec::with_capacity(draws.len());
    for draw in draws {
        let view = VIEWS.get(draw.view).context("Unexpected workload view")?;
        let (model, level, generated) = if draw.key & stream::GENERATED_PAGE != 0 {
            (None, None, Some(draw.key ^ stream::GENERATED_PAGE))
        } else {
            let &(name, level) = pages.get(&draw.key).context("Unidentified mesh page")?;
            (Some(name), Some(level), None)
        };
        views[draw.view].add(draw);
        rows.push(json!({
            "view":view,"model":model,"level":level,"generated":generated,
            "material":draw.material,"vertices":draw.vertices,"indices":draw.indices,
            "instances":draw.instances,"triangles":draw.ia_primitives,"ia_vertices":draw.ia_vertices,
            "vs_invocations":draw.vs_invocations,"clipper_output":draw.clipped_primitives,
            "ps_invocations":draw.ps_invocations,"instrumented_ns":draw.ns
        }));
    }
    ensure!(
        views.map(|v| v.triangles) == triangles,
        "GPU primitive counts do not match the stream plan"
    );
    let totals: BTreeMap<_, _> = VIEWS.into_iter().zip(views).collect();
    Ok(json!({"views":totals,"draws":rows}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(view: usize, key: u64) -> forest::DrawStats {
        forest::DrawStats {
            view,
            key,
            material: "leaf".into(),
            instances: 3,
            vertices: 4,
            indices: 6,
            ia_vertices: 18,
            ia_primitives: 6,
            vs_invocations: 12,
            clipped_primitives: 5,
            ps_invocations: 10,
            ns: 100,
        }
    }

    #[test]
    fn attributes_draws_in_issue_order_and_distinguishes_generated_geometry() -> Result<()> {
        let draws = [
            sample(2, 35),
            sample(0, stream::GENERATED_PAGE | 3),
            sample(0, 35),
        ];
        let pages = BTreeMap::from([(35, ("fir-2", 1))]);
        let stats = describe(&draws, &pages, [12, 0, 6, 0])?;
        assert_eq!(stats["views"]["main"]["instrumented_ns"], 200);
        assert_eq!(stats["views"]["reflection"]["draws"], 0);
        assert_eq!(stats["views"]["main"]["ps_invocations"], 20);
        assert_eq!(stats["draws"][0]["view"], "near_shadow");
        assert_eq!(stats["draws"][0]["model"], "fir-2");
        assert_eq!(stats["draws"][0]["level"], 1);
        assert_eq!(stats["draws"][1]["generated"], 3);
        assert!(stats["draws"][1]["model"].is_null());
        assert!(describe(&draws, &pages, [6, 0, 6, 0]).is_err());
        assert!(describe(&draws, &BTreeMap::new(), [12, 0, 6, 0]).is_err());
        assert!(describe(&[sample(4, 35)], &pages, [0; 4]).is_err());
        Ok(())
    }
}
