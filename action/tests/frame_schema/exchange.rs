//! Standalone, test-only exchange between the two generated modules.
#![forbid(unsafe_code)]
#[allow(dead_code)]
#[path = "../../src/binary.rs"]
mod binary;
mod old {
    include!(concat!(env!("EXCHANGE_DIR"), "/published.rs"));
}
mod new {
    include!(concat!(env!("EXCHANGE_DIR"), "/experiment.rs"));
}

use new::{ExpeditionSubmissionV2 as Submission, SettlementInputV2 as Order};

#[derive(Clone, Copy)]
enum Body {
    Expedition,
    Settlement,
}

#[derive(Debug, Eq, PartialEq)]
enum Rejected {
    Version,
    Decode(new::DecodeError),
    Noncanonical,
    WouldLoseValue,
}

impl From<new::DecodeError> for Rejected {
    fn from(error: new::DecodeError) -> Self {
        Self::Decode(error)
    }
}

impl Body {
    // Route on an explicit version. A successful read also has to round-trip.
    fn rewrite(self, version: u16, bytes: &[u8]) -> Result<Vec<u8>, Rejected> {
        match (self, version) {
            (Self::Expedition, 1) => Ok(new::ExpeditionSubmissionV1::decode(bytes)?
                .encode()
                .unwrap()
                .to_vec()),
            (Self::Settlement, 1) => Ok(new::SettlementInputV1::decode(bytes)?
                .encode()
                .unwrap()
                .to_vec()),
            (Self::Expedition, 2) => {
                let input = Submission::decode(bytes)?;
                if input.presence == new::ExpeditionSubmissionV2Presence::Absent && input.note != 0
                {
                    return Err(Rejected::Noncanonical);
                }
                Ok(input.encode().unwrap().to_vec())
            }
            (Self::Settlement, 2) => {
                let input = Order::decode(bytes)?;
                if input.presence == new::SettlementInputV2Presence::Absent && input.note != 0 {
                    return Err(Rejected::Noncanonical);
                }
                Ok(input.encode().unwrap().to_vec())
            }
            _ => Err(Rejected::Version),
        }
    }

    // Only these two experiments are prefix extensions. Validate both endpoints.
    fn upgrade(self, bytes: &[u8]) -> Result<Vec<u8>, Rejected> {
        let mut next = self.rewrite(1, bytes)?;
        next.extend([0; 5]);
        self.rewrite(2, &next)
    }

    fn downgrade(self, bytes: &[u8]) -> Result<Vec<u8>, Rejected> {
        let next = self.rewrite(2, bytes)?;
        let (record, note) = next.split_at(next.len() - 5);
        if note != [0; 5] {
            return Err(Rejected::WouldLoseValue);
        }
        self.rewrite(1, record)
    }
}

fn exchange(body: Body, original: &[u8]) {
    let old_body = match body {
        Body::Expedition => old::ExpeditionSubmissionV1::decode(original)
            .unwrap()
            .encode()
            .unwrap()
            .to_vec(),
        Body::Settlement => old::SettlementInputV1::decode(original)
            .unwrap()
            .encode()
            .unwrap()
            .to_vec(),
    };
    assert_eq!(old_body, original);
    assert_eq!(body.rewrite(1, &old_body).unwrap(), original);
    assert_eq!(body.rewrite(3, original), Err(Rejected::Version));
    assert_eq!(
        body.rewrite(2, original),
        Err(Rejected::Decode(new::DecodeError::Length))
    );

    let absent = body.upgrade(&old_body).unwrap();
    let width = original.len();
    assert_eq!(&absent[..width], original);
    assert_eq!(&absent[width..], &[0; 5]);
    assert_eq!(body.downgrade(&absent).unwrap(), original);
    let mut invalid = absent.clone();
    invalid[width + 1] = 1;
    assert_eq!(body.downgrade(&invalid), Err(Rejected::Noncanonical));
    invalid[width] = 2;
    assert_eq!(
        body.downgrade(&invalid),
        Err(Rejected::Decode(new::DecodeError::Tag))
    );
    invalid.push(0);
    assert_eq!(
        body.rewrite(2, &invalid),
        Err(Rejected::Decode(new::DecodeError::Length))
    );

    for note in [None, Some(0u32), Some(0x12345678)] {
        let mut expected = absent.clone();
        if let Some(value) = note {
            expected[width] = 1;
            expected[width + 1..].copy_from_slice(&value.to_le_bytes());
        }
        let edited = match body {
            Body::Expedition => {
                let mut input = Submission::decode(&expected).unwrap();
                assert_eq!(
                    (input.presence == new::ExpeditionSubmissionV2Presence::Present)
                        .then_some(input.note),
                    note
                );
                assert_eq!(input.code, 0);
                input.tick += 1;
                expected[4] += 1;
                input.encode().unwrap().to_vec()
            }
            Body::Settlement => {
                let mut input = Order::decode(&expected).unwrap();
                assert_eq!(
                    (input.presence == new::SettlementInputV2Presence::Present)
                        .then_some(input.note),
                    note
                );
                input.count += 1;
                expected[2] += 1;
                input.encode().unwrap().to_vec()
            }
        };
        assert_eq!(edited, expected);
        assert_eq!(body.rewrite(2, &edited).unwrap(), expected);
        match body {
            Body::Expedition => assert_eq!(
                old::ExpeditionSubmissionV1::decode(&edited),
                Err(old::DecodeError::Length)
            ),
            Body::Settlement => assert_eq!(
                old::SettlementInputV1::decode(&edited),
                Err(old::DecodeError::Length)
            ),
        }
        if note.is_some() {
            assert_eq!(body.downgrade(&edited), Err(Rejected::WouldLoseValue));
        } else {
            let legacy = body.downgrade(&edited).unwrap();
            assert_eq!(legacy, expected[..width]);
            match body {
                Body::Expedition => assert_eq!(
                    old::ExpeditionSubmissionV1::decode(&legacy).unwrap().tick,
                    42
                ),
                Body::Settlement => {
                    assert_eq!(old::SettlementInputV1::decode(&legacy).unwrap().count, 8)
                }
            }
        }
    }
}

fn main() {
    exchange(Body::Expedition, &[1, 0, 0, 0, 41, 0, 0, 0, 0]);
    let give = [
        5, 2, 7, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0,
    ];
    exchange(Body::Settlement, &give);
    let renew = [
        11, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let recording = [give, renew];
    let upgraded: Result<Vec<_>, _> = recording
        .iter()
        .map(|op| Body::Settlement.upgrade(op))
        .collect();
    assert_eq!(upgraded, Err(Rejected::Decode(new::DecodeError::Tag)));
    for op in &recording {
        let restored = Body::Settlement.rewrite(1, op).unwrap();
        assert_eq!(
            old::SettlementInputV1::decode(&restored)
                .unwrap()
                .encode()
                .unwrap(),
            *op
        );
    }
}
