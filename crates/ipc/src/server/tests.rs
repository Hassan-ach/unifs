use super::*;

use app::UnifsApp;
use app::UnifsAppBuilder;

fn test_app() -> UnifsApp {
    UnifsAppBuilder::in_memory().with_bus_capacity(16, 16, 16).build().expect("build test app")
}

fn test_socket() -> PathBuf {
    std::env::temp_dir().join(format!("unifs-server-{}.sock", uuid::Uuid::new_v4()))
}

#[tokio::test]
async fn server_new_stores_socket_path() {
    let app = test_app();
    let path = test_socket();
    let server = Server::bind(app.handle(), path.clone(), 32).expect("bind");
    assert_eq!(server.max_connections, 32);
    assert_eq!(server.socket_path(), path.as_path());
    let _ = std::fs::remove_file(&path);
}
