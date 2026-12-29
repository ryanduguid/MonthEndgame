// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

use monthly_close_control_plane::{
    pyjson::{self, Json},
    reconciliation::{self, ReconcileConfig},
    reconciliation_report,
};
use std::{collections::BTreeMap, fs, path::Path, time::SystemTime};

#[path = "support/temp.rs"]
mod temp;
use temp::TempDir;

fn config(temp: &TempDir, rows: &str) -> ReconcileConfig {
    let transactions = temp.join("transactions.csv");
    fs::write(
        &transactions,
        reconciliation::COLUMNS.join(",") + "\n" + rows,
    )
    .unwrap();
    ReconcileConfig {
        transactions,
        tenant: "Synthetic".into(),
        account_id: "CLEAR".into(),
        currency: "AUD".into(),
        period_start: "2026-09-01".into(),
        period_end: "2026-09-30".into(),
        opening_balance: "0".into(),
        closing_balance: "0".into(),
        opening_items: None,
        decisions: None,
        decisions_escaped: false,
    }
}

include!("support/inventory.rs");

fn record_decisions(temp: &TempDir, config: &mut ReconcileConfig, rows: &str) {
    let path = temp.join("decisions.csv");
    fs::write(
        &path,
        reconciliation::DECISION_COLUMNS.join(",") + "\n" + rows,
    )
    .unwrap();
    config.decisions = Some(path);
}

#[test]
fn a_one_cent_allocation_never_clears_and_pending_or_rejected_items_keep_their_notes() {
    let temp = TempDir::new();
    let mut config = config(
        &temp,
        "Synthetic,CLEAR,AUD,T1,2026-09-01,Shared,Debit,100,0\nSynthetic,CLEAR,AUD,T2,2026-09-02,Shared,Credit,0,99.99\n",
    );
    config.closing_balance = "0.01".into();
    for decision in ["accept", "reject", ""] {
        record_decisions(
            &temp,
            &mut config,
            &format!(
                "G,T1,{decision},Checked source records\nG,T2,{decision},Checked source records\n"
            ),
        );
        let before = inventory(&temp.0);
        let result = reconciliation::reconcile(&config);
        assert_eq!(inventory(&temp.0), before);
        if decision == "accept" {
            assert_eq!(
                result.unwrap_err(),
                "Accepted group 'G' does not sum to zero."
            );
            continue;
        }
        let result = result.unwrap();
        assert!(result.at("status").is_str("REVIEW"));
        assert!(result.at("outstanding_total").is_str("0.01"));
        assert!(result.at("movement").is_str("0.01"));
        assert_eq!(result.at("outstanding").as_array().unwrap().len(), 2);
        assert!(result.at("suggestions").as_array().unwrap().is_empty());
        let groups = result.at("decisions").as_array().unwrap();
        assert_eq!(groups.len(), 1);
        assert!(groups[0].at("group").is_str("G"));
        assert!(groups[0].at("decision").is_str(decision));
        for id in ["T1", "T2"] {
            assert!(result.at("notes").at(id).is_str("Checked source records"));
        }
    }
}

#[test]
fn an_opening_item_after_its_recorded_period_end_is_refused_without_changing_inputs() {
    let temp = TempDir::new();
    let mut config = config(&temp, "Synthetic,CLEAR,AUD,T1,2026-09-30,Old,Receipt,1,0\n");
    config.closing_balance = "1".into();
    let september = reconciliation::reconcile(&config).unwrap();
    let carry = reconciliation_report::rendered(&september)
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == "carry-forward.json")
        .unwrap()
        .1;
    let mut carry = pyjson::loads(std::str::from_utf8(&carry).unwrap()).unwrap();
    let mut item = carry.at("items").as_array().unwrap()[0].clone();
    item.set("Date", Json::str("2026-10-01"));
    carry.set("items", Json::Array(vec![item]));
    let path = temp.join("opening.json");
    fs::write(&path, pyjson::pretty(&carry)).unwrap();
    config.opening_items = Some(path);
    config.period_start = "2026-10-01".into();
    config.period_end = "2026-10-31".into();
    config.opening_balance = "1".into();
    fs::write(
        &config.transactions,
        reconciliation::COLUMNS.join(",") + "\n",
    )
    .unwrap();
    let before = inventory(&temp.0);
    assert_eq!(
        reconciliation::reconcile(&config).unwrap_err(),
        "Opening item dates cannot be later than their period end."
    );
    assert_eq!(inventory(&temp.0), before);
}

