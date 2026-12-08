use super::*;
use crate::stream_hold_inspection::{
    HoldCategory, HoldEntry, HoldEvidence, HoldIndex, HoldOwnership, HoldState,
};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};

fn listen() -> (tempfile::TempDir, PathBuf, UnixListener) {
    let directory = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let socket = directory.path().join("h");
    let listener = bind(&socket).unwrap();
    (directory, socket, listener)
}

fn sample_handle(id: usize) -> String {
    format!("{id:032x}")
}

fn sample_entry(id: usize) -> HoldEntry {
    HoldEntry {
        handle: sample_handle(id),
        observed_revision: i64::MAX,
        state: HoldState::OperatorResolved,
        category: HoldCategory::Negotiation,
        hold_since_unix_s: Some(i64::MAX as u64),
        transport_owner: HoldOwnership::Clear,
        evidence: HoldEvidence::NativePublicationObserved,
    }
}

#[test]
fn stream_hold_requests_are_closed() {
    for body in [
        r#"{"operation":"stream_hold_list","extra":1}"#,
        r#"{"operation":"stream_hold_list","limit":1,"limit":2}"#,
        r#"{"operation":"stream_hold_list","after":null,"after":"x"}"#,
        r#"{"operation":"stream_hold_list","after":42}"#,
        r#"{"operation":"stream_hold_list","limit":-1}"#,
        r#"{"operation":"stream_hold_list","limit":1.5}"#,
    ] {
        assert!(serde_json::from_str::<Request>(body).is_err(), "{body}");
    }
    assert!(matches!(
        serde_json::from_str::<Request>(r#"{"operation":"stream_hold_list"}"#).unwrap(),
        Request::StreamHoldList {
            after: None,
            limit: None
        }
    ));
}

#[test]
fn hold_page_wire_rejects_extra_and_duplicate_fields() {
    for body in [
        r#"{"schema":1,"holds":[],"next_cursor":null,"extra":true}"#,
        r#"{"schema":1,"holds":[],"holds":[],"next_cursor":null}"#,
    ] {
        assert!(serde_json::from_str::<HoldPage>(body).is_err(), "{body}");
    }
    let mut entry = serde_json::to_value(sample_entry(1)).unwrap();
    entry["transport_owner"] = json!("unrecognized");
    assert!(serde_json::from_value::<HoldEntry>(entry).is_err());
}

#[tokio::test(start_paused = true)]
async fn hold_list_exchange_times_out_and_command_codec_cannot_send_it() {
    let (_directory, socket, listener) = listen();
    assert!(matches!(
        command_request(
            &socket,
            &Request::StreamHoldList {
                after: None,
                limit: None,
            }
        )
        .await,
        Err(Error::Invalid("command_local_operation"))
    ));
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        assert!(matches!(
            read_frame::<Request>(&mut socket).await.unwrap(),
            Request::StreamHoldList { .. }
        ));
        std::future::pending::<()>().await;
    });
    let started = tokio::time::Instant::now();
    assert!(matches!(
        stream_hold_list(&socket, None, None).await,
        Err(Error::Timeout)
    ));
    assert_eq!(tokio::time::Instant::now() - started, IO_TIMEOUT);
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn stream_hold_list_remains_readable_before_activation_and_while_owner_is_stalled() {
    let (_directory, socket, listener) = listen();
    let (queue, owner) = mpsc::channel(1);
    let (respond, _response) = oneshot::channel();
    queue
        .try_send(Pending {
            request: Request::Received {
                after: None,
                limit: 1,
            },
            respond,
            deadline: tokio::time::Instant::now() + IO_TIMEOUT,
        })
        .ok()
        .unwrap();
    let (release, barrier) = oneshot::channel();
    let stalled_owner = tokio::spawn(async move {
        barrier.await.unwrap();
        owner.len()
    });
    let (_status, statuses) = watch::channel(Response::success(json!({"state":"activating"})));
    let (publish, holds) = watch::channel(None);
    let server = tokio::spawn(serve_with_holds(
        listener,
        queue.clone(),
        statuses,
        Some(holds),
    ));

    let cursor = sample_handle(7);
    assert!(matches!(
        stream_hold_list(&socket, Some(&cursor), None).await,
        Err(Error::Invalid("stream_hold_not_ready"))
    ));
    assert!(matches!(
        stream_hold_list(&socket, Some("malformed"), None).await,
        Err(Error::Invalid("stream_hold_invalid_cursor"))
    ));
    assert!(matches!(
        stream_hold_list(&socket, None, Some(0)).await,
        Err(Error::Invalid("invalid_request"))
    ));
    publish.send_replace(Some(Arc::new(HoldIndex::new(Vec::new()))));
    let page = stream_hold_list(&socket, None, None).await.unwrap();
    assert_eq!(page.schema, 1);
    assert!(page.holds.is_empty());
    assert_eq!(page.next_cursor, None);
    let status = request(&socket, &Request::Status {}).await.unwrap();
    assert_eq!(status.result.unwrap()["state"], "activating");

    publish.send_replace(Some(Arc::new(HoldIndex::new(
        (1..=65).rev().map(sample_entry).collect(),
    ))));
    let page = stream_hold_list(&socket, None, Some(64)).await.unwrap();
    assert_eq!(page.holds.len(), 64);
    assert_eq!(page.holds.first().unwrap().handle, sample_handle(1));
    assert_eq!(page.next_cursor, Some(sample_handle(64)));
    let encoded = serde_json::to_value(Response::stream_hold_page(page.clone())).unwrap();
    assert_eq!(encoded["stream_hold_page"].as_object().unwrap().len(), 3);
    assert_eq!(
        encoded["stream_hold_page"]["holds"][0],
        json!({
            "handle": sample_handle(1),
            "observed_revision": i64::MAX,
            "state": "operator_resolved",
            "category": "negotiation",
            "hold_since_unix_s": i64::MAX,
            "transport_owner": "clear",
            "evidence": "native_publication_observed"
        })
    );
    assert!(serde_json::to_vec(&encoded).unwrap().len() < FRAME_LIMIT);

    let next = stream_hold_list(&socket, page.next_cursor.as_deref(), Some(64))
        .await
        .unwrap();
    assert_eq!(next.holds, [sample_entry(65)]);
    assert_eq!(next.next_cursor, None);
    assert!(matches!(
        stream_hold_list(&socket, Some("A".repeat(32).as_str()), None).await,
        Err(Error::Invalid("stream_hold_invalid_cursor"))
    ));
    for limit in [0, 65] {
        assert!(matches!(
            stream_hold_list(&socket, None, Some(limit)).await,
            Err(Error::Invalid("invalid_request"))
        ));
    }
    publish.send_replace(Some(Arc::new(HoldIndex::new(vec![sample_entry(65)]))));
    assert!(matches!(
        stream_hold_list(&socket, page.next_cursor.as_deref(), None).await,
        Err(Error::Invalid("stream_hold_invalid_cursor"))
    ));
    assert_eq!(queue.capacity(), 0);
    release.send(()).unwrap();
    assert_eq!(stalled_owner.await.unwrap(), 1);
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn stream_hold_clients_reject_mixed_envelopes_and_unsupported_schema() {
    use crate::stream_service::{StreamLocalRequest, StreamLocalResult};
    let (_directory, socket, listener) = listen();
    let page = HoldPage {
        schema: 1,
        holds: Vec::new(),
        next_cursor: None,
    };
    let mut mixed = Response::stream_hold_page(page.clone());
    mixed.stream = Some(StreamLocalResult::Failure {
        category: "refused".into(),
    });
    let untrusted = Response::failure("secret_from_fake_socket");
    let server = tokio::spawn(async move {
        let responses = [
            mixed,
            Response::stream_hold_page(HoldPage {
                schema: 2,
                ..page.clone()
            }),
            untrusted,
            Response::stream_hold_page(page.clone()),
            Response::stream_hold_page(page.clone()),
            Response::stream_hold_page(page),
        ];
        for response in responses {
            let (mut connection, _) = listener.accept().await.unwrap();
            read_frame::<Request>(&mut connection).await.unwrap();
            write_frame(&mut connection, &response).await.unwrap();
        }
    });
    for _ in 0..3 {
        assert!(matches!(
            stream_hold_list(&socket, None, None).await,
            Err(Error::Invalid("stream_hold_local_response"))
        ));
    }
    assert!(matches!(
        stream_request(&socket, StreamLocalRequest::Inspect {}).await,
        Err(Error::Invalid("stream_local_response"))
    ));
    assert!(matches!(
        command_request(
            &socket,
            &Request::CommandInvocations {
                after: None,
                limit: 1
            }
        )
        .await,
        Err(Error::Invalid("command_local_response"))
    ));
    assert!(matches!(
        request(&socket, &Request::Status {}).await,
        Err(Error::Invalid("ipc_response"))
    ));
    server.await.unwrap();
}
