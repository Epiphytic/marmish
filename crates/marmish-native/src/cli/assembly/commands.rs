//! Each selected handler accepts only its own parsed command and role.
use super::*;
use FrontendCommand as Cmd;

macro_rules! route {
    ($predicate:ident, $action:ident, $role:ident, $matches:expr, $operation:expr) => {
        pub fn $predicate(c:&mut Context)->bool {
            c.invocation.args.as_ref().is_some_and($matches)
        }
        pub fn $action(c:&mut Context)->Step{
            if !$predicate(c){return Err(c.reject(Error::Invalid("assembly_command")))}
            route!(@role c,$role);
            c.execute($operation)
        }
    };
    (@role $c:ident, either) => {};
    (@role $c:ident, client) => {if $c.daemon {return Err($c.reject(Error::Invalid("daemon_operation")))}};
}

pub fn is_keychain_authorize(c: &mut Context) -> bool {
    matches!(
        c.invocation.args.as_ref().and_then(|a| a.command.as_ref()),
        Some(Cmd::KeychainAuthorize)
    )
}
pub fn execute_keychain_authorize(c: &mut Context) -> Step {
    if !is_keychain_authorize(c) || c.daemon || c.ready_arg()?.authorize_disallowed {
        return Err(c.reject(Error::Invalid("keychain_authorize_arguments")));
    }
    c.execute(async |i| {
        super::super::keychain_authorize(i.args()?, i.layout()?, std::time::Instant::now()).await
    })
}

route!(
    is_release_info,
    execute_release_info,
    either,
    |a| matches!(a.command, Some(Cmd::ReleaseInfo)),
    async |_| handlers::release_info()
);
route!(
    is_install,
    execute_install,
    either,
    |a| matches!(a.command, Some(Cmd::Install { .. })),
    async |i| handlers::install(i.args()?)
);
route!(
    is_install_status,
    execute_install_status,
    either,
    |a| matches!(a.command, Some(Cmd::InstallStatus { .. })),
    async |i| handlers::install(i.args()?)
);
route!(
    is_uninstall,
    execute_uninstall,
    either,
    |a| matches!(a.command, Some(Cmd::Uninstall { .. })),
    async |i| handlers::install(i.args()?)
);
route!(
    is_command_check,
    execute_command_check,
    either,
    |a| matches!(a.command, Some(Cmd::ValidateExecution)),
    async |i| handlers::command_check(i.take()?, i.mode()?).await
);
route!(
    is_foundation_check,
    execute_foundation_check,
    either,
    |a| matches!(a.command, Some(Cmd::FoundationCheck)),
    async |i| handlers::foundation_check(i.take()?, i.mode()?).await
);
route!(
    is_profile,
    execute_profile,
    client,
    |a| matches!(a.command, Some(Cmd::Profile { .. })),
    async |i| handlers::profile(i.take()?, i.state()?, i.layout()?, false).await
);
pub fn is_setup(c: &mut Context) -> bool {
    c.invocation
        .args
        .as_ref()
        .is_some_and(|a| matches!(a.command, Some(Cmd::Setup { .. })))
}
pub fn execute_setup(c: &mut Context) -> Step {
    if !is_setup(c) {
        return Err(c.reject(Error::Invalid("assembly_command")));
    }
    let daemon = c.daemon;
    c.execute(async move |i| handlers::setup(i.take()?, i.state()?, i.layout()?, daemon).await)
}
route!(
    is_init,
    execute_init,
    either,
    |a| matches!(a.command, Some(Cmd::Init)),
    async |i| handlers::initialize(i.config.take().ok_or(Error::Invalid("assembly_config"))?).await
);
route!(
    is_daemon,
    execute_daemon,
    either,
    |a| matches!(a.command, Some(Cmd::Daemon)),
    async |i| {
        daemon::run_with_startup(
            i.config.take().ok_or(Error::Invalid("assembly_config"))?,
            i.take()?.startup,
        )
        .await?;
        Ok(0)
    }
);

