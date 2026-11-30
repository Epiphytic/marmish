//! Replay component pin and data-routing mutations in a disposable sibling package.
use serde_json::Value;
use std::{
    fs, io,
    path::Path,
    process::{Command, Output},
};

fn checked(output: Output) -> io::Result<Vec<u8>> {
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(output.stdout)
}

pub(super) fn replay(compiler: &Path, receipt: &Value) -> io::Result<()> {
    let scratch = tempfile::Builder::new()
        .prefix(".oddlang-controls-")
        .tempdir_in("..")?;
    let root = scratch.path();
    fs::create_dir(root.join("libraries"))?;
    let lib = fs::read("libraries/release.json")?;
    let mut altered = lib.clone();
    altered.push(b'\n');
    fs::write(root.join("libraries/release.json"), altered)?;
    fs::copy("flow.json", root.join("flow.json"))?;
    let tamper = Command::new(compiler)
        .args(["application", "check"])
        .arg(root.join("flow.json"))
        .output()?;
    let expected = &receipt["libraryTamperControl"];
    if tamper.status.success()
        || tamper.status.code().map(i64::from) != expected["exit"].as_i64()
        || !tamper.stdout.is_empty()
        || expected["stderrUtf8"].as_str().map(str::as_bytes) != Some(&tamper.stderr)
    {
        return Err(io::Error::other(format!(
            "unexpected library pin result: {tamper:?}"
        )));
    }

    fs::write(root.join("libraries/release.json"), lib)?;
    fs::copy("Cargo.lock", root.join("Cargo.lock"))?;
    // Keep local dependency paths and versions identical. Build mutated sources as a
    // separate example so the candidate executable remains available for comparison.
    let manifest = fs::read_to_string("Cargo.toml")?;
    fs::write(
        root.join("Cargo.toml"),
        format!(
            "{manifest}\n[[example]]\nname = \"version-control\"\npath = \"generated/main.rs\"\n"
        ),
    )?;
    fs::copy("verify.rs", root.join("verify.rs"))?;
    fs::copy("verify_controls.rs", root.join("verify_controls.rs"))?;
    let controls = receipt["transformControls"]
        .as_array()
        .ok_or_else(|| io::Error::other("expected transform controls"))?;
    for (index, pointer) in ["/commit", "/schema"].iter().enumerate() {
        let mut flow: Value = serde_json::from_reader(fs::File::open("flow.json")?)?;
        let mut changed = 0;
        for route in flow["routes"].as_array_mut().unwrap() {
            if let Some(transforms) = route.get_mut("transforms").and_then(Value::as_array_mut) {
                for step in transforms {
                    if step["operation"] == "urn:marmish:assembly:format-version" {
                        step["arguments"][0] = Value::from(*pointer);
                        changed += 1;
                    }
                }
            }
        }
        if changed != 2
            || controls
                .get(index)
                .is_none_or(|row| row["pointer"] != *pointer)
            || controls.len() != 2
        {
            return Err(io::Error::other("version control inventory differs"));
        }
        fs::write(root.join("flow.json"), serde_json::to_vec(&flow)?)?;
        let generated = root.join("generated");
        checked(
            Command::new(compiler)
                .args(["application", "build", "rust"])
                .arg(root.join("flow.json"))
                .arg("rust.json")
                .arg(&generated)
                .output()?,
        )?;
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let build = checked(
            Command::new(cargo)
                .args([
                    "build",
                    "--offline",
                    "--locked",
                    "--release",
                    "--example",
                    "version-control",
                    "--message-format=json",
                    "--target",
                ])
                .arg(
                    receipt["target"]
                        .as_str()
                        .ok_or_else(|| io::Error::other("missing target"))?,
                )
                .arg("--manifest-path")
                .arg(root.join("Cargo.toml"))
                .output()?,
        )?;
        let mut lines = serde_json::Deserializer::from_slice(&build).into_iter::<Value>();
        let exe = lines
            .find_map(|line| {
                let artifact = line.ok()?;
                if artifact["reason"] == "compiler-artifact"
                    && artifact["target"]["name"] == "version-control"
                {
                    return artifact["executable"].as_str().map(str::to_owned);
                }
                None
            })
            .ok_or_else(|| io::Error::other("missing version control executable"))?;
        let observed = super::observe(Path::new(&exe), "--version")?;
        super::check_receipt(&controls[index], &observed)?;
        fs::remove_dir_all(generated)?;
    }
    println!("Imported library tamper and both version-field mutations matched archived outcomes");
    Ok(())
}
