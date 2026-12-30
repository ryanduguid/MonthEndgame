// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Run the local monthly-close review and pack-verification loop from the monthly package directory.

#[path = "support/which.rs"]
mod which;

use std::{
    env,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

const USAGE: &str = "Usage: close-control-loop [--output PATH]";
const SAMPLE_FILES: [&str; 5] = [
    "current_trial_balance.csv",
    "prior_trial_balance.csv",
    "account_mapping.csv",
    "subledger_balances.csv",
    "review_note.json",
];

fn output_dir(monthly: &Path, supplied: Option<&OsStr>) -> Result<PathBuf, String> {
    if let Some(dir) = supplied.filter(|dir| !dir.is_empty()) {
        return Ok(dir.into());
    }
    let parent = monthly
        .ancestors()
        .nth(3)
        .ok_or("Run from the monthly close package directory.")?;
    Ok(parent.join("close-control-demo").join("close-loop"))
}

fn close_command(monthly: &Path) -> Result<Command, String> {
    // Pin the selected PATH entry even when it is relative and the child changes directory.
    let executable = |path: PathBuf| {
        std::path::absolute(path)
            .map(Command::new)
            .map_err(|err| err.to_string())
    };
    if let Some(installed) = which::which_on_path("close-control") {
        return executable(installed);
    }
    if !monthly.join("Cargo.toml").is_file() {
        return Err(format!(
            "Cannot find the native close-control crate at {}.",
            monthly.display()
        ));
    }
    let cargo = which::which_on_path("cargo").ok_or_else(|| {
        format!(
            "Cargo is required to run close-control from {}.",
            monthly.display()
        )
    })?;
    let mut cmd = executable(cargo)?;
    cmd.current_dir(monthly).args([
        "run",
        "--locked",
        "--release",
        "--bin",
        "close-control",
        "--",
    ]);
    Ok(cmd)
}

fn run_stage(command: &mut Command, name: &str, accepted: &[i32]) -> Result<(), String> {
    let status = command.status().map_err(|err| format!("{name}: {err}"))?;
    match status.code() {
        Some(code) if accepted.contains(&code) => Ok(()),
        Some(code) => Err(format!("{name} failed with exit code {code}.")),
        None => Err(format!("{name} failed ({status}).")),
    }
}

fn sample_paths(monthly: &Path) -> Result<[PathBuf; 5], String> {
    let examples = monthly.join("examples");
    let paths = SAMPLE_FILES.map(|name| examples.join(name));
    if paths.iter().any(|path| !path.is_file()) {
        let listed = paths
            .iter()
            .map(|path| format!("  {}", path.display()))
            .collect::<Vec<_>>()
            .join("\n");
        return Err(format!(
            "Cannot find the monthly close sample files:\n{listed}\nRun from a MonthEndgame checkout of packages/monthly-close-control-plane."
        ));
    }
    Ok(paths)
}

fn run(monthly: &Path, output: &Path) -> Result<(), String> {
    let [current, prior, mapping, subledger, review_note] = sample_paths(monthly)?;
    println!("close-control review -> {}", output.display());
    let mut review = close_command(monthly)?;
    review
        .args(["review", "--current"])
        .arg(current)
        .arg("--prior")
        .arg(prior)
        .arg("--mapping")
        .arg(mapping)
        .arg("--subledger")
        .arg(subledger)
        .args([
            "--absolute-threshold",
            "10000",
            "--percentage-threshold",
            "0.10",
            "--reconciliation-tolerance",
            "0.01",
            "--review-note",
        ])
        .arg(review_note)
        .arg("--output")
        .arg(output);
    run_stage(&mut review, "close-control review", &[0, 2])?;

    println!("close-control view -> {}", output.display());
    let mut view = close_command(monthly)?;
    view.args(["view", "--pack-dir"]).arg(output);
    run_stage(&mut view, "close-control view", &[0])
}

fn entry(args: &[OsString]) -> Result<(), String> {
    let output = match args {
        [] => None,
        [flag] if flag == "-h" || flag == "--help" => {
            println!("{USAGE}");
            return Ok(());
        }
        [flag, path] if flag == "--output" => Some(path.as_os_str()),
        _ => return Err(USAGE.into()),
    };
    let monthly = env::current_dir().map_err(|err| err.to_string())?;
    if !monthly.ends_with("packages/monthly-close-control-plane")
        && !monthly.join("examples/close-loop.ps1").is_file()
    {
        return Err("Run from the monthly close package directory.".into());
    }
    let output = output_dir(&monthly, output)?;
    run(&monthly, &output)
}

fn main() -> ExitCode {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    match entry(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
