use types::ErrorKind;

use crate::config::{build_config, AppConfig};
use crate::error::Error;
use crate::retry::{backoff_bound, retry_decision, RetryPolicy};

#[test]
fn defaults_validate_via_build_config() {
    let built = build_config(std::iter::empty::<(&str, crate::config::ConfigValue)>()).unwrap();
    assert_eq!(built, AppConfig::defaults());
}

#[test]
fn backoff_doubles_until_cap() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    assert_eq!(backoff_bound(1, &policy), 1000);
    assert_eq!(backoff_bound(2, &policy), 2000);
}

#[test]
fn integrity_never_retries() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    let action = retry_decision(ErrorKind::Integrity, 0, None, &policy);
    assert!(matches!(action, crate::retry::RetryAction::Fail));
}

#[test]
fn rate_limited_waits_for_the_advertised_retry_after() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    assert_eq!(
        retry_decision(ErrorKind::RateLimited, 0, Some(1_500), &policy),
        crate::retry::RetryAction::Wait { delay_ms: 1_500 }
    );
    assert!(matches!(
        retry_decision(ErrorKind::RateLimited, 0, None, &policy),
        crate::retry::RetryAction::Retry { .. }
    ));
}

#[test]
fn config_error_stable_kind_user_action() {
    let err = Error::invalid_type("argon2.memory_kib");
    assert_eq!(err.stable_kind(), ErrorKind::UserActionRequired);
}

#[test]
fn parse_error_code() {
    let err = Error::parse();
    assert_eq!(err.code(), "support.config.parse");
    assert_eq!(err.stable_kind(), ErrorKind::UserActionRequired);
}

#[test]
fn deserialization_validates_ranges() {
    let err = deserialize_config(Node::Map(vec![(
        "argon2",
        Node::Map(vec![("memory_kib", Node::U64(1))]),
    )]))
    .expect_err("out-of-range config deserialized");
    assert!(err.to_string().contains("support.config.out_of_range"), "{err}");
}

#[test]
fn deserialization_validates_relations() {
    let err = deserialize_config(Node::Map(vec![(
        "transport",
        Node::Map(vec![("backoff_base", Node::U64(100_000)), ("backoff_cap", Node::U64(1))]),
    )]))
    .expect_err("invalid relation deserialized");
    assert!(err.to_string().contains("support.config.relation_violation"), "{err}");
}

#[test]
fn nested_transport_table_overrides_max_retries() {
    let cfg = deserialize_config(Node::Map(vec![(
        "transport",
        Node::Map(vec![("max_retries", Node::U64(10))]),
    )]))
    .expect("nested transport table");
    assert_eq!(cfg.transport_max_retries(), 10);
    assert_eq!(cfg.transport_piece_size(), AppConfig::defaults().transport_piece_size());
}

#[derive(Clone)]
enum Node {
    U64(u64),
    Map(Vec<(&'static str, Node)>),
}

fn deserialize_config(node: Node) -> Result<AppConfig, serde::de::value::Error> {
    use serde::Deserialize as _;
    AppConfig::deserialize(node)
}

impl<'de> serde::Deserializer<'de> for Node {
    type Error = serde::de::value::Error;

    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: serde::de::Visitor<'de>,
    {
        match self {
            Node::U64(value) => visitor.visit_u64(value),
            Node::Map(entries) => visitor.visit_map(NodeMap { entries, index: 0 }),
        }
    }

    fn deserialize_option<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: serde::de::Visitor<'de>,
    {
        visitor.visit_some(self)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

struct NodeMap {
    entries: Vec<(&'static str, Node)>,
    index: usize,
}

impl<'de> serde::de::MapAccess<'de> for NodeMap {
    type Error = serde::de::value::Error;

    fn next_key_seed<K>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error>
    where
        K: serde::de::DeserializeSeed<'de>,
    {
        use serde::de::IntoDeserializer as _;
        let Some((key, _)) = self.entries.get(self.index) else {
            return Ok(None);
        };
        seed.deserialize(key.into_deserializer()).map(Some)
    }

    fn next_value_seed<V>(&mut self, seed: V) -> Result<V::Value, Self::Error>
    where
        V: serde::de::DeserializeSeed<'de>,
    {
        let Some(entry) = self.entries.get_mut(self.index) else {
            return Err(serde::de::Error::custom("map value missing"));
        };
        let (_, value) = std::mem::replace(entry, ("", Node::U64(0)));
        self.index += 1;
        seed.deserialize(value)
    }
}
