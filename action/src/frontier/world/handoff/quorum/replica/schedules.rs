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
