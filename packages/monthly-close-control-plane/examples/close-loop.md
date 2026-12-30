# Local-file monthly close loop

This checkout does not connect to Xero. There is no OAuth step, token file or live ledger call.

The loop is 2 local commands over fabricated trial-balance CSVs that share the 10-column contract:

```text
ReportDate,Tenant,Section,AccountID,AccountName,AccountCode,Debit,Credit,YTDDebit,YTDCredit
```

1. `close-control review` in this package, pointed at the supplied Varrock Ventures sample files under `examples/`.
2. `close-control view` against the written pack directory to verify that all 4 output files agree before a human reviewer reads them.

From `packages/monthly-close-control-plane`, install and run the driver on Windows or Linux:

```text
cargo install --locked --path . --features tools --bin close-control-loop
close-control-loop
```

By default the driver writes the pack to `../../../close-control-demo/close-loop` beside the checkout. Pass `--output PATH` to write to another directory outside any version-control checkout.

Each stage uses `close-control` on `PATH` when installed. Otherwise Cargo runs it from this crate directory.

On Windows, `.\examples\close-loop.ps1` accepts `-OutputDir`. It starts the installed driver when available. With the driver absent, it runs an installed `close-control` executable directly or invokes Cargo in this crate directory. On Linux, `cargo run --locked --release --features tools --bin close-control-loop` runs the source directly. [Windows script](close-loop.ps1)

## Command 1: close-control review

From this package root, after `cargo install --locked --path . --bin close-control`:

```bash
close-control review \
  --current examples/current_trial_balance.csv \
  --prior examples/prior_trial_balance.csv \
  --mapping examples/account_mapping.csv \
  --subledger examples/subledger_balances.csv \
  --absolute-threshold 10000 \
  --percentage-threshold 0.10 \
  --reconciliation-tolerance 0.01 \
  --review-note examples/review_note.json \
  --output ../../../close-control-demo/close-loop
```

The command exits `2` because the pack is `REVIEW`. It writes `close-summary.md`, `exceptions.csv`, `client-queries.csv` and `close-review-pack.json` under `../../../close-control-demo/close-loop`.

That path sits beside the repository rather than inside it. `close-control` refuses an `--output` directory inside a version-control checkout and exits `1`, so an in-repo path writes nothing.

## Command 2: close-control view

Verify that all 4 files agree before reviewing the pack:

```bash
close-control view --pack-dir ../../../close-control-demo/close-loop
```

`view` exits `0` after verification or `1` if the files disagree.
