//! Shared native handlers used by the native frontend and the assembly binding.
use super::*;
use std::path::Path;

pub(super) fn validate_server_limits(args: &Args) -> Result<()> {
    if (args.max_commands.is_some() || args.max_uptime.is_some())
        && !matches!(args.command, Some(FrontendCommand::Daemon))
    {
        return Err(Error::Invalid("server_limit_operation"));
    }
    Ok(())
}

pub(super) fn validate_new_session(args: &Args) -> Result<()> {
    if args.new_session
        && !matches!(
            args.command,
            Some(
                FrontendCommand::Remote(_)
                    | FrontendCommand::Stream { .. }
                    | FrontendCommand::Put(_)
                    | FrontendCommand::Get(_)
            )
        )
    {
        return Err(Error::Invalid("new_session_operation"));
    }
    Ok(())
}
pub(super) fn release_info() -> Result<u8> {
    println!(
        "{}",
        serde_json::to_string(&crate::native_manifest::compiled_release_metadata())
            .map_err(|_| Error::Invalid("report_encoding"))?
    );
    Ok(0)
}
pub(super) fn install(args: &Args) -> Result<u8> {
    let action = match &args.command {
        Some(FrontendCommand::Install {
            source_dir,
            manifest,
            manifest_sha256,
            select,
            prefix,
            bin_dir,
        }) => {
            let action = if let Some(version) = select {
                crate::native_install::InstallAction::Select {
                    version: version.clone(),
                }
            } else {
                crate::native_install::InstallAction::Install {
                    source_dir: source_dir
                        .clone()
                        .ok_or(Error::Invalid("install_arguments"))?,
                    manifest: manifest
                        .clone()
                        .ok_or(Error::Invalid("install_arguments"))?,
                    manifest_sha256: crate::native_manifest::hex32(
                        manifest_sha256
                            .as_deref()
                            .ok_or(Error::Invalid("install_arguments"))?,
                    )?,
                }
            };
            Some((action, prefix.clone(), bin_dir.clone()))
        }
        Some(FrontendCommand::InstallStatus { prefix, bin_dir }) => Some((
            crate::native_install::InstallAction::Status,
            prefix.clone(),
            bin_dir.clone(),
        )),
        Some(FrontendCommand::Uninstall { prefix, bin_dir }) => Some((
            crate::native_install::InstallAction::Uninstall,
            prefix.clone(),
            bin_dir.clone(),
        )),
        _ => None,
    }
    .ok_or(Error::Invalid("install_arguments"))?;
    let report = crate::native_install::run(crate::native_install::InstallOptions {
        action: action.0,
        prefix: action.1,
        bin_dir: action.2,
        state_dir: args.state_dir.clone(),
        debug: args.debug,
    })?;
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|_| Error::Invalid("report_encoding"))?
    );
    Ok(0)
}
pub(super) async fn setup(
    args: Args,
    state: PathBuf,
    layout: &crate::native_layout::ExecutableLayout,
    daemon_binary: bool,
) -> Result<u8> {
    let Some(FrontendCommand::Setup {
        interactive,
        role,
        grant,
        grant_identifier,
        confirm_npub,
        revoke,
        trust,
        untrust,
        update,
        no_grants,
    }) = &args.command
    else {
        return Err(Error::Invalid("setup_role"));
    };
    use crate::native_setup::{IdentifierGrant, SetupOptions, SetupRole};
    if grant_identifier.is_some() && (daemon_binary || !args.srv.is_empty()) {
        return Err(Error::Invalid("profile_operation"));
    }
    let identifier = grant_identifier
        .as_deref()
        .map(|id| {
            Ok::<_, Error>(IdentifierGrant {
                id: id.parse()?,
                expected: confirm_npub.clone(),
            })
        })
        .transpose()?;
    let role = match role.as_deref() {
        Some("client" | "c") => Some(SetupRole::Client),
        Some("server" | "s") => Some(SetupRole::Server),
        Some("both" | "b") => Some(SetupRole::Both),
        None => None,
        _ => return Err(Error::Invalid("setup_role")),
    };
    let report = crate::native_setup::run(SetupOptions {
        state_dir: state,
        identity: args.identity,
        backend: args.key_storage.into(),
        helper: layout.helper.clone(),
        interactive: *interactive,
        role,
        relays: (!args.relay.is_empty()).then_some(args.relay),
        tor: args.tor,
        grants: grant.clone(),
        identifier,
        revoke: revoke.clone(),
        trust: trust.clone(),
        untrust: untrust.clone(),
        update: *update,
        no_grants: *no_grants,
        debug: args.debug,
    })
    .await?;
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|_| Error::Invalid("report_encoding"))?
    );
    Ok(0)
}
pub(super) async fn profile(
    args: Args,
    state: PathBuf,
    layout: &crate::native_layout::ExecutableLayout,
    daemon_binary: bool,
) -> Result<u8> {
    if daemon_binary || !args.srv.is_empty() {
        return Err(Error::Invalid("profile_operation"));
    }
    let Some(FrontendCommand::Profile {
        action:
            ProfileCommand::Publish {
                nip05,
                email,
                confirm_public,
            },
    }) = &args.command
    else {
        return Err(Error::Invalid("profile_operation"));
    };
    let report = crate::profile_onboarding::publish(crate::profile_onboarding::PublishOptions {
        state_dir: state,
        identity: args.identity,
        backend: args.key_storage.into(),
        helper: layout.helper.clone(),
        relays: args.relay,
        tor: args.tor,
        nip05: nip05.parse()?,
        email: email.clone(),
        confirm_public: *confirm_public,
    })
    .await?;
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|_| Error::Invalid("report_encoding"))?
    );
    Ok(if report.acknowledged == report.queried {
        0
    } else {
        1
    })
}

