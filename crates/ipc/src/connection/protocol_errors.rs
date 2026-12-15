use protocol::ProtocolError;

pub(crate) fn protocol_error_to_client_message(error: &ProtocolError) -> String {
    match error {
        ProtocolError::InvalidErrorCode => "invalid error code".to_owned(),
        ProtocolError::InvalidContextToken => "invalid context token".to_owned(),
        ProtocolError::InvalidProgressRate => "invalid progress rate".to_owned(),
        ProtocolError::CommandBusFull => "command bus full".to_owned(),
        ProtocolError::CommandBusClosed => "command bus closed".to_owned(),
        ProtocolError::QueryBusFull => "query bus full".to_owned(),
        ProtocolError::QueryBusClosed => "query bus closed".to_owned(),
        ProtocolError::QueryReplyClosed => "query reply closed".to_owned(),
        ProtocolError::QueryStreamClosed => "query stream closed".to_owned(),
        ProtocolError::RequestStreamClosed => "request stream closed".to_owned(),
        ProtocolError::EventStreamClosed => "event stream closed".to_owned(),
        ProtocolError::EventStreamOverflowed { skipped } => {
            format!("event stream overflowed, {skipped} events skipped")
        }
    }
}
