//! Operations for composing a frontend from public, explicitly routed native steps.
//! Each context owns one invocation and all temporary execution state.
use super::{Args, FrontendCommand, handlers};
use crate::{
    Error, Result,
    daemon::{self, Config},
    daemon_launch::StartupReporter,
    ipc::Request,
    native_layout::ExecutableLayout,
    transport::RouteMode,
};
use std::{
    ffi::{OsStr, OsString},
    path::PathBuf,
    process::ExitCode,
};

pub struct Context {
    pub(super) raw: Vec<OsString>,
    daemon: bool,
    invocation: Invocation,
    failure: u8,
    copy: bool,
    helper_layout: bool,
    startup: Option<StartupReporter>,
    runtime: Option<tokio::runtime::Runtime>,
    outcome: Option<Result<u8>>,
}
#[derive(Default)]
struct Invocation {
    args: Option<Args>,
    layout: Option<ExecutableLayout>,
    mode: Option<RouteMode>,
    state: Option<PathBuf>,
    socket: Option<PathBuf>,
    config: Option<Config>,
    policy: Option<super::CommandConfig>,
    signals: Option<crate::stream_cli::ExecutionSignals>,
    request: Option<super::Action>,
}
impl Invocation {
    fn args(&self) -> Result<&Args> {
        self.args
            .as_ref()
            .ok_or(Error::Invalid("assembly_arguments"))
    }
    fn take(&mut self) -> Result<Args> {
        self.args.take().ok_or(Error::Invalid("assembly_arguments"))
    }
    fn layout(&self) -> Result<&ExecutableLayout> {
        self.layout
            .as_ref()
            .ok_or(Error::Invalid("assembly_layout"))
    }
    fn mode(&self) -> Result<RouteMode> {
        self.mode.ok_or(Error::Invalid("assembly_route_mode"))
    }
    fn state(&self) -> Result<PathBuf> {
        self.state.clone().ok_or(Error::Invalid("assembly_state"))
    }
}
type Step = std::result::Result<(), ExitCode>;
impl Context {
    fn new(daemon: bool) -> Self {
        Self {
            raw: std::env::args_os().collect(),
            daemon,
            invocation: Default::default(),
            failure: 1,
            copy: false,
            helper_layout: false,
            startup: None,
            runtime: None,
            outcome: None,
        }
    }
    fn reject(&self, error: Error) -> ExitCode {
        if let Some(reporter) = &self.startup {
            reporter.failed(&error)
        }
        super::print_error(&error);
        ExitCode::from(if self.runtime.is_some() && self.copy {
            crate::copy_cli::failure_exit(&error)
        } else {
            self.failure
        })
    }
    fn ready_arg(&self) -> std::result::Result<&Args, ExitCode> {
        self.invocation.args().map_err(|e| self.reject(e))
    }
    fn raw_mode(&self, name: &str) -> bool {
        self.raw.get(1).is_some_and(|arg| arg == OsStr::new(name))
    }
    fn prepare(&mut self, op: impl AsyncFnOnce(&mut Invocation) -> Result<()>) -> Step {
        let runtime = self
            .runtime
            .as_ref()
            .ok_or_else(|| self.reject(Error::Invalid("assembly_runtime")))?;
        if let Err(e) = runtime.block_on(op(&mut self.invocation)) {
            self.outcome = Some(Err(e));
            stop_runtime(self)?;
            return Err(finish(self));
        }
        Ok(())
    }
    fn execute(&mut self, op: impl AsyncFnOnce(&mut Invocation) -> Result<u8>) -> Step {
        let runtime = self
            .runtime
            .as_ref()
            .ok_or_else(|| self.reject(Error::Invalid("assembly_runtime")))?;
        self.outcome = Some(runtime.block_on(op(&mut self.invocation)));
        Ok(())
    }
}
pub fn create_client() -> Context {
    Context::new(false)
}
pub fn create_daemon() -> Context {
    Context::new(true)
}
pub fn initialize_limits(_: &mut Context) -> Step {
    marmish_engine::initialize_process_limits().map_err(|_| {
        eprintln!("marmish: process_limits");
        ExitCode::FAILURE
    })
}
pub fn is_copy_helper(c: &mut Context) -> bool {
    c.raw_mode(marmish_stream::copy_protocol::HELPER_ENTRYPOINT)
}
pub fn copy_helper(c: &mut Context) -> ExitCode {
    if !is_copy_helper(c) {
        return ExitCode::FAILURE;
    }
    super::copy_helper(&c.raw)
}
pub fn is_vault_helper(c: &mut Context) -> bool {
    c.raw_mode("_vault-helper")
}
pub fn is_vault_authorize(c: &mut Context) -> bool {
    c.raw_mode("_vault-authorize")
}
pub fn is_vault_verify(c: &mut Context) -> bool {
    c.raw_mode("_vault-verify-authorization")
}
pub fn validate_helper_layout(c: &mut Context) -> Step {
    crate::validate_executable_layout().map_err(|e| {
        eprintln!("marmish: {e}");
        ExitCode::from(255)
    })?;
    c.helper_layout = true;
    Ok(())
}
pub fn vault_helper(c: &mut Context) -> ExitCode {
    if !c.helper_layout || !is_vault_helper(c) {
        return ExitCode::from(255);
    }
    marmish_vault::helper::run()
}
pub fn vault_authorize(c: &mut Context) -> ExitCode {
    if !c.helper_layout || !is_vault_authorize(c) {
        return ExitCode::from(255);
    }
    marmish_vault::helper::run_authorization(marmish_vault::helper::AuthorizationMode::Interactive)
}
pub fn vault_verify(c: &mut Context) -> ExitCode {
    if !c.helper_layout || !is_vault_verify(c) {
        return ExitCode::from(255);
    }
    marmish_vault::helper::run_authorization(marmish_vault::helper::AuthorizationMode::Verify)
}
pub fn parse_public_arguments(c: &mut Context) -> Step {
    c.invocation.args = Some(super::parse_public(&c.raw).map_err(|e| {
        let code = super::usage_exit_code(&e);
        let _ = e.print();
        if code != 0 {
            eprintln!("marmish: invalid_arguments")
        }
        ExitCode::from(code)
    })?);
    Ok(())
}
pub fn configure_failure_status(c: &mut Context) -> Step {
    let a = c.ready_arg()?;
    let copy = matches!(
        a.command,
        Some(FrontendCommand::Put(_) | FrontendCommand::Get(_))
    );
    c.failure = if super::command_action(a) || super::stream_action(a) {
        255
    } else {
        1
    };
    c.copy = copy;
    Ok(())
}
pub fn validate_daemon_options(c: &mut Context) -> Step {
    super::validate_daemon_options(c.ready_arg()?, c.daemon).map_err(|e| c.reject(e))
}
pub fn install_reporter(c: &mut Context) -> Step {
    let a = c.ready_arg()?;
    let startup = StartupReporter::take_from_env(a.foreground && super::is_daemon(a, c.daemon))
        .map_err(|e| c.reject(e))?;
    c.invocation.args.as_mut().unwrap().startup = startup.clone();
    c.startup = startup;
    Ok(())
}
pub fn resolve_layout(c: &mut Context) -> Step {
    c.invocation.layout = Some(
        std::env::current_exe()
            .map_err(Error::from)
            .and_then(|p| crate::native_layout::resolve(&p))
            .map_err(|e| c.reject(e))?,
    );
    Ok(())
}
pub fn needs_detach(c: &mut Context) -> bool {
    c.invocation
        .args
        .as_ref()
        .is_some_and(|a| super::is_daemon(a, c.daemon) && !a.foreground)
}
pub fn detach(c: &mut Context) -> ExitCode {
    let result = (|| {
        let a = c.invocation.args()?;
        let state = super::state_dir(a.state_dir.clone())?;
        crate::daemon_launch::launch(&std::env::current_exe()?, &c.raw[1..], &state, &a.identity)
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            super::print_error(&e);
            ExitCode::from(c.failure)
        }
    }
}
pub fn wants_debug(c: &mut Context) -> bool {
    c.invocation.args.as_ref().is_some_and(|a| a.debug)
}
pub fn enable_debug(_: &mut Context) -> Step {
    crate::diagnostics::enable();
    Ok(())
}
pub fn start_runtime(c: &mut Context) -> Step {
    c.runtime = Some(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|_| c.reject(Error::Invalid("runtime_startup")))?,
    );
    Ok(())
}
pub fn normalize_daemon(c: &mut Context) -> Step {
    c.ready_arg()?;
    let a = c.invocation.args.as_mut().unwrap();
    if c.daemon && a.command.is_none() {
        a.command = Some(FrontendCommand::Daemon)
    }
    Ok(())
}
pub fn validate_server_limits(c: &mut Context) -> Step {
    handlers::validate_server_limits(c.ready_arg()?).map_err(|e| c.reject(e))
}
pub fn validate_new_session(c: &mut Context) -> Step {
    handlers::validate_new_session(c.ready_arg()?).map_err(|e| c.reject(e))
}
pub fn parse_route_mode(c: &mut Context) -> Step {
    c.invocation.mode = Some(
        c.ready_arg()?
            .tor
            .as_deref()
            .unwrap_or("auto")
            .parse()
            .map_err(|e| c.reject(e))?,
    );
    Ok(())
}
pub fn resolve_state(c: &mut Context) -> Step {
    c.invocation.state =
        Some(super::state_dir(c.ready_arg()?.state_dir.clone()).map_err(|e| c.reject(e))?);
    Ok(())
}
pub fn is_daemon_binary(c: &mut Context) -> bool {
    c.daemon
}
pub fn deny_daemon(c: &mut Context) -> ExitCode {
    c.reject(Error::Invalid("daemon_operation"))
}
pub fn reject_client(c: &mut Context) -> ExitCode {
    c.reject(Error::Invalid("client_operation"))
}
pub fn resolve_socket(c: &mut Context) -> Step {
    let a = c.ready_arg()?;
    let path = match a.socket.clone() {
        Some(p) => p,
        None => {
            super::socket_path_for(&c.invocation.state().map_err(|e| c.reject(e))?, &a.identity)
                .map_err(|e| c.reject(e))?
        }
    };
    c.invocation.socket = Some(path);
    Ok(())
}
pub fn configure_daemon(c: &mut Context) -> Step {
    let i = &mut c.invocation;
    let result = (|| {
        let mode = i.mode()?;
        let state = i.state()?;
        let layout = i.layout.as_ref().ok_or(Error::Invalid("assembly_layout"))?;
        let args = i
            .args
            .as_mut()
            .ok_or(Error::Invalid("assembly_arguments"))?;
        handlers::daemon_config(args, state, layout, mode)
    })();
    c.invocation.config = Some(result.map_err(|e| c.reject(e))?);
    Ok(())
}
pub fn stop_runtime(c: &mut Context) -> Step {
    let rt = c
        .runtime
        .take()
        .ok_or_else(|| c.reject(Error::Invalid("assembly_runtime")))?;
    if matches!(
        c.outcome,
        Some(Err(Error::Invalid("stream_interrupted_before_open")))
    ) {
        rt.shutdown_background()
    } else {
        drop(rt)
    }
    Ok(())
}
pub fn finish(c: &mut Context) -> ExitCode {
    match c
        .outcome
        .take()
        .unwrap_or(Err(Error::Invalid("assembly_outcome")))
    {
        Ok(code) => {
            if let Some(r) = &c.startup {
                r.failed(&Error::Invalid("daemon_stopped_before_ready"))
            }
            ExitCode::from(code)
        }
        Err(error) => {
            if let Some(r) = &c.startup {
                r.failed(&error)
            }
            super::print_error(&error);
            ExitCode::from(if c.copy {
                crate::copy_cli::failure_exit(&error)
            } else {
                c.failure
            })
        }
    }
}

