use marmish_native::ipc;
use serde_json::{Value, json};
use std::{
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    process::Stdio,
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn native_streams_prints_only_the_json_entries() {
    let directory = tempfile::Builder::new()
        .prefix("msh")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let profile = directory.path().join("default");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&profile)
        .unwrap();
    let config = json!({"version":1,"role":"client","relays":["wss://a.example/"],"tor":"off",
        "trusted_remotes":[],"execution_clients":[],"command_policy":{"version":1},
        "cwd":"/","limits":{},"aliases":{}});
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(profile.join("config.json"))
        .unwrap()
        .write_all(&serde_json::to_vec(&config).unwrap())
        .unwrap();
    let socket = directory.path().join("s");
    let listener = ipc::bind(&socket).unwrap();
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_marmish"))
        .arg("--state-dir")
        .arg(directory.path())
        .arg("--socket")
        .arg(&socket)
        .args(["--no-autostart", "streams"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let capture = tokio::spawn(async move {
        let mut out = Vec::new();
        let mut err = Vec::new();
        tokio::try_join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut err)).unwrap();
        (out, err)
    });
    let mut requests_seen = 0;
    let completed = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(child.wait(), async {
            for (request, response) in [
                (json!({"operation":"status"}), json!({"ok":true,"result":{"state":"active"},"error":null})),
                (json!({"operation":"stream","request":{"operation":"list","remote":null}}),
                 json!({"ok":true,"result":null,"error":null,"stream":{"state":"entries","entries":[]}})),
            ] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let length = stream.read_u32().await.unwrap() as usize;
                assert!((1..=65_536).contains(&length));
                let mut bytes = vec![0; length];
                stream.read_exact(&mut bytes).await.unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), request);
                let bytes = serde_json::to_vec(&response).unwrap();
                stream.write_u32(bytes.len() as u32).await.unwrap();
                stream.write_all(&bytes).await.unwrap();
                requests_seen += 1;
            }
        })
    })
    .await;
    let killed_status = if completed.is_err() {
        let _ = child.kill().await;
        child.wait().await.ok()
    } else {
        None
    };
    let (out, err) = capture.await.unwrap();
    let (status, ()) = completed.unwrap_or_else(|_| {
        panic!(
            "streams fixture timed out after {requests_seen}/2 IPC replies, status={killed_status:?}, stdout={:?}, stderr={:?}",
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&err)
        )
    });
    let status = status.unwrap();
    assert!(
        status.success(),
        "{status}: {:?}",
        String::from_utf8_lossy(&err)
    );
    assert_eq!(out, b"[]\n");
    assert!(err.is_empty(), "{:?}", String::from_utf8_lossy(&err));
}
