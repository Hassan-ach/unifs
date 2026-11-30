mod key;
mod storage;

pub(crate) use key::{
    decode_key_journal_full, encode_key_journal, encode_key_journal_with_previous,
};
pub(crate) use storage::{decode, encode, journal_is_terminal};

#[cfg(test)]
mod tests;
