#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::{
    config::Config,
    runtime_auth::{AuthState, check, check_cached, classify_output},
};

#[test]
fn classification_orders_errors_before_success_signals() {
    assert_eq!(
        classify_output(true, r#"{"loggedIn":true}"#),
        AuthState::Authenticated
    );
    assert_eq!(
        classify_output(true, r#"{"loggedIn":false}"#),
        AuthState::NeedsLogin
    );
    assert_eq!(
        classify_output(false, "Error: not logged in"),
        AuthState::NeedsLogin
    );
    assert_eq!(
        classify_output(true, "Not logged in, but authenticated elsewhere"),
        AuthState::NeedsLogin
    );
    assert_eq!(
        classify_output(false, "HTTP 429 Too Many Requests"),
        AuthState::RateLimited
    );
    assert_eq!(
        classify_output(false, "403 forbidden"),
        AuthState::PermissionDenied
    );
    assert_eq!(classify_output(false, "upstream 503"), AuthState::Transient);
    assert_eq!(
        classify_output(true, "Logged in as someone"),
        AuthState::Authenticated
    );
    assert_eq!(
        classify_output(true, "build 4012 ready"),
        AuthState::Unknown
    );
    assert_eq!(classify_output(false, ""), AuthState::Unknown);
}

#[tokio::test]
async fn check_reports_missing_cli_status_command_results_and_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("status.py");
    std::fs::write(
        &script,
        "import json\nprint(json.dumps({'loggedIn': True}))\n",
    )
    .unwrap();
    let python = which_python();
    let config: Config = toml::from_str(&format!(
        "[runtimes.ok]\ncommand = [\"{python}\", \"agent\"]\nauth_status = [\"{python}\", \"{}\"]\npass_env = [\"WAVE_TEST_MISSING_KEY\"]\n\n[runtimes.gone]\ncommand = [\"waveos-missing-cli\"]\n\n[runtimes.plain]\ncommand = [\"{python}\"]\n",
        script.display()
    ))
    .unwrap();

    let ok = check(&config, "ok").await.unwrap();
    assert_eq!(ok.state, AuthState::Authenticated);
    assert_eq!(
        ok.credentials_missing,
        vec!["WAVE_TEST_MISSING_KEY".to_string()]
    );
    assert_eq!(ok.action, "none");

    let gone = check(&config, "gone").await.unwrap();
    assert_eq!(gone.state, AuthState::CliMissing);
    assert_eq!(gone.action, "install_cli");

    let plain = check(&config, "plain").await.unwrap();
    assert_eq!(plain.state, AuthState::Unverified);

    assert!(check(&config, "unknown-runtime").await.is_none());
}

fn which_python() -> String {
    let path = std::env::var("PATH").unwrap();
    wave_core::runtime_auth::find_executable("python3", &path)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

#[tokio::test]
async fn cached_checks_reuse_the_probe_until_refreshed() {
    let dir = tempfile::tempdir().unwrap();
    let counter = dir.path().join("count");
    let script = dir.path().join("status.py");
    std::fs::write(
        &script,
        format!(
            "import json,pathlib\np=pathlib.Path({counter:?})\nn=int(p.read_text()) if p.exists() else 0\np.write_text(str(n+1))\nprint(json.dumps({{'loggedIn': True}}))\n"
        ),
    )
    .unwrap();
    let python = which_python();
    let config: Config = toml::from_str(&format!(
        "[runtimes.cached-probe]\ncommand = [\"{python}\"]\nauth_status = [\"{python}\", \"{}\"]\n",
        script.display()
    ))
    .unwrap();
    let count = || std::fs::read_to_string(&counter).unwrap();
    check_cached(&config, "cached-probe", false).await.unwrap();
    check_cached(&config, "cached-probe", false).await.unwrap();
    assert_eq!(count(), "1");
    check_cached(&config, "cached-probe", true).await.unwrap();
    assert_eq!(count(), "2");
}
