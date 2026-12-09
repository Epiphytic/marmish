//! Closed test-only protocol for the local hold-resolution fixture.

use super::{IO_TIMEOUT, Request, Response, exchange};
use crate::journal::{Resolution, ResolutionDisposition};
use crate::stream_hold_inspection::{HoldEntry, HoldOwnership, HoldState, valid_handle};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Disposition {
    Resolved,
    AlreadyResolved,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    pub(crate) schema: u8,
    pub(crate) hold: HoldEntry,
    pub(crate) disposition: Disposition,
    pub(crate) resolved_from_revision: i64,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Outcome {
    Operator(Receipt),
    TransportAcked,
    Refused(&'static str),
    Uncertain,
}

const REFUSALS: &[&str] = &[
    "invalid_request",
    "busy",
    "stream_hold_unknown",
    "stream_hold_stale_revision",
    "stream_hold_not_uncertain",
    "stream_hold_integrity",
    "stream_hold_transport_owned",
    "stream_hold_owner_unknown",
    "stream_hold_clock",
    "stream_hold_unavailable",
];

pub(crate) fn valid_request(handle: &str, revision: i64, consent: bool) -> bool {
    consent && revision > 0 && valid_handle(handle)
}

pub(crate) fn resolved(resolution: Resolution) -> Response {
    let receipt = Receipt {
        schema: 1,
        hold: resolution.entry,
        disposition: match resolution.disposition {
            ResolutionDisposition::Resolved => Disposition::Resolved,
            ResolutionDisposition::AlreadyResolved => Disposition::AlreadyResolved,
        },
        resolved_from_revision: resolution.from_revision,
    };
    Response::accepted(|response| response.stream_hold_resolution = Some(receipt))
}

pub(crate) fn refusal(error: Error) -> Response {
    let category = match error {
        Error::Invalid("stream_hold_already_acked") => "stream_hold_already_acked",
        Error::Invalid("clock") => "stream_hold_clock",
        Error::Storage(category) | Error::Invalid(category) if REFUSALS.contains(&category) => {
            category
        }
        _ => "stream_hold_unavailable",
    };
    Response::failure(category)
}

fn decode(response: Response, handle: &str, revision: i64) -> Result<Outcome> {
    let invalid = Error::Invalid("stream_hold_local_response");
    if response.result.is_some()
        || response.command.is_some()
        || response.stream.is_some()
        || response.stream_hold_page.is_some()
    {
        return Err(invalid);
    }
    match (
        response.ok,
        response.stream_hold_resolution,
        response.error.as_deref(),
    ) {
        (true, Some(receipt), None)
            if valid_request(handle, revision, true)
                && receipt.schema == 1
                && receipt.hold.handle == handle
                && receipt.resolved_from_revision == revision
                && receipt.hold.observed_revision > revision
                && receipt.hold.state == HoldState::OperatorResolved
                && receipt.hold.transport_owner == HoldOwnership::Clear =>
        {
            Ok(Outcome::Operator(receipt))
        }
        (false, None, Some("stream_hold_already_acked")) => Ok(Outcome::TransportAcked),
        (false, None, Some("operation_uncertain")) => Ok(Outcome::Uncertain),
        (false, None, Some(category)) => REFUSALS
            .iter()
            .copied()
            .find(|code| *code == category)
            .map(Outcome::Refused)
            .ok_or(invalid),
        _ => Err(invalid),
    }
}

pub(crate) async fn raw_resolve(
    path: &Path,
    handle: &str,
    revision: i64,
    consent: bool,
) -> Result<Response> {
    exchange(
        path,
        &Request::StreamHoldResolve {
            handle: handle.to_owned(),
            observed_revision: revision,
            acknowledge_possible_execution: consent,
        },
        IO_TIMEOUT,
    )
    .await
}

pub(crate) async fn resolve(path: &Path, handle: &str, revision: i64) -> Outcome {
    raw_resolve(path, handle, revision, true)
        .await
        .and_then(|reply| decode(reply, handle, revision))
        .unwrap_or(Outcome::Uncertain)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const HANDLE: &str = "00000000000000000000000000000001";

    #[test]
    fn stream_hold_ipc_resolution_request_is_closed() {
        let mut valid = json!({"operation":"stream_hold_resolve","handle":HANDLE,
            "observed_revision":1,"acknowledge_possible_execution":true});
        let decoded: Request = serde_json::from_value(valid.clone()).unwrap();
        assert!(decoded.is_hold_resolve());
        assert!(!decoded.is_command());
        for (key, value) in [
            ("observed_revision", json!(1.5)),
            ("acknowledge_possible_execution", json!(1)),
            ("handle", json!(null)),
            ("account", json!(HANDLE)),
        ] {
            let mut invalid = valid.clone();
            invalid[key] = value;
            assert!(serde_json::from_value::<Request>(invalid).is_err(), "{key}");
        }
        let duplicate = serde_json::to_string(&valid).unwrap().replacen(
            "\"observed_revision\":1",
            "\"observed_revision\":1,\"observed_revision\":2",
            1,
        );
        assert!(serde_json::from_str::<Request>(&duplicate).is_err());
        valid
            .as_object_mut()
            .unwrap()
            .remove("acknowledge_possible_execution");
        assert!(serde_json::from_value::<Request>(valid).is_err());
    }

    fn receipt() -> serde_json::Value {
        json!({"ok":true,"result":null,"error":null,"stream_hold_resolution":{
            "schema":1,"disposition":"resolved","resolved_from_revision":1,"hold":{
                "handle":HANDLE,"observed_revision":2,"state":"operator_resolved",
                "category":"negotiation","hold_since_unix_s":null,"transport_owner":"clear",
                "evidence":"none"
            }
        }})
    }

    #[test]
    fn stream_hold_ipc_rejects_malformed_replies() {
        let parsed = |value| {
            serde_json::from_value::<Response>(value)
                .map_err(|_| Error::Invalid("stream_hold_local_response"))
                .and_then(|response| decode(response, HANDLE, 1))
        };
        let valid: Response = serde_json::from_value(receipt()).unwrap();
        assert!(matches!(decode(valid, HANDLE, 1), Ok(Outcome::Operator(_))));
        for (path, value) in [
            ("/stream_hold_resolution/schema", json!(2)),
            (
                "/stream_hold_resolution/disposition",
                json!("operator_resolved"),
            ),
            ("/stream_hold_resolution/resolved_from_revision", json!(2)),
            (
                "/stream_hold_resolution/hold/handle",
                json!("00000000000000000000000000000002"),
            ),
            ("/stream_hold_resolution/hold/observed_revision", json!(1)),
            (
                "/stream_hold_resolution/hold/transport_owner",
                json!("active"),
            ),
            ("/stream_hold_resolution/hold/state", json!("uncertain")),
            ("/result", json!({"mixed":true})),
            ("/error", json!("busy")),
            ("/ok", json!(false)),
        ] {
            let mut mixed = receipt();
            *mixed.pointer_mut(path).unwrap() = value;
            assert!(parsed(mixed).is_err(), "{path}");
        }
        assert!(decode(Response::failure("arbitrary_detail"), HANDLE, 1).is_err());
        assert!(serde_json::from_str::<Receipt>(r#"{"schema":1,"schema":2}"#).is_err());
    }

    #[tokio::test]
    async fn stream_hold_ipc_ordinary_readers_reject_resolution_envelope() {
        use crate::ipc::{
            bind, command_request, read_frame, request, stream_hold_list, stream_request,
            write_frame,
        };
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let socket = root.path().join("ipc.sock");
        let listener = bind(&socket).unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().await.unwrap();
                read_frame::<Request>(&mut stream).await.unwrap();
                write_frame(&mut stream, &receipt()).await.unwrap();
            }
        });
        assert!(matches!(
            request(&socket, &Request::Status {}).await,
            Err(Error::Invalid("ipc_response"))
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
            stream_request(
                &socket,
                crate::stream_service::StreamLocalRequest::Inspect {}
            )
            .await,
            Err(Error::Invalid("stream_local_response"))
        ));
        assert!(matches!(
            stream_hold_list(&socket, None, None).await,
            Err(Error::Invalid("stream_hold_local_response"))
        ));
        server.await.unwrap();
    }
}
