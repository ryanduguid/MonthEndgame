# Porting status: `monthly-close-control-plane`

## Ported to Rust

- `src/main.rs` (`[[bin]]` target `close-control`): native Rust close control CLI and verification suite.
- `examples/clearing_demo.rs`, `examples/equity_demo.rs`, `tools/fuzz.rs`, `tools/differential.rs`: native Rust tools and examples.
- `examples/close_loop.rs` runs the local monthly close review and pack-verification loop on Windows and Linux. Install or run the `close-control-loop` binary with the `tools` feature.
- `examples/utility_results.rs` and `examples/utility_workflows.rs` (`[[example]]` target `utility_workflows`): Rust port of `examples/utility_results.py` and `examples/utility_workflows.py`, reusing `monthly_close_control_plane::{decimal, pyjson, pypath, sha256}` with zero added `Cargo.lock` dependencies.
  - Includes a self-contained `[tool.uv.workspace]` TOML parser and `PurePath.match` glob matcher for Python companion lock resolution.
  - Kills each timed-out or failed subprocess with its descendants (a POSIX session and `killpg` on Unix, a job object on Windows).

- The Rust example tests preserve the command cases, manifest and call sequences recorded from the Python driver. The results tests cover route selection, missing or changed outputs and failure summaries.

## Retained scripts

- `examples/close-loop.ps1` starts the native driver and supports Windows installations that have `close-control` installed with no driver or toolchain.
