use super::*;

#[test]
fn format_version_never_moves_downward() {
    assert_eq!(
        accept_format_version(VaultFormatVersion(2), VaultFormatVersion(1)).unwrap_err().code(),
        "vault.replay.format_downgrade"
    );
    assert_eq!(
        accept_format_version(VaultFormatVersion(1), VaultFormatVersion(1)).unwrap(),
        VaultFormatVersion(1)
    );
    assert_eq!(
        accept_format_version(VaultFormatVersion(1), VaultFormatVersion(2)).unwrap(),
        VaultFormatVersion(2)
    );
}
