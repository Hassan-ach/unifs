use std::io;
use std::path::{Path, PathBuf};

use tokio::net::UnixListener;

pub fn default_socket_path() -> PathBuf {
    runtime_dir().join("unifs.sock")
}

pub fn bind_listener(path: &Path) -> io::Result<UnixListener> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    set_socket_mode(path)?;
    Ok(listener)
}

fn runtime_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Library/Application Support/Unifs");
    }
    std::env::temp_dir()
}

fn set_socket_mode(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_socket_path_ends_with_sock() {
        let path = default_socket_path();
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("unifs.sock"));
    }

    #[tokio::test]
    async fn bind_listener_creates_socket_file() {
        let path = std::env::temp_dir().join(format!("unifs-bind-{}.sock", uuid::Uuid::new_v4()));
        let _listener = bind_listener(&path).expect("bind");
        assert!(path.exists());
        let _ = std::fs::remove_file(&path);
    }
}
