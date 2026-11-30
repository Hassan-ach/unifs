use super::*;
use protocol::{ErrorCode, ErrorContext};

fn dto(code: &str, kind: ErrorKind) -> ErrorDto {
    ErrorDto::new(ErrorCode::new(code).expect("valid code"), kind, ErrorContext::new())
}

#[test]
fn every_protocol_app_and_ui_code_has_a_specific_message() {
    for code in KNOWN_CODES {
        let message = message_for_code(code).unwrap_or_else(|| panic!("no message for {code}"));
        assert!(!message.is_empty(), "empty message for {code}");
    }
}

#[test]
fn drive_quota_messages_distinguish_a_full_account_from_the_daily_limit() {
    let full = message_for_code("provider.quota_exceeded").expect("quota message");
    assert!(full.contains("account is full"), "{full}");
    let daily = message_for_code("provider.daily_limit").expect("daily message");
    assert!(daily.contains("daily"), "{daily}");
    assert!(!daily.contains("account is full"), "{daily}");
}

#[test]
fn specific_messages_are_plain_sentences() {
    for code in KNOWN_CODES {
        let message = message_for_code(code).expect("catalog entry");
        assert!(message.ends_with('.'), "message for {code} does not end with a full stop");
        assert!(!message.contains('`'), "message for {code} contains a code span");
        assert!(!message.contains("provider returned"), "message for {code} quotes provider text");
        assert!(!message.contains(code), "message for {code} repeats its code");
    }
}

#[test]
fn every_kind_has_a_distinct_fallback() {
    let kinds = [
        ErrorKind::Transient,
        ErrorKind::RateLimited,
        ErrorKind::AuthExpired,
        ErrorKind::QuotaExceeded,
        ErrorKind::NotFound,
        ErrorKind::Integrity,
        ErrorKind::Conflict,
        ErrorKind::UserActionRequired,
        ErrorKind::Bug,
    ];
    let mut messages = Vec::new();
    for kind in kinds {
        let message = kind_message(kind);
        assert!(!message.is_empty());
        assert!(message.ends_with('.'));
        assert!(!messages.contains(&message), "duplicate fallback for {kind:?}");
        messages.push(message);
    }
}

#[test]
fn every_engine_namespace_has_a_message_and_unknown_names_do_not() {
    for namespace in ENGINE_NAMESPACES {
        let code = format!("{namespace}.something.bad");
        assert!(namespace_message(&code).is_some(), "no namespace message for {namespace}");
    }
    assert!(namespace_message("unknown.something").is_none());
    assert!(namespace_message("nothing").is_none());
}

#[test]
fn a_parts_lookup_matches_the_error_dto_lookup() {
    for code in KNOWN_CODES {
        for kind in [ErrorKind::Transient, ErrorKind::Bug] {
            assert_eq!(
                message_for_parts(code, kind),
                message_for(&dto(code, kind)),
                "parts lookup diverged for {code}"
            );
        }
    }
    assert_eq!(
        message_for_parts("future.code", ErrorKind::Conflict),
        kind_message(ErrorKind::Conflict)
    );
}

#[test]
fn an_unknown_code_falls_back_to_the_kind_message() {
    let error = dto("future.code.from_a_newer_core", ErrorKind::QuotaExceeded);
    assert_eq!(message_for(&error), kind_message(ErrorKind::QuotaExceeded));
}

#[test]
fn an_engine_code_uses_its_namespace_before_the_kind() {
    let error = dto("vault.integrity.binding", ErrorKind::Integrity);
    assert_eq!(message_for(&error), namespace_message("vault").expect("namespace"));
    assert_ne!(message_for(&error), kind_message(ErrorKind::Integrity));
}

#[test]
fn a_specific_code_wins_over_namespace_and_kind() {
    let error = dto("app.vault.invalid_password", ErrorKind::UserActionRequired);
    assert_eq!(message_for(&error), "That password is not correct.");
}

#[test]
fn known_codes_are_unique() {
    let mut sorted = KNOWN_CODES.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), KNOWN_CODES.len());
}

#[test]
fn the_generic_message_is_available_and_plain() {
    assert!(GENERIC_MESSAGE.ends_with('.'));
    assert!(!GENERIC_MESSAGE.is_empty());
}
