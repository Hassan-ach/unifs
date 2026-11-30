use super::*;
use crate::testing::{FakeClock, FakeDialogs, FakeIdentifiers};
use types::ProviderId;

#[test]
fn environment_is_carried_through_the_ports() {
    let environment = EnvironmentInfo::new(
        PathBuf::from("/tmp/config.toml"),
        PathBuf::from("/tmp/data"),
        PathBuf::from("/tmp/cache"),
        true,
    );
    let ports = UiPorts::new(
        Arc::new(FakeIdentifiers::sequence()),
        Arc::new(FakeDialogs::new()),
        Arc::new(FakeClock::new(1)),
        ProviderId::Gdrive,
    )
    .with_environment(environment.clone());
    assert_eq!(ports.environment(), Some(&environment));
}
