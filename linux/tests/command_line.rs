use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_hyperx-alpha"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn version_comes_from_the_manifest() {
    let v = run(&["--version"]);
    assert!(v.status.success());
    assert_eq!(
        String::from_utf8(v.stdout).unwrap().trim(),
        format!("HyperX Alpha {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn diagnostic_commands_have_no_raw_access_or_setter_flags() {
    for args in [
        ["--set", "timer"],
        ["--json", "--tray"],
        ["--raw", "12"],
        ["--demo", "--watch"],
    ] {
        assert_eq!(run(&args).status.code(), Some(2));
    }
}

#[test]
fn help_matches_available_features() {
    let output = run(&["--help"]);
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("--watch"));
    assert_eq!(help.contains("--demo"), cfg!(feature = "desktop"));
}
