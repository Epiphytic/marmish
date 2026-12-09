//! Probe the release parser through the socket of a non-test daemon.
#![cfg(target_os = "linux")]

use serde_json::{Value, json};
use std::{io, path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, UnixStream},
    process::Command,
    time::{Instant, sleep, timeout},
};

async fn exchange(socket: &Path, json: &[u8]) -> io::Result<Value> {
    let mut stream = UnixStream::connect(socket).await?;
    assert_eq!(stream.peer_cred()?.uid(), unsafe { libc::geteuid() });
    stream.write_u32(json.len().try_into().unwrap()).await?;
    stream.write_all(json).await?;
    stream.shutdown().await?;
    let size = stream.read_u32().await? as usize;
    assert!((1..=65_536).contains(&size));
    let mut reply = vec![0; size];
    stream.read_exact(&mut reply).await?;
    Ok(serde_json::from_slice(&reply)?)
}

#[tokio::test]
async fn stream_hold_ipc_is_rejected_by_non_test_daemon() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("profiles");
    // Park TLS activation at a disposable loopback endpoint. The ordinary
    // daemon binds and authenticates its local socket before activation.
    let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay_url = format!("wss://{}/", relay.local_addr().unwrap());
    let relay_task = tokio::spawn(async move {
        let _connection = relay.accept().await.unwrap();
        std::future::pending::<()>().await;
    });
    let mut daemon = Command::new(env!("CARGO_BIN_EXE_marmishd"))
        .args(["--foreground", "--identity", "probe", "--state-dir"])
        .arg(&state)
        .args([
            "--key-storage",
            "file",
            "--tor",
            "off",
            "--relay",
            &relay_url,
        ])
        .env("HOME", root.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let actual = timeout(Duration::from_secs(25), async {
        let socket = loop {
            if let Ok(socket) = marmish_native::identity::socket_path_for(&state, "probe")
                && socket.exists()
            {
                break socket;
            }
            assert!(daemon.try_wait().unwrap().is_none(), "daemon exited before socket bind");
            assert!(Instant::now() < deadline, "daemon never bound socket");
            sleep(Duration::from_millis(20)).await;
        };
        let status = exchange(&socket, br#"{"operation":"status"}"#).await?;
        let reply = exchange(&socket, br#"{"operation":"stream_hold_resolve","handle":"00000000000000000000000000000001","observed_revision":1,"acknowledge_possible_execution":true}"#).await?;
        Ok::<_, io::Error>((socket, status, reply))
    }).await;
    let pid = daemon.id().expect("probe daemon still active") as i32;
    assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
    let stopped = timeout(Duration::from_secs(15), daemon.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    relay_task.abort();
    assert!(relay_task.await.unwrap_err().is_cancelled());
    assert!(
        stopped.status.success(),
        "probe daemon failed during orderly stop"
    );
    let (socket, status, reply) = actual.unwrap().unwrap();
    assert_eq!(
        status,
        json!({"ok":true,"result":{"state":"activating"},"error":null})
    );
    assert_eq!(
        reply,
        json!({"ok":false,"result":null,"error":"invalid_request"})
    );
    assert!(!socket.exists());
}
