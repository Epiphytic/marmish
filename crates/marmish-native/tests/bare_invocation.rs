#![cfg(unix)]

use std::process::Command;

#[test]
fn bare_client_displays_help_without_access_to_local_state() {
    let home = tempfile::NamedTempFile::new().unwrap();
    let unavailable = home.path().join("unavailable");
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_marmish"));
        command.env("HOME", home.path());
        for variable in [
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "XDG_RUNTIME_DIR",
        ] {
            command.env(variable, &unavailable);
        }
        command
    };
    let bare = command().output().unwrap();
    let explicit = command().arg("--help").output().unwrap();

    assert!(bare.status.success(), "bare invocation: {bare:?}");
    assert!(explicit.status.success(), "explicit help: {explicit:?}");
    assert!(!bare.stdout.is_empty());
    assert_eq!(bare.stdout, explicit.stdout);
    assert!(bare.stderr.is_empty(), "bare invocation: {bare:?}");
    assert!(explicit.stderr.is_empty(), "explicit help: {explicit:?}");
}