mod commands;
pub use commands::*;

#[cfg(test)]
mod stream_dispatch_tests {
    use super::*;
    use crate::cli::stream_control::tests::{Fixture, parity_argv, readiness};
    use std::time::Duration;

    #[tokio::test]
    async fn assembly_stream_cancel_uses_readiness_then_resolves_target_before_id() {
        let fixture = Fixture::new();
        let argv = parity_argv(fixture.root.path(), &fixture.context.socket);
        let assembled = tokio::task::spawn_blocking(move || {
            let mut context = create_client();
            context.raw = argv;
            parse_public_arguments(&mut context).unwrap();
            configure_failure_status(&mut context).unwrap();
            assert!(is_stream_cancel(&mut context));
            resolve_state(&mut context).unwrap();
            start_runtime(&mut context).unwrap();
            validate_identity(&mut context).unwrap();
            register_stream_signals(&mut context).unwrap();
            load_policy(&mut context).unwrap();
            connect_stream_socket(&mut context).unwrap();
            execute_stream_cancel(&mut context).unwrap();
            assert!(matches!(
                context.outcome,
                Some(Err(Error::Invalid("unknown_alias")))
            ));
            stop_runtime(&mut context).unwrap();
            assert_eq!(finish(&mut context), ExitCode::from(255));
        });
        let (result, ()) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(assembled, readiness(&fixture.listener))
        })
        .await
        .unwrap();
        result.unwrap();
        fixture.no_more_requests().await;
    }
}
