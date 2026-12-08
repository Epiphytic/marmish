use super::*;
use crate::{
    cli::tests::public,
    ipc::{self, Request, Response},
    stream_service::{StreamEntry, StreamLocalRequest as LocalRequest, StreamLocalResult},
    stream_session::tests::reply,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use marmish_stream::wire::{self, Binding, RequestBody, ResponseBody, Terminal};
use nostr::{key::PublicKey, nips::nip19::ToBech32};
use std::{os::unix::fs::PermissionsExt, path::Path, time::Duration};
use tokio::{
    io::AsyncReadExt,
    net::{UnixListener, UnixStream},
    time::timeout,
};

const CONFIG: &[u8] = br#"{"version":1,"role":"client","relays":["wss://z.example/","wss://a.example/"],"tor":"off","trusted_remotes":[],"execution_clients":[],"command_policy":{"version":1},"cwd":"/","limits":{},"aliases":{}}"#;
const STREAM: &str = "01010101010101010101010101010101";

pub(in crate::cli) struct Fixture {
    pub(in crate::cli) root: tempfile::TempDir,
    pub(in crate::cli) context: Context,
    pub(in crate::cli) listener: UnixListener,
}

impl Fixture {
    pub(in crate::cli) fn new() -> Self {
        let root = tempfile::Builder::new()
            .prefix("msh")
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .unwrap();
        let profile = root.path().join("default");
        std::fs::create_dir(&profile).unwrap();
        std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o700)).unwrap();
        let config = profile.join("config.json");
        std::fs::write(&config, CONFIG).unwrap();
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o600)).unwrap();
        let socket = root.path().join("s");
        let listener = ipc::bind(&socket).unwrap();
        let context = Context {
            profile: "default".into(),
            socket,
        };
        Self {
            root,
            context,
            listener,
        }
    }

    async fn dispatch(&self, argv: &[&str]) -> Result<u8> {
        let args = public(argv).unwrap();
        let config = CommandConfig::load(&self.root.path().join(&self.context.profile)).unwrap();
        dispatch(&args, &config, &self.context, args.command.as_ref()).await
    }

    pub(in crate::cli) async fn no_more_requests(&self) {
        // The caller has already returned, so any unexpected connection is queued.
        assert!(
            timeout(Duration::from_millis(30), self.listener.accept())
                .await
                .is_err()
        );
    }
}

async fn receive(listener: &UnixListener) -> (UnixStream, Request) {
    let (mut socket, _) = listener.accept().await.unwrap();
    let length = socket.read_u32().await.unwrap() as usize;
    assert!((1..=65_536).contains(&length));
    let mut bytes = vec![0; length];
    socket.read_exact(&mut bytes).await.unwrap();
    let request = serde_json::from_slice(&bytes).unwrap();
    (socket, request)
}

pub(in crate::cli) async fn readiness(listener: &UnixListener) {
    let (mut socket, request) = receive(listener).await;
    assert!(matches!(request, Request::Status {}));
    reply(
        &mut socket,
        Response::success(serde_json::json!({"state":"active"})),
    )
    .await;
}

pub(in crate::cli) fn parity_argv(root: &Path, socket: &Path) -> Vec<std::ffi::OsString> {
    [
        "marmish".into(),
        "--state-dir".into(),
        root.into(),
        "--socket".into(),
        socket.into(),
    ]
    .into_iter()
    .chain(
        [
            "--no-autostart",
            "cancel",
            "--stream",
            "malformed",
            "missing-alias",
        ]
        .map(Into::into),
    )
    .collect()
}