pub(super) fn daemon_config(
    args: &mut Args,
    state: PathBuf,
    layout: &crate::native_layout::ExecutableLayout,
    mode: RouteMode,
) -> Result<Config> {
    let relay_policy = if args.relay.is_empty() {
        CommandConfig::load(&state.join(&args.identity))?
            .relay_policy()
            .clone()
    } else {
        RelayPolicy::parse(&args.relay, mode, TransportLimits::default())?
    };
    Ok(Config {
        max_commands: args
            .max_commands
            .as_deref()
            .map(crate::command_limits::parse_max_commands)
            .transpose()?,
        max_uptime: args
            .max_uptime
            .as_deref()
            .map(crate::command_limits::parse_max_uptime)
            .transpose()?,
        state_dir: state,
        identity: std::mem::take(&mut args.identity),
        backend: args.key_storage.into(),
        helper: layout.helper.clone(),
        relay_policy,
        allowed_peers: std::mem::take(&mut args.allow_peer),
        retention: std::time::Duration::from_secs(args.retention_seconds),
    })
}
pub(super) async fn initialize(config: Config) -> Result<u8> {
    let (profile, owner) = daemon::open(config).await?;
    let snapshot = owner.status();
    let stopped = daemon::stop_silent(profile, owner).await;
    let snapshot = snapshot?;
    stopped?;
    println!(
        "{}",
        serde_json::to_string(&snapshot).map_err(|_| Error::Invalid("status_encoding"))?
    );
    Ok(0)
}
pub(super) async fn ipc_request(socket: &Path, request: Request) -> Result<u8> {
    let response = ipc::request(socket, &request).await?;
    println!(
        "{}",
        serde_json::to_string(&response).map_err(|_| Error::Invalid("response_encoding"))?
    );
    Ok(if response.ok { 0 } else { 1 })
}
pub(super) async fn command_check(args: Args, mode: RouteMode) -> Result<u8> {
    let report = crate::mdk_adapter::command_check::run(args.relay, mode).await?;
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|_| Error::Invalid("report_encoding"))?
    );
    Ok(if report["ok"].as_bool() == Some(true) {
        0
    } else {
        1
    })
}
pub(super) async fn foundation_check(args: Args, mode: RouteMode) -> Result<u8> {
    let report = foundation_check::run(args.relay, mode).await?;
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|_| Error::Invalid("report_encoding"))?
    );
    Ok(if report["ok"].as_bool() == Some(true) {
        0
    } else {
        1
    })
}
