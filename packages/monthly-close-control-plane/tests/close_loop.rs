// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

#![cfg(feature = "tools")]

#[path = "support/temp.rs"]
mod temp;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const SAMPLE_FILES: [&str; 5] = [
    "current_trial_balance.csv",
    "prior_trial_balance.csv",
    "account_mapping.csv",
    "subledger_balances.csv",
    "review_note.json",
];

struct Fixture {
    temp: temp::TempDir,
    root: PathBuf,
    monthly: PathBuf,
    bin: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = temp::TempDir::new();
        // Child processes expand macOS directory links and Windows short names.
        let root = monthly_close_control_plane::pypath::resolve(&temp.0, true).unwrap();
        let monthly = root
            .join("demo checkout")
            .join("packages")
            .join("monthly-close-control-plane");
        let bin = temp.join("installed tools");
        let examples = monthly.join("examples");
        fs::create_dir_all(&examples).unwrap();
        fs::create_dir(&bin).unwrap();
        for name in SAMPLE_FILES {
            fs::write(examples.join(name), "").unwrap();
        }
        Self {
            temp,
            root,
            monthly,
            bin,
        }
    }

    fn driver(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_close-control-loop"));
        command
            .current_dir(&self.monthly)
            .env("PATH", &self.bin)
            .env("PATHEXT", ".EXE;.CMD");
        command
    }

    #[cfg(windows)]
    fn windows_script(&self, extra_args: &str) -> Command {
        let examples = self.monthly.join("examples");
        fs::create_dir_all(&examples).unwrap();
        let script = examples.join("close-loop.ps1");
        fs::write(&script, include_bytes!("../examples/close-loop.ps1")).unwrap();
        let caller = self.root.join("invoke-example.ps1");
        fs::write(
            &caller,
            format!(
                "$global:LASTEXITCODE = 0\nfunction cargo {{}}\nfunction close-control {{}}\n& (Join-Path $PSScriptRoot 'demo checkout/packages/monthly-close-control-plane/examples/close-loop.ps1') {extra_args}\n"
            ),
        )
        .unwrap();
        let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let mut cmd = Command::new(shell);
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "RemoteSigned",
            "-File",
        ])
        .arg(caller)
        .current_dir(&self.root)
        .env("PATH", &self.bin)
        .env("PATHEXT", ".EXE;.CMD");
        cmd
    }

    fn stub(&self, name: &str, review_code: u8, view_code: u8) {
        #[cfg(windows)]
        fs::write(
            self.bin.join(format!("{name}.cmd")),
            format!(
                "@echo off\r\necho {name}\r\ncd\r\nset \"code={review_code}\"\r\n:args\r\nif \"%~1\"==\"\" exit /b %code%\r\nif \"%~1\"==\"view\" set \"code={view_code}\"\r\n>&2 echo \"%~1\"\r\nshift\r\ngoto args\r\n"
            ),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = self.bin.join(name);
            fs::write(
                &file,
                format!(
                    "#!/bin/sh\necho {name}\npwd\ncode={review_code}\nfor arg in \"$@\"; do\n  if [ \"$arg\" = \"view\" ]; then code={view_code}; fi\n  printf '\"%s\"\\n' \"$arg\" >&2\ndone\nexit \"$code\"\n"
                ),
            )
            .unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
}

fn check(output: Output, code: i32) -> (String, String) {
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(code), "{stderr}");
    (String::from_utf8(output.stdout).unwrap(), stderr)
}

