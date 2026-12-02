//! Environment-switch parsing for `victory-hle` (AGENTS.md rule 2):
//! an unset variable uses its default; a set value that does not parse stops
//! the start instead of silently falling back to the default.

use std::env::VarError;
use std::fmt::Display;

/// Reads `name` from the environment and parses its trimmed text with `parse`.
/// Returns `default` when `name` is unset; panics naming the variable and bad
/// value when it is non-UTF-8 or fails `parse` (AGENTS.md rule 2).
pub(crate) fn parse_or<T, E: Display>(
    name: &str,
    default: T,
    parse: impl FnOnce(&str) -> Result<T, E>,
) -> T {
    parse_var(name, std::env::var(name), default, parse)
}

/// Core of [`parse_or`], taking an already-read `std::env::var` result so unit
/// tests exercise the production parsing and error paths directly.
pub(crate) fn parse_var<T, E: Display>(
    name: &str,
    raw: Result<String, VarError>,
    default: T,
    parse: impl FnOnce(&str) -> Result<T, E>,
) -> T {
    match raw {
        Err(VarError::NotPresent) => default,
        Err(VarError::NotUnicode(value)) => panic!("{name}: invalid UTF-8 value {value:?}"),
        Ok(value) => match parse(value.trim()) {
            Ok(parsed) => parsed,
            Err(err) => panic!("{name}: invalid value {value:?}: {err}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_returns_default() {
        assert_eq!(
            parse_var(
                "VICTORY_TEST_SWITCH",
                Err(VarError::NotPresent),
                12u32,
                str::parse
            ),
            12
        );
    }

    #[test]
    fn trimmed_valid_value_parses() {
        assert_eq!(
            parse_var(
                "VICTORY_TEST_SWITCH",
                Ok("  42 \n".into()),
                12u32,
                str::parse
            ),
            42
        );
    }

    #[test]
    #[should_panic(expected = "VICTORY_TEST_SWITCH")]
    fn invalid_value_panics() {
        let _ = parse_var(
            "VICTORY_TEST_SWITCH",
            Ok("not-a-number".into()),
            12u32,
            str::parse,
        );
    }

    #[test]
    #[should_panic(expected = "VICTORY_TEST_SWITCH")]
    fn empty_value_panics() {
        let _ = parse_var("VICTORY_TEST_SWITCH", Ok("   ".into()), 12u32, str::parse);
    }

    #[cfg(windows)]
    #[test]
    #[should_panic(expected = "VICTORY_TEST_SWITCH")]
    fn non_utf8_value_panics() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let bad = OsString::from_wide(&[0xD800]);
        let _ = parse_var(
            "VICTORY_TEST_SWITCH",
            Err(VarError::NotUnicode(bad)),
            12u32,
            str::parse,
        );
    }
}
