//! What is known of Claude Code and stands in none of what it writes.

use std::collections::BTreeSet;

use tokenprobe_core::domain::words::Purpose;

/// The purposes of the calls Claude Code does not write in its session records, as measured with it.
/// A purpose not listed is taken for one it writes, so that a new one is seen as missing.
const NOT_IN_RECORDS: [&str; 3] = ["generate_session_title", "agent_summary", "compact"];

/// Whether Claude Code writes no record of the calls for this purpose.
pub fn is_never_recorded(purpose: &Purpose) -> bool {
    NOT_IN_RECORDS.contains(&purpose.as_str())
}

/// The purposes of the calls it writes no record of: those it makes around the work, whose accounts
/// an agent is not offered.
pub fn never_recorded() -> BTreeSet<Purpose> {
    // Each is a word, which a test asks.
    NOT_IN_RECORDS
        .iter()
        .filter_map(|purpose| Purpose::new(purpose).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_purpose_with_no_record_is_a_word() {
        let all = never_recorded();
        assert_eq!(all.len(), NOT_IN_RECORDS.len());
        assert!(all.iter().all(is_never_recorded));
        assert!(!is_never_recorded(
            &Purpose::new("repl_main_thread").expect("a word")
        ));
    }
}