#[test]
fn malformed_opening_json_is_refused_without_changing_inputs() {
    let temp = TempDir::new();
    let mut config = config(&temp, "");
    let path = temp.join("opening.json");
    config.opening_items = Some(path.clone());
    let invalid_schema = "Opening items have an invalid schema or a different account identity.";
    for (content, diagnostic) in [
        (
            "{} x",
            "Opening items are not readable JSON: Extra data: line 1 column 4 (char 3)",
        ),
        (
            "{\"schema\":0,\"schema\":1}",
            "Opening items are not readable JSON: JSON member 'schema' appears more than once.",
        ),
        ("[]", invalid_schema),
        ("{}", invalid_schema),
        ("{\"items\":null}", invalid_schema),
        (
            r#"{"schema":"clearing-carry-v1","identity":{"Tenant":"Synthetic","AccountID":"CLEAR","Currency":"AUD"},"period_end":"bad-date","balance":"0","notes":[],"items":[]}"#,
            invalid_schema,
        ),
    ] {
        fs::write(&path, content).unwrap();
        let before = inventory(&temp.0);
        assert_eq!(reconciliation::reconcile(&config).unwrap_err(), diagnostic);
        assert_eq!(inventory(&temp.0), before);
    }
}

#[test]
fn opening_items_require_every_transaction_field_as_text() {
    let temp = TempDir::new();
    let mut config = config(&temp, "Synthetic,CLEAR,AUD,T1,2026-09-30,Old,Receipt,1,0\n");
    config.closing_balance = "1".into();
    let september = reconciliation::reconcile(&config).unwrap();
    let carry = reconciliation_report::rendered(&september)
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == "carry-forward.json")
        .unwrap()
        .1;
    let mut carry = pyjson::loads(std::str::from_utf8(&carry).unwrap()).unwrap();
    let mut item = carry.at("items").as_array().unwrap()[0].clone();
    let Json::Object(fields) = &mut item else {
        panic!("carried transaction")
    };
    fields.retain(|(key, _)| !key.is("Credit"));
    carry.set("items", Json::Array(vec![item]));
    let path = temp.join("opening.json");
    fs::write(&path, pyjson::pretty(&carry)).unwrap();
    config.opening_items = Some(path.clone());
    config.period_start = "2026-10-01".into();
    config.period_end = "2026-10-31".into();
    config.opening_balance = "1".into();
    fs::write(
        &config.transactions,
        reconciliation::COLUMNS.join(",") + "\n",
    )
    .unwrap();
    let before = inventory(&temp.0);
    assert_eq!(
        reconciliation::reconcile(&config).unwrap_err(),
        format!(
            "{}: row 1 must contain every transaction field as text.",
            monthly_close_control_plane::pypath::text(&path)
        )
    );
    assert_eq!(inventory(&temp.0), before);
}

#[test]
fn short_transaction_and_decision_rows_are_refused_without_changing_inputs() {
    let temp = TempDir::new();
    let short = config(&temp, "Synthetic,CLEAR,AUD,T1,2026-09-01,R,Debit,1\n");
    let before = inventory(&temp.0);
    assert_eq!(
        reconciliation::reconcile(&short).unwrap_err(),
        format!(
            "{}: row 2 must contain every transaction field as text.",
            monthly_close_control_plane::pypath::text(&short.transactions)
        )
    );
    assert_eq!(inventory(&temp.0), before);
    let mut complete = config(
        &temp,
        "Synthetic,CLEAR,AUD,T1,2026-09-01,R,Debit,1,0\nSynthetic,CLEAR,AUD,T2,2026-09-02,R,Credit,0,1\n",
    );
    record_decisions(&temp, &mut complete, "G,T1,accept\n");
    let before = inventory(&temp.0);
    assert_eq!(
        reconciliation::reconcile(&complete).unwrap_err(),
        "Every decisions row must contain all four fields."
    );
    assert_eq!(inventory(&temp.0), before);
}

