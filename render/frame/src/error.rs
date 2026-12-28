use std::fmt;
use taktvale_gpu::Error;

#[derive(Clone, PartialEq, Debug)]
pub enum Fault {
    Cycle(Vec<String>),
    UndefinedRead {
        pass: String,
        resource: String,
    },
    WriteConflict {
        resource: String,
        passes: [String; 2],
    },
    PassConflict {
        pass: String,
        resource: String,
    },
    Extent {
        pass: String,
        resource: String,
    },
    Misuse(String),
    Device(Error),
}

impl Fault {
    pub fn is_lost(&self) -> bool {
        matches!(self, Self::Device(Error::Lost(_)))
    }
}

impl From<Error> for Fault {
    fn from(e: Error) -> Self {
        Self::Device(e)
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cycle(passes) => write!(f, "passes wait for each other: {}", passes.join(", ")),
            Self::UndefinedRead { pass, resource } => {
                write!(f, "{pass} reads {resource}, which nothing wrote")
            }
            Self::WriteConflict {
                resource,
                passes: [a, b],
            } => write!(f, "{a} and {b} both write over the same {resource}"),
            Self::PassConflict { pass, resource } => {
                write!(f, "{pass} uses {resource} in two ways at once")
            }
            Self::Extent { pass, resource } => write!(
                f,
                "{pass}: {resource} differs in size or samples from its first attachment"
            ),
            Self::Misuse(why) => f.write_str(why),
            Self::Device(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for Fault {}
