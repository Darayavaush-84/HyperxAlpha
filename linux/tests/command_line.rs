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

#[test]
fn cli_uses_desktop_language_without_touching_user_settings() {
    for (code, message) in [
        ("en_GB.UTF-8", "Show version"),
        ("de_AT", "Version anzeigen"),
        ("it_CH", "Mostra la versione"),
        ("fr_CA", "Afficher la version"),
        ("es_MX", "Mostrar la versión"),
        ("pl", "Pokaż wersję"),
        ("sv_FI", "Visa version"),
        ("nn_NO", "Vis versjon"),
        ("ja_JP", "Show version"),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_hyperx-alpha"))
            .env("XDG_CONFIG_HOME", "/dev/null")
            .env_remove("LC_ALL")
            .env("LANGUAGE", code)
            .arg("--help")
            .output()
            .unwrap();
        assert!(result.status.success());
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(text.contains(message), "{code}: {text}");
        assert!(text.contains("--json") && text.contains("--watch"));
    }
}
