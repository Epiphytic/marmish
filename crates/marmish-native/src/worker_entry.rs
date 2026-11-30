//! Native capabilities used to assemble the installed worker's process lifecycle.
use std::{ffi::OsString, process::ExitCode};

#[derive(Default)]
pub struct Context {
    arguments: Vec<OsString>,
}

pub fn new_worker() -> Context {
    Context::default()
}
pub fn install_panic_diagnostic(_: &mut Context) -> Result<(), ExitCode> {
    std::panic::set_hook(Box::new(|_| eprintln!("marmish worker failed")));
    Ok(())
}
pub fn initialize_limits(_: &mut Context) -> Result<(), ExitCode> {
    marmish_engine::initialize_process_limits().map_err(|_| {
        eprintln!("marmish worker: process_limits");
        ExitCode::FAILURE
    })
}
pub fn disable_core_dumps(_: &mut Context) -> Result<(), ExitCode> {
    let limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: setrlimit reads the initialized limit before returning.
    if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &limit) } == 0 {
        Ok(())
    } else {
        Err(ExitCode::FAILURE)
    }
}
pub fn validate_layout(_: &mut Context) -> Result<(), ExitCode> {
    crate::validate_executable_layout().map_err(|_| {
        eprintln!("marmish: worker_installation");
        ExitCode::FAILURE
    })
}
pub fn read_arguments(ctx: &mut Context) -> Result<(), ExitCode> {
    ctx.arguments = std::env::args_os().skip(1).collect();
    Ok(())
}
pub fn requests_metadata(ctx: &mut Context) -> bool {
    ctx.arguments == [std::ffi::OsStr::new("release-info")]
}
pub fn print_release_info(_: &mut Context) -> ExitCode {
    match crate::release_info() {
        Ok(info) => {
            println!("{info}");
            ExitCode::SUCCESS
        }
        Err(_) => ExitCode::FAILURE,
    }
}
pub fn handoff(ctx: &mut Context) -> ExitCode {
    marmish_engine::worker_main(std::mem::take(&mut ctx.arguments))
}
