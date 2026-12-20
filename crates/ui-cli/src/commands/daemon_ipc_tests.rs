use super::*;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use protocol::{QueryResult, SessionState};

use super::tests::harness;
use crate::backend;

static SOCKET_SEQ: AtomicU64 = AtomicU64::new(0);

fn next_data_dir() -> PathBuf {
    std::env::temp_dir().join(format!(
        "unifs-cli-daemon-ipc-{}-{}",
        std::process::id(),
        SOCKET_SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}

fn next_socket() -> PathBuf {
    let n = SOCKET_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("unifs-cli-ipc-{}-{n}.sock", std::process::id()))
}

#[test]
fn daemon_connect_error_message_maps_connection_failure() {
    let socket = PathBuf::from("/tmp/unifs.sock");
    let err = IpcdError::Io(io::Error::new(io::ErrorKind::ConnectionRefused, "refused"));
    let msg = daemon_connect_error_message(&socket, &err);
    assert!(msg.contains("could not connect"));
    assert!(msg.contains("unifsd"));
}

#[test]
fn connect_account_over_ipc_with_runtime_held() {
    let data_dir = next_data_dir();
    let app = harness::build_core_local_for_test(data_dir).expect("build app");
    let socket = next_socket();
    let socket_for_bind = socket.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let server_task = std::thread::spawn(move || {
        let app = app;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        runtime.block_on(async move {
            let server = ipc::Server::bind(app.handle(), socket_for_bind, 8).expect("bind");
            ready_tx.send(()).expect("ready signal");
            let _ = server.run().await;
        })
    });
    ready_rx.recv().expect("server ready");

    let session = connect_daemon(&socket).expect("connect");
    let handle = backend::query_session_state(session.core()).expect("query");
    let report = backend::wait_for_query_result(&handle, Duration::from_secs(5)).expect("session");
    match report {
        QueryResult::SessionState(state) => assert_eq!(state.state, SessionState::NoVault),
        _ => panic!("unexpected session reply"),
    }

    let command =
        backend::submit_connect_account(session.core(), types::ProviderId::Local).expect("submit");
    let terminal =
        backend::wait_for_command_terminal(&command, Duration::from_secs(10)).expect("terminal");
    assert!(
        matches!(terminal, protocol::RequestEvent::Completed(_)),
        "connect-account failed: {terminal:?}"
    );

    drop(session);
    let _ = std::fs::remove_file(&socket);
    drop(server_task);
}

#[test]
fn detached_connect_account_is_flushed_before_the_client_closes() {
    let data_dir = next_data_dir();
    let app = harness::build_core_local_for_test(data_dir).expect("build app");
    let socket = next_socket();
    let socket_for_bind = socket.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let server_task = std::thread::spawn(move || {
        let app = app;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        runtime.block_on(async move {
            let server = ipc::Server::bind(app.handle(), socket_for_bind, 8).expect("bind");
            ready_tx.send(()).expect("ready signal");
            let _ = server.run().await;
        })
    });
    ready_rx.recv().expect("server ready");

    let session = connect_daemon(&socket).expect("connect");
    let command =
        backend::submit_connect_account(session.core(), types::ProviderId::Local).expect("submit");
    let request_id = command.request_id();
    assert!(
        runner::finish(session.core(), command, true, "account connect")
            .expect("detached finish")
            .is_none(),
        "detached mode must not wait for a terminal event"
    );
    session.close();

    let session = connect_daemon(&socket).expect("reconnect");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let handle = backend::query_operations(session.core()).expect("query operations");
        let result =
            backend::wait_for_query_result(&handle, Duration::from_secs(5)).expect("operations");
        if let QueryResult::Operations(list) = result {
            if list.operations.iter().any(|operation| operation.request_id == request_id) {
                break;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the daemon never registered the detached operation"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    session.close();

    let _ = std::fs::remove_file(&socket);
    drop(server_task);
}