#[test]
fn suggestions_do_not_reuse_retained_group_labels_or_clear_any_items() {
    let temp = TempDir::new();
    let mut config = config(
        &temp,
        "Synthetic,CLEAR,AUD,T1,2026-09-01,R1,Debit,10,0\nSynthetic,CLEAR,AUD,T2,2026-09-02,R1,Credit,0,10\nSynthetic,CLEAR,AUD,T3,2026-09-03,R2,Debit,20,0\nSynthetic,CLEAR,AUD,T4,2026-09-04,R2,Credit,0,20\nSynthetic,CLEAR,AUD,T5,2026-09-05,R3,Debit,30,0\nSynthetic,CLEAR,AUD,T6,2026-09-06,R3,Credit,0,30\n",
    );
    record_decisions(
        &temp,
        &mut config,
        "S1,T1,reject,Reviewed but unrelated\nS1,T2,reject,Reviewed but unrelated\nnew-S1,T3,,Pending investigation\nnew-S1,T4,,Pending investigation\n",
    );
    let before = inventory(&temp.0);
    let result = reconciliation::reconcile(&config).unwrap();
    assert_eq!(inventory(&temp.0), before);
    assert!(result.at("status").is_str("REVIEW"));
    assert_eq!(result.at("outstanding").as_array().unwrap().len(), 6);
    assert!(result.at("outstanding_total").is_str("0.00"));
    let suggestions = result.at("suggestions").as_array().unwrap();
    assert_eq!(suggestions.len(), 1);
    assert!(suggestions[0].at("group").is_str("new-new-S1"));
    assert!(pyjson::py_eq(
        suggestions[0].at("ids"),
        &Json::Array(vec![Json::str("T5"), Json::str("T6")]),
        true
    ));
    let groups = result.at("decisions").as_array().unwrap();
    assert_eq!(groups.len(), 2);
    assert!(groups[0].at("group").is_str("S1"));
    assert!(groups[0].at("decision").is_str("reject"));
    assert!(groups[1].at("group").is_str("new-S1"));
    assert!(groups[1].at("decision").is_str(""));
}

/// The payment-processor example: 2 card sales, the fee and the payout that
/// settle them, and a sale on the last day whose payout lands next month.
fn processor(temp: &TempDir, closing: &str) -> Json {
    let mut config = config(temp, "");
    config.transactions =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/clearing-processor.csv");
    config.closing_balance = closing.into();
    record_decisions(
        temp,
        &mut config,
        "PO-0905,sale-1,accept,Payout remittance\nPO-0905,sale-2,accept,Payout remittance\nPO-0905,fee-1,accept,Payout remittance\nPO-0905,payout-1,accept,Payout remittance\n",
    );
    reconciliation::reconcile(&config).unwrap()
}

fn hints(pack: &Json) -> Vec<String> {
    pack.get("hints")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .map(|hint| hint.as_pystr().unwrap().to_utf8().unwrap())
        .collect()
}

#[test]
fn a_processor_payout_net_of_fees_clears_and_the_last_days_sale_is_a_timing_difference() {
    let temp = TempDir::new();
    let result = processor(&temp, "120");
    assert!(result.at("status").is_str("REVIEW"));
    assert!(result.at("movement").is_str("120.00"));
    let outstanding = result.at("outstanding").as_array().unwrap();
    assert_eq!(outstanding.len(), 1);
    assert!(outstanding[0].at("TransactionID").is_str("sale-3"));
    assert!(result.at("closing_difference").is_str("0.00"));
    assert!(hints(&result).is_empty());
}

