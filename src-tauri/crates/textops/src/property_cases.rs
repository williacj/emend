// ABOUTME: Case count for property tests that set their own: `PROPTEST_CASES` may raise it, never lower it.
// ABOUTME: Test-only, and compiled into both `textops` and the app crate (test-plan §8b).

use proptest::test_runner::Config;

/// The config for a property test that runs `source_cases` cases unless a run asks for more.
/// `ProptestConfig::with_cases` would ignore `PROPTEST_CASES`, so the daily run could not raise it.
pub(crate) fn property_config(source_cases: u32) -> Config {
    let from_environment = Config::default();
    let requested = std::env::var_os("PROPTEST_CASES").map(|_| from_environment.cases);
    Config {
        cases: case_count(source_cases, requested),
        ..from_environment
    }
}

fn case_count(source_cases: u32, requested: Option<u32>) -> u32 {
    requested.map_or(source_cases, |cases| cases.max(source_cases))
}

#[cfg(test)]
mod tests {
    use super::case_count;

    #[test]
    fn property_case_count_is_raised_by_a_request_and_never_lowered() {
        assert_eq!(case_count(512, None), 512);
        assert_eq!(case_count(128, None), 128);
        assert_eq!(case_count(512, Some(10_000)), 10_000);
        assert_eq!(case_count(128, Some(10_000)), 10_000);
        assert_eq!(case_count(512, Some(16)), 512);
    }
}
