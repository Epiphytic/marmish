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
fn uninstall_paths(prefix: Option<&Path>, bin_dir: Option<&Path>) -> Result<(PathBuf, PathBuf)> {
    if let (Some(prefix), Some(bin_dir)) = (prefix, bin_dir) {
        return Ok((prefix.to_owned(), bin_dir.to_owned()));
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or(Error::Invalid("unsafe_install_path"))?;
    Ok((
        prefix.map_or_else(|| home.join(".local/share/marmish-native"), Path::to_owned),
        bin_dir.map_or_else(|| home.join(".local/bin"), Path::to_owned),
    ))
}

pub(super) fn install(args: &Args) -> Result<u8> {
    use crate::native_install::VariantPolicy;
    let mut remove_profile = None;
    let action = match &args.command {
        Some(FrontendCommand::Install {
            source_dir,
            manifest,
            manifest_sha256,
            variant_policy,
            expected_selector,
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
                    variant_policy: match (variant_policy.as_deref(), expected_selector) {
                        (None, None) => VariantPolicy::Explicit,
                        (Some("preserve"), None) => VariantPolicy::Preserve,
                        (Some("compatibility"), selector) => VariantPolicy::Compatibility {
                            expected_selector: selector.clone(),
                        },
                        _ => return Err(Error::Invalid("install_arguments")),
                    },
                }
            };
            Some((action, prefix.clone(), bin_dir.clone()))
        }
        Some(FrontendCommand::InstallStatus { prefix, bin_dir }) => Some((
            crate::native_install::InstallAction::Status,
            prefix.clone(),
            bin_dir.clone(),
        )),
        Some(FrontendCommand::Uninstall { prefix, bin_dir, yes }) => {
            let confirm = !yes && (prefix.is_none() || bin_dir.is_none());
            let (prefix, bin_dir) = uninstall_paths(prefix.as_deref(), bin_dir.as_deref())?;
            if confirm {
                let mut tty = crate::native_setup::Tty::open().inspect_err(|_| {
                    eprintln!("Marmish needs a foreground terminal to confirm uninstall. Use marmish uninstall --yes for binary-only removal with the same path options.");
                })?;
                if !tty.confirm(&format!(
                    "Uninstall Marmish from {prefix:?} and remove its launchers from {bin_dir:?}? [y/N]: "
                ))? {
                    println!("Uninstall cancelled.");
                    return Ok(0);
                }
                crate::identity::validate_name(&args.identity)?;
                let base = super::state_dir(args.state_dir.clone())?;
                let profile = base.join(&args.identity);
                if tty.confirm(&format!(
                    "Erase the keys, configuration and local history for {profile:?}? [y/N]: "
                ))? {
                    remove_profile = Some(base);
                }
            }
            Some((crate::native_install::InstallAction::Uninstall, prefix, bin_dir))
        }
        _ => None,
    }
    .ok_or(Error::Invalid("install_arguments"))?;
    let options = crate::native_install::InstallOptions {
        action: action.0,
        prefix: action.1,
        bin_dir: action.2,
        state_dir: args.state_dir.clone(),
        debug: args.debug,
    };
    let mut erased = false;
    let report = if let Some(base) = remove_profile {
        crate::native_install::run_with_purge(
            options,
            Some(|| {
                let result = (|| {
                    let layout = crate::native_layout::resolve(&std::env::current_exe()?)?;
                    tokio::task::block_in_place(|| {
                        crate::identity::remove_profile(&base, &args.identity, &layout.helper)
                    })
                })();
                match &result {
                    Ok(Some(_)) => {
                        erased = true;
                        eprintln!("Local profile keys and configuration erased.");
                    }
                    Ok(None) => eprintln!("There was no local profile to erase."),
                    Err(_) => eprintln!(
                        "Profile removal did not finish. Re-run the same interactive uninstall command and confirm both prompts to retry."
                    ),
                }
                result
            }),
        )
    } else {
        crate::native_install::run(options)
    }
    .inspect_err(|error| {
        if erased {
            eprintln!("Retry binary removal with marmish uninstall --yes and the same path options.");
        }
        if matches!(error, Error::Invalid("install_variant_changed")) {
            eprintln!("The active Marmish installation changed. Retry the installer or select the Linux variant with --static or --dynamic.");
        }
    })?;
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|_| Error::Invalid("report_encoding"))?
    );
    if report.generation > 1
        && matches!(
            report.operation,
            crate::native_install::Operation::Install | crate::native_install::Operation::Select
        )
    {
        eprintln!(
            "If you stopped an embedded-keyring profile for this update, unlock it again with marmishd --foreground."
        );
    }
    Ok(0)
}
pub(super) async fn setup(
    args: Args,
    state: PathBuf,
    layout: &crate::native_layout::ExecutableLayout,
) -> Result<u8> {
    let Some(FrontendCommand::Setup {
        interactive,
        role,
        grant,
        revoke,
        trust,
        untrust,
        update,
        no_grants,
    }) = &args.command
    else {
        return Err(Error::Invalid("setup_role"));
    };
    use crate::native_setup::{SetupOptions, SetupRole};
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
