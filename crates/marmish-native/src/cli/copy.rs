use super::CopyArgs;
use crate::stream_cli::ExecutionSignals;
use crate::{Error, Result, command_cli::Context, copy_cli, copy_local_gc};
use marmish_stream::copy_protocol::Direction;
use std::{io::Write, time::Duration};

impl CopyArgs {
    pub(super) fn options(
        &self,
        direction: Direction,
        retention: Duration,
        new_session: bool,
        signals: ExecutionSignals,
    ) -> copy_cli::Options {
        copy_cli::Options {
            direction,
            source: self.source.clone(),
            destination: self.target.clone(),
            resume: self.resume.clone(),
            overwrite: self.overwrite,
            preserve_mode: self.preserve_mode,
            preserve_mtime: self.preserve_mtime,
            compress: self.compress,
            idle: Duration::from_secs(self.idle_seconds),
            keepalive: Duration::from_secs(self.keepalive_seconds),
            probe: Duration::from_secs(self.probe_seconds),
            retention: retention.as_secs(),
            new_session,
            signals,
        }
    }
}

pub(super) async fn receipts(
    context: &Context,
    forget: &Option<String>,
    revision: Option<u64>,
    acknowledge_retained_state: bool,
) -> Result<u8> {
    if let Some(namespace) = forget {
        if !acknowledge_retained_state {
            return Err(Error::Invalid("copy_forget_acknowledgement"));
        }
        copy_local_gc::forget(
            context,
            namespace.clone(),
            revision.ok_or(Error::Invalid("copy_forget_revision"))?,
        )
        .await?;
        let _ = writeln!(
            std::io::stderr().lock(),
            "marmish copy: index record forgotten; retained files were not removed and require manual inspection"
        );
    } else {
        println!(
            "{}",
            serde_json::to_string(&copy_local_gc::inspect(context).await?)
                .map_err(|_| Error::Invalid("report_encoding"))?
        );
    }
    Ok(0)
}
