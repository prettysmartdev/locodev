use std::{fs, process::Command};

#[test]
fn static_validation_never_runs_commands_or_creates_runtime_state() {
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile.toml");
    let home = temp.path().join("absent-home");
    // Every possible executable hook would leave a marker if accidentally invoked.
    fs::write(
        &profile,
        r#"
schema=1
name="static"
default_variant="dev"
root="/nonexistent-lcd-fixture-root"
[variants.dev]
api="dev"
[repos.api]
path="api"
prerequisites=[{argv=["sh","-c","touch executed"]}]
probe={argv=["sh","-c","touch executed"]}
test={argv=["sh","-c","touch executed"]}
pull={argv=["sh","-c","touch executed"]}
urls={admin="https://example.invalid"}
[repos.api.variants.dev]
build=[{argv=["sh","-c","touch executed"]}]
command={argv=["sh","-c","touch executed"]}
ready={argv=["sh","-c","touch executed"]}
requires_present=["source"]
[repos.source]
path="source"
"#,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_lcd"))
        .current_dir(temp.path())
        .args([
            "--home",
            home.to_str().unwrap(),
            "--profile",
            profile.to_str().unwrap(),
            "validate",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("static validation only"));
    assert!(!home.exists());
    assert!(!temp.path().join("executed").exists());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
}
#[test]
fn nondefault_variant_errors_are_not_hidden_by_default_or_variant_flag() {
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("invalid.toml");
    fs::write(
        &profile,
        r#"
schema=1
name="invalid"
default_variant="ok"
[variants.ok]
api="ok"
[variants.broken]
api="cycle"
[repos.api]
path="api"
[repos.api.variants.ok]
command={argv=["false"]}
[repos.api.variants.cycle]
command={argv=["false"]}
dependencies={api="cycle"}
"#,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_lcd"))
        .args([
            "--home",
            temp.path().join("absent").to_str().unwrap(),
            "--profile",
            profile.to_str().unwrap(),
            "--variant",
            "ok",
            "validate",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("variant broken") && error.contains("dependency cycle"),
        "{error}"
    );
    assert!(!temp.path().join("absent").exists());
}