fn check_arguments(case: &Fixture, stderr: &str, output: &Path, cargo: bool) {
    let examples = case.monthly.join("examples");
    let current = examples.join("current_trial_balance.csv");
    let prior = examples.join("prior_trial_balance.csv");
    let mapping = examples.join("account_mapping.csv");
    let subledger = examples.join("subledger_balances.csv");
    let review_note = examples.join("review_note.json");
    let mut expected = Vec::new();
    let cargo_args = [
        "run",
        "--locked",
        "--release",
        "--bin",
        "close-control",
        "--",
    ];
    if cargo {
        expected.extend(cargo_args);
    }
    expected.extend([
        "review",
        "--current",
        current.to_str().unwrap(),
        "--prior",
        prior.to_str().unwrap(),
        "--mapping",
        mapping.to_str().unwrap(),
        "--subledger",
        subledger.to_str().unwrap(),
        "--absolute-threshold",
        "10000",
        "--percentage-threshold",
        "0.10",
        "--reconciliation-tolerance",
        "0.01",
        "--review-note",
        review_note.to_str().unwrap(),
        "--output",
        output.to_str().unwrap(),
    ]);
    if cargo {
        expected.extend(cargo_args);
    }
    expected.extend(["view", "--pack-dir", output.to_str().unwrap()]);
    let actual: Vec<_> = stderr.lines().map(|arg| arg.trim_matches('"')).collect();
    assert_eq!(actual, expected);
}

#[test]
fn installed_stages_accept_review_and_verify_from_monthly() {
    let case = Fixture::new();
    case.stub("close-control", 2, 0);
    let output = case.root.join("close-control-demo").join("close-loop");
    let (out, err) = check(case.driver().output().unwrap(), 0);
    check_arguments(&case, &err, &output, false);
    let lines: Vec<_> = out.lines().collect();
    assert!(lines[0].ends_with(output.to_str().unwrap()));
    assert_eq!(lines[1], "close-control");
    assert_eq!(Path::new(lines[2]), case.monthly);
    assert!(lines[3].starts_with("close-control view ->"));
    assert_eq!(lines[4], "close-control");
    assert_eq!(Path::new(lines[5]), case.monthly);
}

#[test]
fn cargo_stages_run_from_monthly_and_support_relative_path() {
    let case = Fixture::new();
    case.stub("cargo", 0, 0);
    fs::write(case.monthly.join("Cargo.toml"), "").unwrap();
    let output = case.root.join("close-control-demo").join("close-loop");
    let relative = Path::new("installed tools");
    fs::rename(&case.bin, case.monthly.join(relative)).unwrap();
    let (out, err) = check(case.driver().env("PATH", relative).output().unwrap(), 0);
    check_arguments(&case, &err, &output, true);
    let lines: Vec<_> = out.lines().collect();
    assert_eq!(lines[1], "cargo");
    assert_eq!(Path::new(lines[2]), case.monthly);
    assert_eq!(lines[4], "cargo");
    assert_eq!(Path::new(lines[5]), case.monthly);
}

#[cfg(unix)]
#[test]
fn interrupted_review_stops_before_view() {
    let case = Fixture::new();
    case.stub("close-control", 0, 0);
    fs::write(case.bin.join("close-control"), "#!/bin/sh\nkill -TERM $$\n").unwrap();
    let (out, err) = check(case.driver().output().unwrap(), 1);
    assert!(err.contains("close-control review failed (signal"));
    assert!(!out.contains("close-control view"));
}

#[test]
fn failed_review_stops_before_view_and_failed_view_is_reported() {
    let case = Fixture::new();
    case.stub("close-control", 1, 0);
    let (out, err) = check(case.driver().output().unwrap(), 1);
    assert!(err.contains("close-control review failed with exit code 1."));
    assert!(!out.contains("close-control view"));
    case.stub("close-control", 0, 1);
    let (_, err) = check(case.driver().output().unwrap(), 1);
    assert!(err.contains("close-control view failed with exit code 1."));
}

#[test]
fn explicit_output_override_and_missing_samples_stop_before_review() {
    let case = Fixture::new();
    case.stub("close-control", 2, 0);
    let custom = case.temp.join("custom pack");
    let (_, err) = check(
        case.driver().arg("--output").arg(&custom).output().unwrap(),
        0,
    );
    check_arguments(&case, &err, &custom, false);
    fs::remove_file(case.monthly.join("examples/review_note.json")).unwrap();
    let (_, err) = check(case.driver().output().unwrap(), 1);
    assert!(err.contains("Cannot find the monthly close sample files:"));
}

#[test]
fn unrelated_working_directory_is_refused() {
    let case = Fixture::new();
    case.stub("close-control", 0, 0);
    let (out, err) = check(case.driver().current_dir(&case.root).output().unwrap(), 1);
    assert!(out.is_empty());
    assert!(err.contains("Run from the monthly close package directory."));
}

