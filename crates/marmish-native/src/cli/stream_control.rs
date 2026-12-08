use super::{Args, FrontendCommand, resolve_target, target_filter};
use crate::{Error, Result, command_cli::Context, command_config::CommandConfig};

pub(super) async fn dispatch(
    args: &Args,
    config: &CommandConfig,
    context: &Context,
    command: Option<&FrontendCommand>,
) -> Result<u8> {
    match command {
        Some(FrontendCommand::Streams { destination }) => {
            let remote = target_filter(config, args, destination.as_deref()).await?;
            crate::stream_cli::list(context, remote).await
        }
        Some(FrontendCommand::Cancel(select)) => {
            let (remote, relays) = if select.destination.is_some() || args.user.is_some() {
                let target = resolve_target(config, args, select.destination.as_deref()).await?;
                (Some(target.remote), target.relays)
            } else {
                target_filter(config, args, None).await?;
                (
                    None,
                    config
                        .relay_policy()
                        .urls()
                        .iter()
                        .map(ToString::to_string)
                        .collect(),
                )
            };
            crate::stream_cli::cancel_selected(
                context,
                select
                    .stream
                    .as_deref()
                    .ok_or(Error::Invalid("stream_id"))?,
                remote,
                select.local,
                relays,
            )
            .await
        }
        Some(FrontendCommand::StreamReconcile {
            stream,
            acknowledge_possible_live,
        }) => crate::stream_cli::reconcile(context, stream, *acknowledge_possible_live).await,
        _ => Err(Error::Invalid("stream_operation")),
    }
}

#[cfg(test)]
pub(super) mod tests;
