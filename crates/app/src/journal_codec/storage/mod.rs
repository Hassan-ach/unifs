mod codec;
mod map;
mod wire;

pub(crate) use codec::{decode, encode, journal_is_terminal};