pub fn is_stream_family(c: &mut Context) -> bool {
    c.invocation
        .args
        .as_ref()
        .is_some_and(super::super::stream_action)
}
pub fn is_command_family(c: &mut Context) -> bool {
    c.invocation
        .args
        .as_ref()
        .is_some_and(super::super::command_action)
}
pub fn validate_identity(c: &mut Context) -> Step {
    crate::identity::validate_name(&c.ready_arg()?.identity).map_err(|e| c.reject(e))
}
pub fn register_stream_signals(c: &mut Context) -> Step {
    c.prepare(async |i| {
        i.signals = super::super::stream_signals(i.args()?)?;
        Ok(())
    })
}
pub fn load_policy(c: &mut Context) -> Step {
    let a = c.ready_arg()?;
    let file = c
        .invocation
        .state()
        .map_err(|e| c.reject(e))?
        .join(&a.identity);
    c.invocation.policy = Some(super::super::CommandConfig::load(&file).map_err(|e| c.reject(e))?);
    Ok(())
}
pub fn connect_stream_socket(c: &mut Context) -> Step {
    c.prepare(async |i| {
        let args = i
            .args
            .as_ref()
            .ok_or(Error::Invalid("assembly_arguments"))?;
        let state = i.state()?;
        let policy = i.policy.as_ref().ok_or(Error::Invalid("assembly_policy"))?;
        i.socket = Some(
            super::super::stream_preparation(
                &mut i.signals,
                super::super::command_socket(args, &state, policy),
            )
            .await?,
        );
        Ok(())
    })
}
pub fn connect_command_socket(c: &mut Context) -> Step {
    c.prepare(async |i| {
        let policy = i.policy.as_ref().ok_or(Error::Invalid("assembly_policy"))?;
        i.socket = Some(super::super::command_socket(i.args()?, &i.state()?, policy).await?);
        Ok(())
    })
}
pub fn submit_command_request(c: &mut Context) -> Step {
    if c.daemon {
        return Err(c.reject(Error::Invalid("daemon_operation")));
    }
    c.execute(async |i| {
        let profile = i.args()?.identity.clone();
        let socket = i.socket.take().ok_or(Error::Invalid("assembly_socket"))?;
        let action = i.request.take().ok_or(Error::Invalid("assembly_request"))?;
        crate::command_cli::run(crate::command_cli::Context { socket, profile }, action).await
    })
}
async fn stream(i: &mut Invocation) -> Result<u8> {
    let socket = i.socket.take().ok_or(Error::Invalid("assembly_socket"))?;
    let signals = i.signals.take();
    let policy = i.policy.as_ref().ok_or(Error::Invalid("assembly_policy"))?;
    let a = i.args()?;
    let profile = a.identity.clone();
    super::super::dispatch_stream(
        a,
        policy,
        crate::command_cli::Context { socket, profile },
        signals,
    )
    .await
}
macro_rules! finite_route {
    ($predicate:ident,$prepare:ident,$matches:expr) => {
        pub fn $predicate(c: &mut Context) -> bool {
            c.invocation.args.as_ref().is_some_and($matches)
        }
        pub fn $prepare(c: &mut Context) -> Step {
            if !$predicate(c) || c.daemon {
                return Err(c.reject(Error::Invalid("assembly_command")));
            }
            c.prepare(async |i| {
                let policy = i.policy.as_ref().ok_or(Error::Invalid("assembly_policy"))?;
                i.request = Some(super::super::command_request(i.args()?, policy).await?);
                Ok(())
            })
        }
    };
}
route!(
    is_put,
    execute_put,
    client,
    |a| matches!(a.command, Some(Cmd::Put(_))),
    stream
);
route!(
    is_get,
    execute_get,
    client,
    |a| matches!(a.command, Some(Cmd::Get(_))),
    stream
);
route!(
    is_copy_receipts,
    execute_copy_receipts,
    client,
    |a| matches!(a.command, Some(Cmd::CopyReceipts { .. })),
    stream
);
route!(
    is_rsh,
    execute_rsh,
    client,
    |a| matches!(a.command, Some(Cmd::Rsh)),
    stream
);
route!(
    is_stream,
    execute_stream,
    client,
    |a| matches!(a.command, Some(Cmd::Stream { .. })),
    stream
);
route!(
    is_streams,
    execute_streams,
    client,
    |a| matches!(a.command, Some(Cmd::Streams { .. })),
    stream
);
route!(
    is_stream_cancel,
    execute_stream_cancel,
    client,
    |a| matches!(&a.command,Some(Cmd::Cancel(select)) if select.stream.is_some()),
    stream
);
route!(
    is_stream_reconcile,
    execute_stream_reconcile,
    client,
    |a| matches!(a.command, Some(Cmd::StreamReconcile { .. })),
    stream
);
finite_route!(is_remote, prepare_remote, |a| matches!(
    a.command,
    Some(Cmd::Remote(_))
) || a.command.is_none()
    && a.user.is_some());
finite_route!(is_commands, prepare_commands, |a| matches!(
    a.command,
    Some(Cmd::Commands { .. })
));
finite_route!(is_command_status, prepare_command_status, |a| matches!(
    a.command,
    Some(Cmd::CommandStatus(_))
));
finite_route!(
    is_cancel,
    prepare_cancel,
    |a| matches!(&a.command,Some(Cmd::Cancel(select)) if select.stream.is_none())
);
finite_route!(is_wait, prepare_wait, |a| matches!(
    a.command,
    Some(Cmd::Wait(_))
));
finite_route!(is_output, prepare_output, |a| matches!(
    a.command,
    Some(Cmd::Output(_))
));

macro_rules! ipc_route {
    ($is:ident,$run:ident,Cmd::$variant:ident $( { $( $field:ident ),* } )?,$request:expr) => {
        route!(
            $is,
            $run,
            client,
            |a| matches!(a.command, Some(Cmd::$variant { .. })),
            async |i| {
                let Some(Cmd::$variant $( { $( $field ),* } )?) = i.take()?.command else {
                    return Err(Error::Invalid("client_operation"));
                };
                handlers::ipc_request(
                    i.socket
                        .as_deref()
                        .ok_or(Error::Invalid("assembly_socket"))?,
                    $request,
                )
                .await
            }
        );
    };
}
ipc_route!(is_status, execute_status, Cmd::Status, Request::Status {});
ipc_route!(
    is_command_evidence,
    execute_command_evidence,
    Cmd::CommandEvidence { after, limit },
    Request::CommandEvidence { after, limit }
);
ipc_route!(
    is_command_cleanup_status,
    execute_command_cleanup_status,
    Cmd::CommandCleanupStatus,
    Request::CommandCleanupStatus {}
);
ipc_route!(
    is_command_local_cancel,
    execute_command_local_cancel,
    Cmd::CommandLocalCancel { cursor },
    Request::CommandLocalCancel { cursor }
);
ipc_route!(
    is_command_prepare_cleanup,
    execute_command_prepare_cleanup,
    Cmd::CommandPrepareCleanup,
    Request::CommandPrepareCleanup {}
);
ipc_route!(
    is_open_conversation,
    execute_open_conversation,
    Cmd::OpenConversation { peer },
    Request::OpenConversation { peer }
);
ipc_route!(
    is_send,
    execute_send,
    Cmd::Send { session, id, data },
    Request::Send { session, id, data }
);
ipc_route!(
    is_received,
    execute_received,
    Cmd::Received { after, limit },
    Request::Received { after, limit }
);
