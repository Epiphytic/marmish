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

#[test]
fn profile_publication_is_an_exact_client_only_assembly_route() {
    for daemon in [false, true] {
        let mut c = if daemon {
            assembly::create_daemon()
        } else {
            assembly::create_client()
        };
        c.raw = [
            "marmish",
            "profile",
            "publish",
            "--nip05",
            "alice@example.com",
            "--confirm-public",
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        assembly::parse_public_arguments(&mut c).unwrap();
        assert!(assembly::is_profile(&mut c));
        assert!(!assembly::is_setup(&mut c));
        assert!(!assembly::is_command_family(&mut c));
        assert!(!assembly::is_stream_family(&mut c));
        // Rejection requires neither a runtime, profile, nor credentials.
        if daemon {
            assert_eq!(assembly::execute_profile(&mut c), Err(ExitCode::FAILURE));
        }
        assert_eq!(assembly::execute_setup(&mut c), Err(ExitCode::FAILURE));
    }
    let mut c = assembly::create_client();
    c.raw = ["marmish", "status"].into_iter().map(Into::into).collect();
    assembly::parse_public_arguments(&mut c).unwrap();
    assert!(!assembly::is_profile(&mut c));
    assert_eq!(assembly::execute_profile(&mut c), Err(ExitCode::FAILURE));
}

#[tokio::test]
async fn identifier_and_publication_role_rejections_precede_profile_access() {
    let root = tempfile::tempdir().unwrap();
    let layout = crate::native_layout::ExecutableLayout {
        helper: root.path().join("missing-helper"),
        worker: root.path().join("missing-worker"),
    };
    for command in [
        vec![
            "setup",
            "--grant-identifier",
            "alice@example.com",
            "--confirm-npub",
            "invalid",
        ],
        vec![
            "profile",
            "publish",
            "--nip05",
            "alice@example.com",
            "--confirm-public",
        ],
    ] {
        for (daemon, srv) in [(true, false), (false, true)] {
            let mut raw = vec!["marmish", "--state-dir", root.path().to_str().unwrap()];
            if srv {
                raw.extend(["--srv", "relay.example"]);
            }
            raw.extend(command.iter().copied());
            let args = Args::try_parse_from(raw).unwrap();
            assert!(matches!(
                run(args, daemon, &layout).await,
                Err(Error::Invalid("profile_operation"))
            ));
            assert!(root.path().read_dir().unwrap().next().is_none());
        }
    }
}

#[test]
fn onboarding_preserves_canonical_remote_and_existing_mode_selection() {
    use nostr::nips::nip19::ToBech32;
    let npub = nostr::key::Keys::generate()
        .public_key()
        .to_bech32()
        .unwrap();
    for target in [npub.clone(), format!("{npub}@relay.example")] {
        let a = Args::try_parse_from(["marmish", &target, "--", "/bin/echo", "a@b ; $x"]).unwrap();
        assert!(command_action(&a));
        assert!(!stream_action(&a));
        let Some(FrontendCommand::Remote(values)) = a.command else {
            panic!("remote")
        };
        assert_eq!(
            values,
            vec![target, "--".into(), "/bin/echo".into(), "a@b ; $x".into()]
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>()
        );
    }
    for raw in [
        vec!["marmish", "setup", "--role", "client"],
        vec!["marmish", "init"],
        vec!["marmish", "status"],
    ] {
        let a = Args::try_parse_from(raw).unwrap();
        assert!(!command_action(&a));
        assert!(!stream_action(&a));
    }
}