#[test]
fn a_difference_divisible_by_9_hints_at_a_transposition_and_no_other_does() {
    let hint = |side: &str, amount: &str| {
        format!(
            "The {side} difference of {amount} is divisible by 9, so 2 transposed digits in an amount are one possible cause. This is a hint, not a conclusion."
        )
    };
    let temp = TempDir::new();
    // 120 keyed as 102 leaves 18.00.
    let keyed = processor(&temp, "102");
    assert!(keyed.at("status").is_str("BLOCKED"));
    assert_eq!(hints(&keyed), [hint("closing", "18.00")]);
    let html = reconciliation_report::render_html(&keyed).unwrap();
    assert!(html.contains(&format!(
        "<p class='notice'>{}</p>",
        hint("closing", "18.00")
    )));
    // 120 keyed as 138 leaves -18.00.
    assert_eq!(
        hints(&processor(&TempDir::new(), "138")),
        [hint("closing", "-18.00")]
    );
    // A difference of 1.00 or of 0.10 is no multiple of 9 cents.
    for closing in ["119", "119.90"] {
        let result = processor(&TempDir::new(), closing);
        assert!(result.at("status").is_str("BLOCKED"));
        assert!(hints(&result).is_empty(), "{closing}");
    }
    // Both balances wrong: each difference is judged alone.
    let temp = TempDir::new();
    let mut config = config(&temp, "");
    config.transactions =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/clearing-processor.csv");
    config.opening_balance = "0.09".into();
    config.closing_balance = "120".into();
    let result = reconciliation::reconcile(&config).unwrap();
    assert_eq!(
        hints(&result),
        [hint("opening", "-0.09"), hint("closing", "0.09")]
    );
}

fn suggestion_id_lists(pack: &Json) -> Vec<Vec<String>> {
    pack.at("suggestions")
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            g.at("ids")
                .as_array()
                .unwrap()
                .iter()
                .map(|id| id.as_pystr().unwrap().to_utf8().unwrap())
                .collect()
        })
        .collect()
}

fn tx_config(temp: &TempDir, body: &str) -> reconciliation::ReconcileConfig {
    let tx = temp.join("tx.csv");
    fs::write(
        &tx,
        format!("{}\n{body}", reconciliation::COLUMNS.join(",")),
    )
    .unwrap();
    reconciliation::ReconcileConfig {
        tenant: "T".into(),
        account_id: "A".into(),
        currency: "AUD".into(),
        period_start: "2026-09-01".into(),
        period_end: "2026-09-30".into(),
        transactions: tx,
        opening_balance: "0.00".into(),
        closing_balance: "0.00".into(),
        opening_items: None,
        decisions: None,
        decisions_escaped: false,
    }
}

fn round_trip_suggestions(
    temp: &TempDir,
    cfg: &mut reconciliation::ReconcileConfig,
    pack: &Json,
) -> (Vec<u8>, Json) {
    use monthly_close_control_plane::reconciliation_report;
    let files = reconciliation_report::rendered(pack).unwrap();
    let sugg_csv = files
        .iter()
        .find(|(file, _)| file == "suggestions.csv")
        .unwrap()
        .1
        .clone();
    let csv_path = temp.join("suggestions.csv");
    fs::write(&csv_path, &sugg_csv).unwrap();
    cfg.decisions = Some(csv_path);
    cfg.decisions_escaped = true;
    (sugg_csv, reconciliation::reconcile(cfg).unwrap())
}

fn unit_debit_rows(anchor_credit: &str, count: usize) -> String {
    let mut s = format!("T,A,AUD,P1,2026-09-01,X,test,0.00,{anchor_credit}\n");
    for i in 2..=(count + 1) {
        s.push_str(&format!("T,A,AUD,P{i},2026-09-01,X,test,1.00,0.00\n"));
    }
    s
}

