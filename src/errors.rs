use crate::utils::IteratorExt;

/// Error type for the dice parser
pub type ParseError<'src> = Vec<chumsky::error::Rich<'src, char, chumsky::span::SimpleSpan>>;

/// Error type for dice evaluation
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// A syntax error
    Syntax(Vec<(String, Option<char>, core::ops::Range<usize>)>),
    /// A value error returned while evaluating the AST.
    Value(&'static str),
    /// Too many dice were rolled.
    RollLimitExceeded,
    /// An attempt to divide by zero.
    ZeroDivision,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Syntax(e) => {
                if e.is_empty() {
                    return write!(f, "unexpected EOF");
                }
                for (expected, found, range) in e {
                    if found.is_some_and(|c| c.is_ascii_digit()) && expected.contains("integer") {
                        write!(f, "unexpected input at {range:?}: integer out of range for u32")?;
                    } else {
                        write!(
                            f,
                            "unexpected input at {range:?}: expected {expected}, got {}",
                            found.map_or_else(|| "<EOF>".to_string(), |c| c.to_string())
                        )?;
                    }
                }
                Ok(())
            }
            Self::Value(msg) => write!(f, "{msg}"),
            Self::RollLimitExceeded => {
                write!(f, "roll limit exceeded")
            }
            Self::ZeroDivision => write!(f, "attempt to divide by zero"),
        }
    }
}

impl core::error::Error for Error {}

impl From<ParseError<'_>> for Error {
    fn from(value: ParseError<'_>) -> Self {
        Self::Syntax(
            value.into_iter().map(|e| (e.expected().join(", "), e.found().copied(), e.span().into_range())).collect(),
        )
    }
}
