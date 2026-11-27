#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use unifs_crypto::{
    derive_envelope_key, derive_file_key, derive_recovery_copy_key, derive_recovery_lookup,
    validate_argon2_policy, Argon2Limits, Argon2Policy, RecoveryKey, SecretKey,
};
use unifs_support::AppConfig;
use unifs_types::{FileId, KeyVersion};

fn fixture(key: &str) -> String {
    fixtures::value("key_schedule.txt", key)
}

fn recovery_key() -> RecoveryKey {
    RecoveryKey::from_secret_bytes(fixtures::hex32(&fixture("recovery_secret")))
}

#[test]
fn recovery_lookup_and_copy_key_match_the_pinned_vectors() {
    let key = recovery_key();
    assert_eq!(derive_recovery_lookup(&key).unwrap().to_lower_hex(), fixture("lookup_id"));
    let copy_key = derive_recovery_copy_key(&key).unwrap();
    assert_eq!(
        copy_key.expose().iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
        fixture("recovery_copy_key")
    );
}

#[test]
fn lookup_id_and_copy_key_are_independent_derivations() {
    let key = recovery_key();
    let lookup = derive_recovery_lookup(&key).unwrap();
    let copy = derive_recovery_copy_key(&key).unwrap();
    let lookup_bytes = lookup.as_bytes();
    assert_ne!(&lookup_bytes[..], &copy.expose()[..16]);
    assert_ne!(copy.expose(), &[0u8; 32]);
}

#[test]
fn per_file_keys_match_the_pinned_vectors_for_two_key_versions() {
    let root = SecretKey::from_bytes(fixtures::hex32(&fixture("file_root_key")));
    let file_id = FileId::parse_str("00010203-0405-0607-0809-0a0b0c0d0e0f").unwrap();
    let version_one = derive_file_key(&root, &file_id, KeyVersion(1)).unwrap();
    let version_three = derive_file_key(&root, &file_id, KeyVersion(3)).unwrap();
    assert_eq!(hex_of(version_one.expose()), fixture("file_key_v1"));
    assert_eq!(hex_of(version_three.expose()), fixture("file_key_v3"));
    assert_ne!(version_one.expose(), version_three.expose());
}

#[test]
fn per_file_key_rejects_a_zero_key_version() {
    let root = SecretKey::from_bytes([7u8; 32]);
    let file_id = FileId::parse_str("09090909-0909-0909-0909-090909090909").unwrap();
    assert_eq!(
        derive_file_key(&root, &file_id, KeyVersion(0)).unwrap_err(),
        unifs_crypto::Error::KeyVersion
    );
}

#[test]
fn argon2id_matches_the_pinned_cli_vector() {
    let policy = Argon2Policy::new(
        fixture("argon2_memory_kib").parse().unwrap(),
        fixture("argon2_iterations").parse().unwrap(),
        fixture("argon2_parallelism").parse().unwrap(),
    );
    let limits = Argon2Limits::from_config(&AppConfig::defaults());
    let salt = fixtures::hex16(&fixture("argon2_salt"));
    let tag = argon2_tag(&fixture("argon2_password"), &salt, &policy);
    assert_eq!(hex_of(&tag), fixture("argon2_tag"));
    let key = derive_envelope_key(fixture("argon2_password").as_bytes(), &salt, &policy, &limits)
        .unwrap();
    assert_eq!(hex_of(key.expose()), fixture("envelope_key"));
}

#[test]
fn argon2id_matches_the_pinned_wider_vector() {
    let policy = Argon2Policy::new(
        fixture("argon2_wide_memory_kib").parse().unwrap(),
        fixture("argon2_wide_iterations").parse().unwrap(),
        fixture("argon2_wide_parallelism").parse().unwrap(),
    );
    let salt = fixtures::hex16(&fixture("argon2_salt"));
    let tag = argon2_tag(&fixture("argon2_password"), &salt, &policy);
    assert_eq!(hex_of(&tag), fixture("argon2_tag_wide"));
}

#[test]
fn policy_from_config_uses_the_support_defaults() {
    let config = AppConfig::defaults();
    let policy = Argon2Policy::from_config(&config);
    assert_eq!(policy.memory_kib(), config.argon2_memory_kib());
    assert_eq!(policy.iterations(), config.argon2_iterations());
    assert_eq!(policy.parallelism(), config.argon2_parallelism());
    let limits = Argon2Limits::from_config(&config);
    assert_eq!(limits.memory().min(), 19456);
    assert_eq!(limits.memory().max(), 524288);
    assert_eq!(limits.iterations().min(), 2);
    assert_eq!(limits.iterations().max(), 10);
    assert_eq!(limits.parallelism().min(), 1);
    assert_eq!(limits.parallelism().max(), 16);
}

#[test]
fn policy_bounds_are_rejected_on_each_field() {
    let limits = Argon2Limits::from_config(&AppConfig::defaults());
    for policy in [
        Argon2Policy::new(19455, 3, 4),
        Argon2Policy::new(524289, 3, 4),
        Argon2Policy::new(65536, 1, 4),
        Argon2Policy::new(65536, 11, 4),
        Argon2Policy::new(65536, 3, 0),
        Argon2Policy::new(65536, 3, 17),
    ] {
        assert_eq!(
            validate_argon2_policy(&policy, &limits).unwrap_err(),
            unifs_crypto::Error::KdfBounds
        );
    }
    assert!(validate_argon2_policy(&Argon2Policy::new(19456, 2, 1), &limits).is_ok());
}

#[test]
fn envelope_key_derivation_refuses_out_of_range_parameters_before_work() {
    let limits = Argon2Limits::from_config(&AppConfig::defaults());
    let salt = [3u8; 16];
    let error =
        derive_envelope_key(b"password", &salt, &Argon2Policy::new(8, 1, 1), &limits).unwrap_err();
    assert_eq!(error, unifs_crypto::Error::KdfBounds);
}

#[test]
fn different_salts_and_labels_separate_the_derived_keys() {
    let limits = Argon2Limits::from_config(&AppConfig::defaults());
    let policy = Argon2Policy::new(fixture("argon2_memory_kib").parse().unwrap(), 2, 1);
    let first = derive_envelope_key(b"pw", &[1u8; 16], &policy, &limits).unwrap();
    let second = derive_envelope_key(b"pw", &[2u8; 16], &policy, &limits).unwrap();
    assert!(!first.ct_eq(&second));
}

fn argon2_tag(password: &str, salt: &[u8; 16], policy: &Argon2Policy) -> [u8; 32] {
    use argon2::{Algorithm, Argon2, Params, Version};
    let params =
        Params::new(policy.memory_kib(), policy.iterations(), policy.parallelism(), Some(32))
            .unwrap();
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = [0u8; 32];
    argon.hash_password_into(password.as_bytes(), salt, &mut out).unwrap();
    out
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
