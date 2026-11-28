#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{decoded, round_trip};
use unifs_protocol::{Query, QueryResult, Thumbnail};
use unifs_types::NodeId;

fn node_id() -> NodeId {
    NodeId::parse_str("22222222-2222-4222-8222-222222222222").unwrap()
}

#[test]
fn thumbnail_query_carries_the_node_identifier_and_round_trips() {
    let query = Query::GetThumbnail { node_id: node_id() };
    round_trip(&query);
    let restored: Query = decoded(&query);
    assert_eq!(restored, query);
}

#[test]
fn thumbnail_result_preserves_present_bytes() {
    let result =
        QueryResult::Thumbnail(Thumbnail { node_id: node_id(), image: Some(vec![1, 2, 3]) });
    round_trip(&result);
    let restored: QueryResult = decoded(&result);
    assert_eq!(restored, result);
}

#[test]
fn thumbnail_result_preserves_absence() {
    let result = QueryResult::Thumbnail(Thumbnail { node_id: node_id(), image: None });
    round_trip(&result);
    let restored: QueryResult = decoded(&result);
    assert_eq!(restored, result);
}
