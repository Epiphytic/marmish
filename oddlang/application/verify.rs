//! Compare only the local release-info flow. Run with the paths documented in README.md.
mod verify_controls;

use sha2::{Digest, Sha256};
use std::{env, ffi::OsStr, fs, io, path::Path, process::Command};

fn observe(bin: &Path, arg: &str) -> io::Result<(Option<i32>, Vec<u8>, Vec<u8>)> {
    let output = Command::new(bin).env_clear().arg(arg).output()?;
    Ok((output.status.code(), output.stdout, output.stderr))
}

fn check_receipt(
    row: &serde_json::Value,
    observed: &(Option<i32>, Vec<u8>, Vec<u8>),
) -> io::Result<()> {
    if row["exit"].as_i64() != observed.0.map(i64::from)
        || row["stdoutUtf8"].as_str().map(str::as_bytes) != Some(observed.1.as_slice())
        || row["stderrUtf8"].as_str().map(str::as_bytes) != Some(observed.2.as_slice())
    {
        return Err(io::Error::other(format!(
            "archived output mismatch: {row} vs {observed:?}"
        )));
    }
    Ok(())
}

fn verify(
    reference: &Path,
    candidate: &Path,
    work: &Path,
    receipt: &serde_json::Value,
) -> io::Result<()> {
    let original = work.join("original");
    let generated = work.join("generated");
    fs::create_dir(&original)?;
    fs::create_dir(&generated)?;
    for role in ["marmish", "marmishd"] {
        fs::copy(reference.join(role), original.join(role))?;
        fs::copy(candidate, generated.join(role))?;
    }
    for directory in [&original, &generated] {
        fs::copy(
            reference.join("marmish-worker"),
            directory.join("marmish-worker"),
        )?;
    }
    for layout in ["valid", "missing-worker"] {
        if layout == "missing-worker" {
            for directory in [&original, &generated] {
                fs::remove_file(directory.join("marmish-worker"))?;
            }
        }
        for role in ["marmish", "marmishd"] {
            for arg in ["release-info", "--version", "-V"] {
                let expected = observe(&original.join(role), arg)?;
                let actual = observe(&generated.join(role), arg)?;
                if expected != actual {
                    return Err(io::Error::other(format!(
                        "{role} {arg} {layout} mismatch: upstream {expected:?}, generated {actual:?}"
                    )));
                }
                check_receipt(&receipt["cases"][format!("{layout} {arg}")], &actual)?;
                let is_failure = arg == "release-info" && layout == "missing-worker";
                let expected_shape = if is_failure {
                    expected.0 == Some(1) && expected.1.is_empty() && !expected.2.is_empty()
                } else {
                    expected.0 == Some(0) && expected.1.ends_with(b"\n") && expected.2.is_empty()
                };
                if !expected_shape {
                    return Err(io::Error::other(format!(
                        "unexpected upstream result for {role} {arg} {layout}: {expected:?}"
                    )));
                }
                println!(
                    "{role} {arg} {layout}: exit {:?}, stdout {} bytes, stderr {} bytes",
                    actual.0,
                    actual.1.len(),
                    actual.2.len()
                );
            }
        }
    }
    for role in ["marmish", "marmishd"] {
        let actual = observe(&generated.join(role), "undeclared-route")?;
        if actual
            != (
                Some(2),
                vec![],
                b"marmish assembly: unsupported arguments\n".to_vec(),
            )
        {
            return Err(io::Error::other(format!(
                "unexpected unmatched route result for {role}: {actual:?}"
            )));
        }
        check_receipt(&receipt["cases"]["unmatched"], &actual)?;
        println!("{role} unmatched: exit 2");
    }
    Ok(())
}

fn check_hash(path: &Path, expected: &serde_json::Value, strict: bool) -> io::Result<()> {
    let mut digest = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut digest)?;
    let actual = format!("{:x}", digest.finalize());
    let expected = expected
        .as_str()
        .ok_or_else(|| io::Error::other("missing archived SHA-256"))?;
    if actual != expected {
        eprintln!("{} SHA-256 {actual}, archive {expected}", path.display());
        if strict {
            return Err(io::Error::other("digest differs"));
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let [
        reference,
        candidate,
        scratch,
        receipt,
        compiler,
        identity_mode,
    ] = args.as_slice()
    else {
        return Err(io::Error::other(
            "usage: verify ORIGINAL_BIN_DIR CANDIDATE NEW_SCRATCH_DIR RECEIPT COMPILER exact-binaries|rebuild",
        ));
    };
    let work = Path::new(scratch);
    if work.file_name().is_none_or(|name| name == OsStr::new("..")) {
        return Err(io::Error::other("expected a new scratch directory"));
    }
    let strict_binaries = match identity_mode.to_str() {
        Some("exact-binaries") => true,
        Some("rebuild") => false,
        _ => return Err(io::Error::other("unknown binary identity mode")),
    };
    let receipt: serde_json::Value = serde_json::from_reader(fs::File::open(receipt)?)?;
    let inputs = receipt["inputSha256"]
        .as_object()
        .ok_or_else(|| io::Error::other("missing input digests"))?;
    for (path, digest) in inputs {
        check_hash(Path::new(path), digest, true)?;
    }
    check_hash(
        Path::new("../../Cargo.lock"),
        &receipt["upstreamCargoLockSha256"],
        true,
    )?;
    for role in ["marmish", "marmishd", "marmish-worker"] {
        check_hash(
            &Path::new(reference).join(role),
            &receipt["originalBinarySha256"][role],
            strict_binaries,
        )?;
    }
    check_hash(
        Path::new(candidate),
        &receipt["generatedBinarySha256"],
        strict_binaries,
    )?;
    check_hash(
        Path::new(compiler),
        &receipt["compilerSha256"],
        strict_binaries,
    )?;
    verify_controls::replay(Path::new(compiler), &receipt)?;
    fs::create_dir(work)?;
    let result = verify(Path::new(reference), Path::new(candidate), work, &receipt);
    let cleanup = fs::remove_dir_all(work);
    result.and(cleanup)
}
