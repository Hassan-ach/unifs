#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{decoded, round_trip};
use unifs_protocol::{Query, QueryResult, SessionState, SessionStateReport};

fn every_state() -> [SessionState; 3] {
    [SessionState::NoVault, SessionState::Locked, SessionState::Unlocked]
}

#[test]
fn session_state_query_has_no_payload_and_round_trips() {
    let query = Query::GetSessionState;
    round_trip(&query);
    let restored: Query = decoded(&query);
    assert_eq!(restored, query);
}

#[test]
fn every_session_state_round_trips_in_a_report() {
    for state in every_state() {
        let result = QueryResult::SessionState(SessionStateReport { state });
        round_trip(&result);
        let restored: QueryResult = decoded(&result);
        assert_eq!(restored, result);
    }
}

#[test]
fn session_state_report_preserves_the_state_value() {
    for state in every_state() {
        let restored: SessionStateReport = decoded(&SessionStateReport { state });
        assert_eq!(restored.state, state);
    }
}
