use crate::Id;
use serde::Serialize;
use std::io;
use taktvale_host::invalid;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Observer,
    Builder(Id),
    Director,
}

const DIRECTOR: u8 = 5;

impl Role {
    pub fn parse(text: &str) -> io::Result<Self> {
        match text {
            "watch" => Ok(Self::Observer),
            "director" => Ok(Self::Director),
            "1" | "2" | "3" | "4" => Ok(Self::Builder(u32::from(text.as_bytes()[0] - b'0'))),
            _ => Err(invalid("Choose a builder from 1 to 4, watch or director")),
        }
    }

    pub(super) fn seat(self) -> u8 {
        match self {
            Self::Observer => 0,
            Self::Builder(id) => u8::try_from(id).unwrap_or(u8::MAX),
            Self::Director => DIRECTOR,
        }
    }

    pub(super) fn of(seat: u8) -> Self {
        match seat {
            0 => Self::Observer,
            DIRECTOR => Self::Director,
            id => Self::Builder(id.into()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Live,
    Guided,
    Race,
}

const CLOCKS: [Clock; 3] = [Clock::Live, Clock::Guided, Clock::Race];

impl Clock {
    pub(super) fn code(self) -> u8 {
        self as u8
    }

    pub(super) fn of(code: u8) -> io::Result<Self> {
        CLOCKS
            .get(usize::from(code))
            .copied()
            .ok_or_else(|| invalid("Unknown settlement clock"))
    }

    pub(super) fn seats(self) -> u8 {
        match self {
            Self::Live => 0b0_1111,
            Self::Guided => 0b1_1111,
            Self::Race => 0b0_0011,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Synced,
    Applied,
    Duplicate,
    Stale,
    Conflict,
    Forbidden,
    OutOfOrder,
}

const OUTCOMES: [Outcome; 7] = [
    Outcome::Synced,
    Outcome::Applied,
    Outcome::Duplicate,
    Outcome::Stale,
    Outcome::Conflict,
    Outcome::Forbidden,
    Outcome::OutOfOrder,
];

impl Outcome {
    pub(super) fn code(self) -> u8 {
        self as u8
    }

    pub(super) fn of(code: u8) -> io::Result<Self> {
        OUTCOMES
            .get(usize::from(code))
            .copied()
            .ok_or_else(|| invalid("Unknown settlement outcome"))
    }
}
