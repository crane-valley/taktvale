//! Permissions are indexed by certificate identity. Seats can move between
//! players without changing credentials or the four-lane save format.
use super::{Input, Result, invalid};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Grant {
    Disabled {},
    Observer { export: bool },
    Player { seat: u8, export: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Roster(pub [Grant; 4]);

impl Default for Roster {
    fn default() -> Self {
        Self([Grant::Disabled {}; 4])
    }
}

impl Roster {
    pub fn seats(self) -> Result<[bool; 4]> {
        let mut seats = [false; 4];
        for grant in self.0 {
            if let Grant::Player { seat, .. } = grant {
                let Some(false) = seats.get(usize::from(seat)) else {
                    return Err(invalid("invalid_seat_assignment"));
                };
                seats[usize::from(seat)] = true;
            }
        }
        Ok(seats)
    }

    pub fn check_step(self, codes: [u8; 4]) -> Result<()> {
        let seats = self.seats()?;
        let idle = Input::default().code().map_err(invalid)?;
        if !seats.contains(&true)
            || seats
                .into_iter()
                .zip(codes)
                .any(|(active, code)| !active && code != idle)
        {
            return Err(invalid("unassigned_seat"));
        }
        Ok(())
    }
}

#[cfg(feature = "region-tls")]
pub(super) enum Admission {
    Pending,
    Complete([u8; 4]),
    Duplicate(String),
}

#[cfg(feature = "region-tls")]
impl Roster {
    pub fn assemble(self, inputs: &[Option<u8>; 4]) -> Result<Admission> {
        let mut codes = [Input::default().code().map_err(invalid)?; 4];
        for (seat, active) in self.seats()?.into_iter().enumerate() {
            if active {
                let Some(code) = inputs[seat] else {
                    return Ok(Admission::Pending);
                };
                codes[seat] = code;
            }
        }
        self.check_step(codes)?;
        Ok(Admission::Complete(codes))
    }
}
