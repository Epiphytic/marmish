//! Stream retention and copy cleanup on the leased MDK identity actor.
use super::{MdkOwner, Result, invalid, now};

impl MdkOwner {
    pub(super) fn reclaim_stream_state(&mut self) -> Result<()> {
        if let Some(done) = self
            .commands
            .as_mut()
            .and_then(|s| s.engine_mut())
            .and_then(|e| e.take_copy_gc())
        {
            self.journal
                .copy_gc_complete(&done.key, done.revision, done.cleaned)?;
        }

        let mut expired = std::collections::BTreeSet::new();
        if !self.streams.stopping
            && self
                .streams
                .last_maintenance
                .is_none_or(|last| last.elapsed() >= std::time::Duration::from_secs(30))
        {
            self.journal.stream_maintain(now()?)?;
            if self
                .commands
                .as_ref()
                .is_some_and(|s| s.engine_present_readonly())
                && let Some((key, attempt)) = self.journal.copy_gc_candidate(now()?)?
            {
                let service = self.commands.as_mut().ok_or(invalid())?;
                let request = crate::command_engine::CopyGcRequest {
                    key: key.clone(),
                    revision: attempt.revision,
                    launch: attempt.launch,
                    stream: attempt.binding.stream,
                    cwd: service.copy_cwd().to_owned(),
                    timestamp: i64::try_from(now()?).map_err(|_| invalid())?,
                };
                if service
                    .engine_mut()
                    .ok_or(invalid())?
                    .try_copy_gc(request)
                    .is_err()
                {
                    self.journal
                        .copy_gc_complete(&key, attempt.revision, false)?;
                }
            }

            // Only live handles can retain expired output. Keep this lookup
            // bounded by the live limit rather than decoding the full ledger.
            for k in self.streams.live.keys() {
                if self
                    .journal
                    .stream_get(k)?
                    .is_some_and(|r| r.payload_expired && !r.active)
                {
                    expired.insert(k.clone());
                }
            }
            self.streams.last_maintenance = Some(std::time::Instant::now());
        }
        self.streams.live.retain(|k, live| {
            if expired.contains(k) && live.runner.as_ref().is_some_and(|r| r.finished()) {
                return false;
            }
            live.preparing
                || live.runner.as_ref().is_some_and(|runner| {
                    let snapshot = runner.snapshot();
                    !runner.finished() || snapshot.stdout.is_some() || snapshot.stderr.is_some()
                })
        });
        Ok(())
    }
}
