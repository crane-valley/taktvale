use super::*;

pub struct Variant {
    pub plan: Vec<u8>,
    pub data: Vec<u8>,
    pub take: Take,
    pub report: Value,
    pub at: u32,
    pub seat: usize,
    start: u32,
    turns: u32,
}
impl Variant {
    pub fn new(base: &Take, plan: Vec<u8>) -> Result<Self> {
        let script = Script::parse(&plan)?;
        let seat = script.seat;
        let at = base
            .marks
            .at(script.from.event)
            .context("Missing original event")?;
        let start = at
            .checked_add_signed(script.from.shift)
            .context("Invalid shift")?;
        let turns = script.steps.iter().map(|s| s.ticks).sum();
        let (report, data) = simulate(base, script)?;
        let take = Take::index(Save::read(&data).map_err(anyhow::Error::msg)?)?;
        ensure!(
            take.marks.contains(at),
            "The result does not include the comparison boundary"
        );
        Ok(Self {
            plan,
            data,
            take,
            report,
            at,
            seat,
            start,
            turns,
        })
    }
    pub fn compare(&self, other: &Self) -> Result<Value> {
        ensure!(
            self.start == other.start
                && self.seat == other.seat
                && self.at == other.at
                && self.turns == other.turns
                && self.report["original_trace"] == other.report["original_trace"]
                && self.report["prefix_trace"] == other.report["prefix_trace"],
            "Use the same source, seat, event boundary, start and span length"
        );
        let mut counts = [0u32; 4];
        let mut first = None;
        let end = self.start + self.turns;
        for t in self.start..end {
            let a = self.take.tape.at(t).map_err(anyhow::Error::msg)?;
            let b = other.take.tape.at(t).map_err(anyhow::Error::msg)?;
            for (seat, count) in counts.iter_mut().enumerate() {
                if a[seat] != b[seat] {
                    *count += 1;
                    first.get_or_insert_with(
                        || json!({"input":t,"seat":seat,"left":a[seat],"right":b[seat]}),
                    );
                }
            }
        }
        Ok(
            json!({"from":self.start,"until_exclusive":end,"different_by_seat":counts,"first":first}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    #[test]
    fn compare_a_fixed_boundary_even_if_the_two_outcomes_move_the_event() -> Result<()> {
        let take = Take::load(&Source::Sample)?;
        let a = Variant::new(&take, include_bytes!("../../examples/commit.json").to_vec())?;
        let mut b = Variant::new(&take, include_bytes!("../../examples/evade.json").to_vec())?;
        let diff = a.compare(&b)?;
        assert_eq!(a.at, 1020);
        assert_eq!(diff["different_by_seat"], json!([0, 0, 0, 1]));
        assert_eq!(diff["first"]["input"], 954);
        assert_eq!(diff["first"]["left"]["button"], "heavy");
        assert_eq!(diff["first"]["right"]["button"], "light");
        assert_ne!(a.plan, b.plan);
        assert_ne!(a.data, b.data);
        b.seat = 2;
        assert!(a.compare(&b).is_err());
        b.seat = 3;
        b.turns += 1;
        assert!(a.compare(&b).is_err());
        Ok(())
    }
}
