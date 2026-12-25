//! The chart tokenprobe provides, as the tests name its accounts, and a rules
//! file that gives them.

use tokenprobe::domain::chart::Chart;

fn read() -> Chart {
    tokenprobe::infra::chart_file::provided().expect("a chart")
}

/// The id of the chart.
pub fn chart() -> String {
    read().id().to_string()
}

/// The id of the account named `name`.
pub fn account(name: &str) -> String {
    read()
        .accounts()
        .find(|account| account.name().as_str() == name)
        .unwrap_or_else(|| panic!("no account {name}"))
        .id()
        .to_string()
}

/// A rules file named `id`, each row a condition as JSON and the name of the
/// account it gives.
pub fn rules(id: &str, rows: &[(&str, &str)]) -> String {
    let rows: Vec<String> = rows
        .iter()
        .map(|(when, name)| format!(r#"{{"when": {when}, "account": "{}"}}"#, account(name)))
        .collect();
    format!(
        r#"{{"v": 2, "id": "{id}", "version": "1", "date": "2026-12-13", "chart": "{}", "rules": [{}]}}"#,
        chart(),
        rows.join(", ")
    )
}