type SubgroupCase = (&'static str, String, Option<(usize, usize, bool)>);

fn subgroup_cases() -> Vec<SubgroupCase> {
    let mut cases = vec![
        ("positive", "T,A,AUD,P1,2026-09-01,X,test,0.00,100.00\nT,A,AUD,P2,2026-09-01,X,test,60.00,0.00\nT,A,AUD,P3,2026-09-01,X,test,40.00,0.00\n".to_string(), Some((3, 1, false))),
        ("residual", "T,A,AUD,P1,2026-09-01,X,test,0.00,100.00\nT,A,AUD,P2,2026-09-01,X,test,60.00,0.00\nT,A,AUD,P3,2026-09-01,X,test,40.00,0.00\nT,A,AUD,P4,2026-09-01,X,test,11.00,0.00\n".to_string(), Some((4, 1, false))),
        ("reversed", "T,A,AUD,P4,2026-09-01,X,test,11.00,0.00\nT,A,AUD,P3,2026-09-01,X,test,40.00,0.00\nT,A,AUD,P2,2026-09-01,X,test,60.00,0.00\nT,A,AUD,P1,2026-09-01,X,test,0.00,100.00\n".to_string(), Some((4, 1, false))),
        ("ambiguous", "T,A,AUD,P1,2026-09-01,X,test,0.00,100.00\nT,A,AUD,P2,2026-09-01,X,test,60.00,0.00\nT,A,AUD,P3,2026-09-01,X,test,40.00,0.00\nT,A,AUD,P4,2026-09-01,X,test,40.00,0.00\n".to_string(), Some((4, 2, false))),
        ("nomatch", "T,A,AUD,P1,2026-09-01,X,test,0.00,100.00\nT,A,AUD,P2,2026-09-01,X,test,60.00,0.00\nT,A,AUD,P3,2026-09-01,X,test,41.00,0.00\nT,A,AUD,P4,2026-09-01,X,test,11.00,0.00\n".to_string(), Some((4, 0, false))),
        ("distinct", "T,A,AUD,P1,2026-09-01,X,test,0.00,100.00\nT,A,AUD,P2,2026-09-01,X,test,60.00,0.00\nT,A,AUD,P3,2026-09-01,X,test,40.00,0.00\nT,A,AUD,P4,2026-09-01,Y,test,11.00,0.00\n".to_string(), Some((4, 1, false))),
        ("missing", "T,A,AUD,P1,2026-09-01,,test,0.00,100.00\nT,A,AUD,P2,2026-09-01,,test,60.00,0.00\nT,A,AUD,P3,2026-09-01,,test,40.00,0.00\n".to_string(), Some((3, 0, false))),
    ];
    cases.extend(boundary_subgroup_cases());
    cases
}

fn boundary_subgroup_cases() -> Vec<SubgroupCase> {
    vec![
        ("tenant", "T,A,AUD,P1,2026-09-01,X,test,0.00,100.00\nT,A,AUD,P2,2026-09-01,X,test,60.00,0.00\nU,A,AUD,P3,2026-09-01,X,test,40.00,0.00\n".to_string(), None),
        ("currency", "T,A,AUD,P1,2026-09-01,X,test,0.00,100.00\nT,A,AUD,P2,2026-09-01,X,test,60.00,0.00\nT,A,USD,P3,2026-09-01,X,test,40.00,0.00\n".to_string(), None),
        ("disjoint", "T,A,AUD,P1,2026-09-01,X,test,0.00,100.00\nT,A,AUD,P2,2026-09-01,X,test,100.00,0.00\nT,A,AUD,P3,2026-09-01,X,test,0.00,60.00\nT,A,AUD,P4,2026-09-01,X,test,60.00,0.00\n".to_string(), Some((4, 1, false))),
        ("twenty", unit_debit_rows("19.00", 19), Some((20, 1, false))),
        ("twentyone", unit_debit_rows("20.00", 20), Some((21, 0, false))),
        ("highmultiplicity", unit_debit_rows("10.00", 19), Some((20, 64, true))),
    ]
}

fn assert_subgroup_case(name: &str, body: &str, expected: Option<(usize, usize, bool)>) {
    let temp = TempDir::new();
    let mut cfg = tx_config(&temp, body);
    let Some((out_len, sugg_len, truncated)) = expected else {
        assert!(reconciliation::reconcile(&cfg).is_err(), "{name}");
        return;
    };
    let pack = reconciliation::reconcile(&cfg).unwrap();
    assert_eq!(
        pack.at("outstanding").as_array().unwrap().len(),
        out_len,
        "{name} never clears"
    );
    let ids = suggestion_id_lists(&pack);
    assert_eq!(ids.len(), sugg_len, "{name} suggestions");
    assert_eq!(
        pack.get("suggestions_truncated")
            .is_some_and(|v| v.as_bool() == Some(true)),
        truncated,
        "{name} truncated"
    );
    match name {
        "residual" | "reversed" => assert_eq!(ids, vec![vec!["P1", "P2", "P3"]], "{name}"),
        "ambiguous" => {
            assert_eq!(
                ids,
                vec![vec!["P1", "P2", "P3"], vec!["P1", "P2", "P4"]],
                "{name}"
            );
        }
        _ => {}
    }
    let (sugg_csv, round_trip) = round_trip_suggestions(&temp, &mut cfg, &pack);
    let text = std::str::from_utf8(&sugg_csv).unwrap();
    if name == "residual" || name == "reversed" {
        assert!(text.contains("P1") && text.contains("P2") && text.contains("P3"));
        assert!(!text.contains("P4"));
    }
    if name == "ambiguous" || name == "highmultiplicity" {
        // Overlapping competing alternatives are omitted from suggestions.csv
        // so reusing it with --decisions never fails on duplicate IDs.
        assert_eq!(text.lines().count(), 1, "{name}: {text}");
    }
    assert_eq!(
        round_trip.at("outstanding").as_array().unwrap().len(),
        out_len,
        "{name} round-trip"
    );
}

#[test]
fn exact_subgroup_suggestions_cover_all_13_cases_and_round_trip_csv() {
    for (name, body, expected) in subgroup_cases() {
        assert_subgroup_case(name, &body, expected);
    }
}

fn placed_order_body(j: usize, k: usize) -> (String, Vec<String>) {
    let mut body = String::from("T,A,AUD,ANCHOR,2026-09-01,X,test,0.00,1000.00\n");
    let mut expected = vec!["ANCHOR".to_string()];
    for pos in 0..13usize {
        let id = format!("D{pos:02}");
        let amt = if pos == j {
            expected.push(id.clone());
            "600.00"
        } else if pos == k {
            expected.push(id.clone());
            "400.00"
        } else {
            "10.00"
        };
        body.push_str(&format!("T,A,AUD,{id},2026-09-01,X,test,{amt},0.00\n"));
    }
    expected.sort();
    (body, expected)
}

fn repeated_control_body(count: usize, amt: &str) -> (String, Vec<String>) {
    let mut body = String::from("T,A,AUD,ANCHOR,2026-09-01,X,test,0.00,1000.00\n");
    let mut expected = vec!["ANCHOR".to_string()];
    for i in 1..=count {
        let id = format!("C{i}");
        expected.push(id.clone());
        body.push_str(&format!("T,A,AUD,{id},2026-09-01,X,test,{amt},0.00\n"));
    }
    expected.sort();
    (body, expected)
}

#[test]
fn exact_subgroup_finds_600_and_400_in_all_156_orders_and_keeps_controls() {
    // All 13 * 12 = 156 ordered placements of 600 and 400 with 11 residuals of 10.
    let mut matched = 0usize;
    for j in 0..13usize {
        for k in (0..13usize).filter(|&k| k != j) {
            let (body, expected) = placed_order_body(j, k);
            let temp = TempDir::new();
            let mut cfg = tx_config(&temp, &body);
            let pack = reconciliation::reconcile(&cfg).unwrap();
            assert_eq!(pack.at("outstanding").as_array().unwrap().len(), 14);
            assert_eq!(suggestion_id_lists(&pack), vec![expected]);
            assert!(pack.get("suggestions_truncated").is_none());
            let (_, rt) = round_trip_suggestions(&temp, &mut cfg, &pack);
            assert_eq!(rt.at("outstanding").as_array().unwrap().len(), 14);
            matched += 1;
        }
    }
    assert_eq!(matched, 156);
    for (label, count, amt) in [
        ("four-250", 4usize, "250.00"),
        ("five-200", 5usize, "200.00"),
    ] {
        let (body, expected) = repeated_control_body(count, amt);
        let temp = TempDir::new();
        let mut cfg = tx_config(&temp, &body);
        let pack = reconciliation::reconcile(&cfg).unwrap();
        assert_eq!(pack.at("outstanding").as_array().unwrap().len(), count + 1);
        assert_eq!(suggestion_id_lists(&pack), vec![expected], "{label}");
        let (_, rt) = round_trip_suggestions(&temp, &mut cfg, &pack);
        assert_eq!(
            rt.at("outstanding").as_array().unwrap().len(),
            count + 1,
            "{label}"
        );
    }
}
