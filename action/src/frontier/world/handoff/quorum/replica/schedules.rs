//! Interleave the actual round predicates for two competing proposers.
//! Each can be interrupted between local prepare, peer promise, peer vote
//! and local vote. After any decision, every recovery pair must preserve it.
use super::*;

const MEMBERS: [Member; 3] = [Member::A, Member::B, Member::C];

struct Attempt {
    leader: Member,
    peer: Member,
    turn: usize,
    promised: Option<(Ballot, Round)>,
    vote: Option<Vote>,
}

impl Attempt {
    fn new(leader: Member, peer: Member) -> Self {
        Self {
            leader,
            peer,
            turn: 0,
            promised: None,
            vote: None,
        }
    }

    fn act(&mut self, voters: &mut [Round; 3]) -> Option<Entry> {
        let actor = self.leader;
        let i = actor as usize;
        let j = self.peer as usize;
        self.turn += 1;
        match self.turn {
            1 => {
                let ballot = voters[i].next(actor).unwrap();
                assert!(voters[i].promise(ballot).unwrap());
                self.promised = Some((ballot, voters[i].clone()));
            }
            2 => {
                let (ballot, own) = self.promised.take().unwrap();
                voters[j].promise(ballot).unwrap();
                if voters[j].promised == Some(ballot) {
                    let entry = own
                        .select(voters[j].clone())
                        .unwrap()
                        .unwrap_or_else(|| Entry {
                            parent: String::new(),
                            actor,
                            change: if actor == Member::A {
                                Change::Advance(1)
                            } else {
                                Change::Claim
                            },
                            owner: actor,
                            boundary: 0,
                            writer: String::new(),
                            tip: String::new(),
                        });
                    self.vote = Some(Vote { ballot, entry });
                }
            }
            3 | 4 => {
                let vote = self.vote.take()?;
                let voter = &mut voters[if self.turn == 3 { j } else { i }];
                if voter.needs_vote(&vote).ok()? {
                    voter.accepted = Some(vote.clone());
                }
                assert!(!voter.needs_vote(&vote).unwrap());
                if self.turn == 4 {
                    return Some(vote.entry);
                }
                self.vote = Some(vote);
            }
            _ => unreachable!(),
        }
        None
    }
}

#[test]
fn two_proposers_and_every_recovery_pair() {
    let mut schedules = 0;
    for actor in MEMBERS {
        for rival in actor.peers() {
            for peer in actor.peers() {
                for other in rival.peers() {
                    for mask in (0u8..=255).filter(|mask| mask.count_ones() == 4) {
                        let mut voters: [Round; 3] = Default::default();
                        let mut attempts = [Attempt::new(actor, peer), Attempt::new(rival, other)];
                        let mut chosen = None;
                        for event in 0..8 {
                            let index = usize::from((mask >> event) & 1);
                            if let Some(entry) = attempts[index].act(&mut voters) {
                                assert_eq!(chosen.get_or_insert(entry.clone()), &entry);
                            }
                            if let Some(entry) = &chosen {
                                for i in 0..3 {
                                    let candidate = voters[i]
                                        .clone()
                                        .select(voters[(i + 1) % 3].clone())
                                        .unwrap();
                                    assert_eq!(candidate.as_ref(), Some(entry));
                                }
                            }
                        }
                        schedules += 1;
                    }
                }
            }
        }
    }
    assert_eq!(schedules, 3 * 2 * 2 * 2 * 70);
}

// Each label is distinct so the recovered entry identifies its source.
// The promise, vote and adoption columns are independent queries.
fn sample(ballot: Ballot) -> Vote {
    Vote {
        ballot,
        entry: Entry {
            parent: String::new(),
            actor: ballot.member,
            change: Change::Claim,
            owner: ballot.member,
            boundary: 0,
            writer: ballot.number.to_string(),
            tip: String::new(),
        },
    }
}

#[test]
fn ballot_reference() {
    use std::io::Write;

    let absent = Ballot {
        number: 0,
        member: Member::A,
    };
    let mut cases = vec![None];
    for number in [1, 2, (1 << 32) - 1, 1 << 32, u64::MAX - 1, u64::MAX] {
        cases.extend(MEMBERS.map(|member| Some(Ballot { number, member })));
    }
    let mut input = Vec::new();
    let mut output = Vec::new();
    for &x in &cases {
        for &y in &cases {
            let a = x.unwrap_or(absent);
            let b = y.unwrap_or(absent);
            input.extend([1, a.member as u8, b.member as u8]);
            input.extend(a.number.to_le_bytes());
            input.extend(b.number.to_le_bytes());

            let round = Round {
                promised: x,
                accepted: None,
            };
            let mut next = round.clone();
            let promised = next.promise(b);
            assert_eq!(promised.is_err(), y.is_none());
            assert_eq!(next.promised, x.max(y));
            let last = x.max(y).map_or(0, |v| v.number);
            match last.checked_add(1) {
                Some(number) => assert_eq!(
                    next.next(Member::A).unwrap(),
                    Ballot {
                        number,
                        member: Member::A
                    }
                ),
                None => assert!(next.next(Member::A).is_err()),
            }
            let vote = sample(b);
            let decision = round.needs_vote(&vote);
            // Ok(false) would acknowledge a vote as already durable on an empty replica.
            assert!(!matches!(decision, Ok(false)));
            let eligible = decision.is_ok();
            assert_eq!(eligible, x == y && y.is_some());

            // A common promise must not tie two different prior acceptances.
            let report = |ballot: Option<Ballot>| Round {
                promised: Some(Ballot {
                    number: u64::MAX,
                    member: Member::C,
                }),
                accepted: ballot.map(sample),
            };
            let chosen = report(x).select(report(y)).unwrap();
            assert_eq!(chosen, x.max(y).map(|n| sample(n).entry));
            let source = match chosen {
                None => 0,
                Some(entry) if entry == vote.entry => 2,
                Some(_) => 1,
            };
            output.extend([
                u8::from(promised.unwrap_or(false)),
                u8::from(eligible),
                source,
            ]);

            if eligible {
                let recorded = Round {
                    accepted: Some(vote.clone()),
                    ..round
                };
                assert!(!recorded.needs_vote(&vote).unwrap());
                let mut conflict = vote;
                conflict.entry.writer.clear();
                assert!(recorded.needs_vote(&conflict).is_err());
                assert!(
                    recorded
                        .clone()
                        .select(Round {
                            accepted: Some(conflict),
                            ..recorded
                        })
                        .is_err()
                );
            }
        }
    }
    input.push(0);
    if let Some(dir) = std::env::var_os("TAKTVALE_CONSENSUS_EVIDENCE") {
        for (name, bytes) in [("ballots.in", input), ("ballots.rust", output)] {
            std::fs::File::create_new(Path::new(&dir).join(name))
                .unwrap()
                .write_all(&bytes)
                .unwrap();
        }
    }
}