#[tokio::test]
async fn native_stream_cancel_uses_readiness_then_resolves_target_before_id() {
    let fixture = Fixture::new();
    let args = crate::cli::parse_public(&parity_argv(fixture.root.path(), &fixture.context.socket))
        .unwrap();
    let layout = crate::native_layout::ExecutableLayout {
        helper: fixture.root.path().join("unused-helper"),
        worker: fixture.root.path().join("unused-worker"),
    };
    let (result, ()) = timeout(Duration::from_secs(3), async {
        tokio::join!(
            crate::cli::run(args, false, &layout),
            readiness(&fixture.listener)
        )
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::Invalid("unknown_alias"))));
    fixture.no_more_requests().await;

    let args = crate::cli::parse_public(&parity_argv(fixture.root.path(), &fixture.context.socket))
        .unwrap();
    assert!(matches!(
        crate::cli::run(args, true, &layout).await,
        Err(Error::Invalid("daemon_operation"))
    ));
    fixture.no_more_requests().await;
}

#[tokio::test]
async fn invalid_stream_control_requests_send_no_ipc() {
    let fixture = Fixture::new();
    let cases: &[(&[&str], &str)] = &[
        (
            &["marmish", "cancel", "--stream", "bad", "absent"],
            "unknown_alias",
        ),
        (
            &["marmish", "-u", "absent", "cancel", "--stream", "bad"],
            "unknown_alias",
        ),
        (
            &[
                "marmish",
                "--relay",
                "wss://a.example/",
                "cancel",
                "--stream",
                "bad",
            ],
            "conflicting_destination",
        ),
        (
            &[
                "marmish",
                "--srv",
                "_relay._tcp.example.org",
                "cancel",
                "--stream",
                "bad",
            ],
            "conflicting_destination",
        ),
        (
            &["marmish", "cancel", "--local", "--stream", "bad"],
            "stream_id",
        ),
        (
            &[
                "marmish",
                "stream-reconcile",
                "bad",
                "--acknowledge-possible-live",
            ],
            "stream_id",
        ),
        (&["marmish", "status"], "stream_operation"),
    ];
    for &(argv, expected) in cases {
        let result = timeout(Duration::from_secs(3), fixture.dispatch(argv))
            .await
            .unwrap();
        assert!(
            matches!(result, Err(Error::Invalid(error)) if error == expected),
            "{argv:?}: {result:?}"
        );
        fixture.no_more_requests().await;
    }
}

#[tokio::test]
async fn streams_forwards_bare_and_selected_list_filters() {
    let fixture = Fixture::new();
    let account = PublicKey::from_hex(&"02".repeat(32))
        .unwrap()
        .to_bech32()
        .unwrap();
    let cases: &[(&[&str], Option<String>)] = &[
        (&["marmish", "streams"], None),
        (
            &["marmish", "streams", &account],
            Some(hex::encode([2; 32])),
        ),
        (
            &["marmish", "-u", &account, "streams"],
            Some(hex::encode([2; 32])),
        ),
    ];
    for (argv, expected) in cases {
        let (result, ()) = timeout(Duration::from_secs(3), async {
            tokio::join!(fixture.dispatch(argv), async {
                let (mut socket, request) = receive(&fixture.listener).await;
                assert!(matches!(request, Request::Stream { request: LocalRequest::List { remote } } if &remote == expected));
                reply(&mut socket, Response::stream(StreamLocalResult::Entries { entries: vec![] })).await;
            })
        })
        .await
        .unwrap();
        assert_eq!(result.unwrap(), 0);
        fixture.no_more_requests().await;
    }
}

fn entry(direction: &str, terminal: Option<Terminal>) -> StreamEntry {
    StreamEntry {
        stream: STREAM.into(),
        session: hex::encode([3; 16]),
        client: hex::encode([4; 32]),
        server: hex::encode([2; 32]),
        direction: direction.into(),
        state: "open".into(),
        open_digest: None,
        group_sha256: hex::encode([5; 32]),
        active: terminal.is_none(),
        cancel_requested: terminal.is_some(),
        terminal,
        child_disposition: None,
    }
}