#[cfg(windows)]
#[test]
fn trailing_path_separator_does_not_run_a_local_engine() {
    let case = Fixture::new();
    fs::write(case.monthly.join("close-control.cmd"), "@exit /b 0\r\n").unwrap();
    let mut path = case.bin.as_os_str().to_owned();
    path.push(";");
    let (_, err) = check(case.driver().env("PATH", path).output().unwrap(), 1);
    assert!(err.contains("Cannot find the native close-control crate"));
}

#[test]
fn standalone_script_directory_can_run_the_installed_engine() {
    let case = Fixture::new();
    case.stub("close-control", 0, 0);
    let package = case.root.join("standalone").join("monthly").join("demo");
    let examples = package.join("examples");
    fs::create_dir_all(&examples).unwrap();
    fs::write(examples.join("close-loop.ps1"), "").unwrap();
    for name in SAMPLE_FILES {
        fs::write(examples.join(name), "").unwrap();
    }
    let (out, _) = check(case.driver().current_dir(&package).output().unwrap(), 0);
    assert_eq!(Path::new(out.lines().last().unwrap()), package);
}

#[test]
fn help_usage_and_missing_tools() {
    let case = Fixture::new();
    let (help, _) = check(case.driver().arg("--help").output().unwrap(), 0);
    let (_, error) = check(case.driver().arg("--output").output().unwrap(), 1);
    assert_eq!(help.trim(), error.trim());
    let (_, err) = check(case.driver().output().unwrap(), 1);
    assert!(err.contains("Cannot find the native close-control crate"));
    fs::write(case.monthly.join("Cargo.toml"), "").unwrap();
    let (_, err) = check(case.driver().output().unwrap(), 1);
    assert!(err.contains("Cargo is required to run close-control"));
}

#[cfg(windows)]
#[test]
fn windows_runs_installed_applications_despite_shell_shadows() {
    let case = Fixture::new();
    case.stub("close-control", 2, 7);
    let (out, err) = check(case.windows_script("").output().unwrap(), 1);
    assert!(out.lines().any(|line| line == "close-control"));
    assert!(err.contains("close-control view failed with exit code 7"));
}

#[cfg(windows)]
#[test]
fn windows_source_uses_the_first_cargo_for_both_stages() {
    let case = Fixture::new();
    let output = case.root.join("close-control-demo").join("close-loop");
    let mut script = case.windows_script("");
    fs::write(case.monthly.join("Cargo.toml"), "").unwrap();
    fs::write(case.monthly.join("examples/close_loop.rs"), "").unwrap();
    case.stub("cargo", 0, 0);
    let later = case.temp.join("second Cargo");
    fs::create_dir(&later).unwrap();
    fs::write(later.join("cargo.cmd"), "@exit /b 91\r\n").unwrap();
    script.env("PATH", std::env::join_paths([&case.bin, &later]).unwrap());
    let (out, err) = check(script.output().unwrap(), 0);
    assert_eq!(out.lines().filter(|line| *line == "cargo").count(), 2);
    assert_eq!(Path::new(out.lines().last().unwrap()), case.monthly);
    check_arguments(&case, &err, &output, true);
}

#[cfg(windows)]
#[test]
fn windows_runs_the_first_installed_driver_from_a_unicode_directory() {
    let case = Fixture::new();
    let first = case.temp.join("Outils installés");
    fs::create_dir(&first).unwrap();
    fs::write(first.join("close-control-loop.cmd"), "@exit /b 37\r\n").unwrap();
    fs::write(case.bin.join("close-control-loop.cmd"), "@exit /b 91\r\n").unwrap();
    let custom = case.temp.join("custom-out");
    let mut script = case.windows_script(&format!("-OutputDir '{}'", custom.display()));
    script.env("PATH", std::env::join_paths([&first, &case.bin]).unwrap());
    let (out, err) = check(script.output().unwrap(), 1);
    assert!(out.is_empty());
    assert!(err.contains("close-control-loop failed with exit code 37"));
}
