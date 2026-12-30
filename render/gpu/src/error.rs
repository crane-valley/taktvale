use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, PartialEq, Debug)]
pub enum Error {
    /// The device is gone. Every object made from it is gone with it.
    Lost(String),
    OutOfMemory(String),
    /// The handle names an object that was destroyed or belongs to another
    /// device.
    Stale(String),
    Invalid(String),
    Unsupported(String),
    Exceeds {
        place: String,
        limit: &'static str,
        value: u64,
        max: u64,
    },
    Sealed(String),
}

impl Error {
    pub fn invalid(why: impl Into<String>) -> Self {
        Self::Invalid(why.into())
    }
    pub fn unsupported(why: impl Into<String>) -> Self {
        Self::Unsupported(why.into())
    }
    pub fn at(self, place: &str) -> Self {
        match self {
            Self::Stale(s) => Self::Stale(format!("{place}: {s}")),
            Self::Invalid(s) => Self::Invalid(format!("{place}: {s}")),
            Self::Unsupported(s) => Self::Unsupported(format!("{place}: {s}")),
            Self::Exceeds {
                place: inner,
                limit,
                value,
                max,
            } => {
                let place = if inner.is_empty() {
                    place.to_owned()
                } else {
                    format!("{place}: {inner}")
                };
                Self::Exceeds {
                    place,
                    limit,
                    value,
                    max,
                }
            }
            other => other,
        }
    }
}

pub fn within(limit: &'static str, value: u64, max: u64) -> Result<()> {
    if value > max {
        Err(Error::Exceeds {
            place: String::new(),
            limit,
            value,
            max,
        })
    } else {
        Ok(())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lost(s) => write!(f, "device lost: {s}"),
            Self::OutOfMemory(s) => write!(f, "out of memory: {s}"),
            Self::Stale(s) => write!(f, "stale handle: {s}"),
            Self::Invalid(s) => write!(f, "invalid use: {s}"),
            Self::Unsupported(s) => write!(f, "unsupported: {s}"),
            Self::Exceeds {
                place,
                limit,
                value,
                max,
            } => {
                write!(f, "{place}: {limit} is {value}, the device allows {max}")
            }
            Self::Sealed(s) => write!(f, "pipeline created during play: {s}"),
        }
    }
}
impl std::error::Error for Error {}
