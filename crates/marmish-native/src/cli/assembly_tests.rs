use super::*;
#[test]
fn roles_follow_the_parsed_command_and_do_not_cross_dispatch() {
    let mut ctx = assembly::create_client();
    ctx.raw = vec!["marmish".into(), "release-info".into()];
    assembly::parse_public_arguments(&mut ctx).unwrap();
    assert!(assembly::is_release_info(&mut ctx));
    assert!(!assembly::is_daemon(&mut ctx));
    assert!(assembly::execute_daemon(&mut ctx).is_err());
    let mut ctx = assembly::create_daemon();
    ctx.raw = vec!["marmishd".into()];
    assembly::parse_public_arguments(&mut ctx).unwrap();
    assembly::normalize_daemon(&mut ctx).unwrap();
    assert!(assembly::is_daemon(&mut ctx));
}

#[test]
fn stream_cancel_and_command_cancel_select_disjoint_protocols() {
    let mut c = assembly::create_client();
    for (argv, stream) in [
        (vec!["marmish", "cancel", "--stream", "abcd"], true),
        (vec!["marmish", "cancel", "--latest"], false),
    ] {
        c.raw = argv.into_iter().map(Into::into).collect();
        assembly::parse_public_arguments(&mut c).unwrap();
        assert_eq!(assembly::is_stream_cancel(&mut c), stream);
        assert_eq!(assembly::is_cancel(&mut c), !stream);
        assert_eq!(assembly::is_stream_family(&mut c), stream);
    }
}

#[test]
fn disallowed_daemon_and_helper_routes_cannot_enter_their_handlers() {
    let mut c = assembly::create_daemon();
    c.raw = ["marmishd", "put", "peer", "from", "to"]
        .into_iter()
        .map(Into::into)
        .collect();
    assembly::parse_public_arguments(&mut c).unwrap();
    assembly::configure_failure_status(&mut c).unwrap();
    assert!(assembly::is_put(&mut c));
    assert_eq!(assembly::execute_put(&mut c), Err(ExitCode::from(255)));
    assert_eq!(assembly::vault_authorize(&mut c), ExitCode::from(255));
    assert_eq!(assembly::vault_helper(&mut c), ExitCode::from(255));
    assert_eq!(assembly::vault_verify(&mut c), ExitCode::from(255));
}

#[test]
fn invalid_new_session_has_native_failure_class() {
    let mut c = assembly::create_client();
    c.raw = ["marmish", "--new-session", "status"]
        .into_iter()
        .map(Into::into)
        .collect();
    assembly::parse_public_arguments(&mut c).unwrap();
    assembly::configure_failure_status(&mut c).unwrap();
    assert_eq!(
        assembly::validate_new_session(&mut c),
        Err(ExitCode::FAILURE)
    );
}