#[tokio::test]
async fn local_stream_administration_preserves_requests_and_exit_codes() {
    let fixture = Fixture::new();
    let (cancel, ()) = timeout(Duration::from_secs(3), async {
        tokio::join!(
            fixture.dispatch(&["marmish", "cancel", "--stream", STREAM, "--local"]),
            async {
                let (mut socket, request) = receive(&fixture.listener).await;
                assert!(matches!(request, Request::Stream { request: LocalRequest::AdminCancel { stream } } if stream == STREAM));
                reply(&mut socket, Response::stream(StreamLocalResult::Pending)).await;
                let (mut socket, request) = receive(&fixture.listener).await;
                assert!(matches!(request, Request::Stream { request: LocalRequest::List { remote: None } }));
                reply(&mut socket, Response::stream(StreamLocalResult::Entries {
                    entries: vec![entry("server", Some(Terminal::Cancelled))],
                })).await;
            }
        )
    })
    .await
    .unwrap();
    assert_eq!(cancel.unwrap(), 130);
    let (reconcile, ()) = timeout(Duration::from_secs(3), async {
        tokio::join!(
            fixture.dispatch(&["marmish", "stream-reconcile", STREAM, "--acknowledge-possible-live"]),
            async {
                let (mut socket, request) = receive(&fixture.listener).await;
                assert!(matches!(request, Request::Stream { request: LocalRequest::AdminReconcile { stream, acknowledge_possible_live: true } } if stream == STREAM));
                reply(&mut socket, Response::stream(StreamLocalResult::Pending)).await;
            }
        )
    })
    .await
    .unwrap();
    assert_eq!(reconcile.unwrap(), 0);
    fixture.no_more_requests().await;
}

#[tokio::test]
async fn remote_stream_cancel_forwards_canonical_relay_vector() {
    let fixture = Fixture::new();
    let account = PublicKey::from_hex(&"02".repeat(32))
        .unwrap()
        .to_bech32()
        .unwrap();
    let cases: &[(&[&str], Option<String>)] = &[
        (&["marmish", "cancel", "--stream", STREAM], None),
        (
            &["marmish", "cancel", "--stream", STREAM, &account],
            Some(hex::encode([2; 32])),
        ),
        (
            &[
                "marmish",
                "--relay",
                "wss://z.example/",
                "--relay",
                "wss://a.example/",
                "-u",
                &account,
                "cancel",
                "--stream",
                STREAM,
            ],
            Some(hex::encode([2; 32])),
        ),
    ];
    for (argv, expected) in cases {
        let (result, ()) = timeout(Duration::from_secs(3), async {
            tokio::join!(fixture.dispatch(argv), async {
                let (mut socket, list) = receive(&fixture.listener).await;
                assert!(matches!(list, Request::Stream { request: LocalRequest::List { remote } } if &remote == expected));
                reply(&mut socket, Response::stream(StreamLocalResult::Entries { entries: vec![entry("client", None)] })).await;
                let (mut socket, frame) = receive(&fixture.listener).await;
                let Request::Stream { request: LocalRequest::Frame { frame_base64, relays } } = frame else {
                    panic!("expected stream cancellation frame");
                };
                assert_eq!(relays, ["wss://a.example/", "wss://z.example/"]);
                let bytes = STANDARD.decode(frame_base64).unwrap();
                let request = wire::decode_request(&bytes).unwrap();
                assert!(matches!(request.body, RequestBody::Cancel));
                let binding = Binding {
                    stream: [1; 16],
                    session: [3; 16],
                    client: [4; 32],
                    server: [2; 32],
                };
                assert!(request.binding == binding);
                assert_eq!(request.sequence, 0);
                let response = wire::Response {
                    binding,
                    sequence: 0,
                    request_sha256: wire::request_digest(&bytes),
                    body: ResponseBody::Exchange {
                        stdin_accepted: 0,
                        stdin_delivered: 0,
                        stdin_closed: true,
                        stdout: None,
                        stderr: None,
                        stdout_eof: Some(0),
                        stderr_eof: Some(0),
                        cancel_requested: true,
                        terminal: Some(Terminal::Cancelled),
                    },
                };
                reply(&mut socket, Response::stream(StreamLocalResult::Frame {
                    frame_base64: STANDARD.encode(wire::encode_response(&response).unwrap()),
                })).await;
            })
        })
        .await
        .unwrap();
        assert_eq!(result.unwrap(), 130);
        fixture.no_more_requests().await;
    }
}
