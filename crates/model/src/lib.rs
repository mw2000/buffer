#![doc = include_str!("../README.md")]

mod article;
pub use article::{Article, Block, ListMarker, RichText, Span, SpanStyle};

mod hash;
pub use hash::Fnv1a;

mod limits;
pub use limits::*;

mod prng;
pub use prng::Prng;

mod source;
pub use source::SourceKind;

mod text;
pub use text::Bounded;

mod time;
pub use time::{Clock, Timestamp};
