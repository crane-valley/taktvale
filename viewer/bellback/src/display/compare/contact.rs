use std::fmt::Write;
use taktvale_action::{
    frontier::contact::{Attempt, Block, CONTEXT_INPUTS, Contact, Explanation},
    hunt::Decision,
};

fn attempt(a: Attempt) -> String {
    let outcome = match a.blocked {
        None => "accepted".to_owned(),
        Some(Block::Swing {
            attack,
            start_input,
            release_input,
        }) => format!(
            "blocked by the {attack:?} attack from input {start_input}. Its recovery ends at {release_input}"
        ),
        Some(Block::Down { recover_input }) => format!("down until input {recover_input}"),
        Some(Block::Dodging { until_exclusive }) => {
            format!("already dodging until input {until_exclusive}")
        }
        Some(Block::Stamina {
            available,
            required,
        }) => format!("blocked with {available} stamina, needs {required}"),
        Some(Block::Cooldown { ready_input }) => format!("on cooldown until input {ready_input}"),
    };
    format!("Last dodge request at {} · {outcome}.", a.input)
}

fn reason(c: &Contact) -> String {
    match c.check.result {
        Decision::Hit => format!("Hit · {} HP removed", c.hp_removed),
        Decision::AlreadyHit => format!(
            "Already hit at boundary {}",
            c.earlier_hit.unwrap().boundary
        ),
        Decision::Dodged => "Dodged · no damage".into(),
        Decision::Miss => "Out of reach".into(),
    }
}

fn strip(report: &Explanation, seat: usize) -> String {
    let blank = r#"<span aria-hidden="true"></span>"#;
    let first = report.nearby.first().unwrap().input;
    let last = report.nearby.last().unwrap().input;
    let before = CONTEXT_INPUTS - (report.input - first);
    let after = CONTEXT_INPUTS - (last - report.input);
    let mut ticks = blank.repeat(before as usize);
    for step in &report.nearby {
        let (name, letter, class) = match step.incoming[seat] {
            None => ("No test", "–", "quiet"),
            Some(Decision::Hit) => ("Hit", "H", "hit"),
            Some(Decision::Dodged) => ("Dodged", "D", "safe"),
            Some(Decision::Miss) => ("Miss", "M", "quiet"),
            Some(Decision::AlreadyHit) => ("Already hit", "A", "spent"),
        };
        let focus = if step.input == report.input {
            " current"
        } else {
            ""
        };
        let at = step.input;
        write!(ticks, r#"<span class="{class}{focus}" title="Input {at} · {name}" role="img" aria-label="Input {at} · {name}">{letter}</span>"#).unwrap();
    }
    ticks.push_str(&blank.repeat(after as usize));
    format!(
        r#"<div class="strip">{ticks}</div><div class="scale"><span>{}</span><span>Input {}</span><span>{}</span></div><small>Incoming · H hit · D dodged · A already hit · M miss · – no test</small>"#,
        if before == 0 {
            first.to_string()
        } else {
            String::new()
        },
        report.input,
        if after == 0 {
            last.to_string()
        } else {
            String::new()
        }
    )
}

pub(super) fn card(report: &Explanation, seat: usize) -> String {
    let mut body = String::new();
    let mut incoming = false;
    for c in &report.contacts {
        let h = c.check.candidate;
        if h.target as usize != seat && h.attacker as usize != seat {
            continue;
        }
        let label = if h.target as usize == seat {
            incoming = true;
            "Incoming"
        } else {
            "Outgoing"
        };
        let w = c.window;
        let outcome = reason(c);
        let overlap = if c.check.distance_squared <= c.check.threshold_squared {
            "≤"
        } else {
            ">"
        };
        write!(
            body,
            r#"<div class="probe">
<div class="meta">{label} · {:?} → {:?}</div>
<b>{outcome}</b>
<div>Window {} · inputs {}–{} · sample {}</div>
<details><summary>Check the overlap</summary>
<p>Squared distance {} {overlap} squared reach {}. Nominal damage {}.</p>
</details></div>"#,
            w.attack,
            h.zone,
            h.window,
            w.open_input,
            w.close_exclusive - 1,
            h.sample,
            c.check.distance_squared,
            c.check.threshold_squared,
            h.damage
        )
        .unwrap();
    }
    if body.is_empty() {
        return body;
    }
    if incoming {
        let d = report.defence[seat];
        let latest = d
            .last_attempt
            .map_or_else(|| "No dodge request yet in this fight.".into(), attempt);
        let protection = match d.protected_until_exclusive {
            Some(end) if d.protected => format!("Protected through input {}.", end - 1),
            Some(end) => format!("Protection ended at input {end}."),
            None => "No active protection.".into(),
        };
        write!(body, "<p>{latest} {protection}</p>{}", strip(report, seat)).unwrap();
    }
    format!(r#"<aside class="contact">{body}</aside>"#)
}
