//! Caveman-mode response-style preambles injected into agent prompts.
//!
//! See `docs/design/prompt-assembly.md` for the injection slot and
//! `docs/design/backend.md` for the typed `caveman` field convention.

use std::fmt;

/// Response-style intensity injected as a preamble before `## Output Signals`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CavemanLevel {
    Lite,
    Full,
    Ultra,
    WenyanLite,
    WenyanFull,
    WenyanUltra,
}

/// Error returned when a caveman level string fails to parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseCavemanError {
    pub value: String,
}

impl fmt::Display for ParseCavemanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid caveman level '{}'", self.value)
    }
}

impl std::error::Error for ParseCavemanError {}

impl CavemanLevel {
    /// Parse a user-supplied level string.
    ///
    /// Case-insensitive. The reserved sentinel `off` returns `Ok(None)` so a
    /// step can disable a global default without setting an actual level.
    pub fn parse(s: &str) -> Result<Option<Self>, ParseCavemanError> {
        let lower = s.trim().to_ascii_lowercase();
        match lower.as_str() {
            "off" => Ok(None),
            "lite" => Ok(Some(Self::Lite)),
            "full" => Ok(Some(Self::Full)),
            "ultra" => Ok(Some(Self::Ultra)),
            "wenyan-lite" => Ok(Some(Self::WenyanLite)),
            "wenyan-full" => Ok(Some(Self::WenyanFull)),
            "wenyan-ultra" => Ok(Some(Self::WenyanUltra)),
            _ => Err(ParseCavemanError {
                value: s.to_string(),
            }),
        }
    }
}

const LITE_BODY: &str = include_str!("../../assets/skills/caveman/lite.md");
const FULL_BODY: &str = include_str!("../../assets/skills/caveman/full.md");
const ULTRA_BODY: &str = include_str!("../../assets/skills/caveman/ultra.md");
const WENYAN_LITE_BODY: &str = include_str!("../../assets/skills/caveman/wenyan-lite.md");
const WENYAN_FULL_BODY: &str = include_str!("../../assets/skills/caveman/wenyan-full.md");
const WENYAN_ULTRA_BODY: &str = include_str!("../../assets/skills/caveman/wenyan-ultra.md");

/// Signal-preservation guard appended to every level preamble. Kept as a
/// single constant so one edit covers all six files.
pub const SIGNAL_GUARD: &str = "Output signals (e.g. PASS, FAIL, LOOP_COMPLETE) MUST appear verbatim on their own line, unchanged — do not abbreviate, translate, or stylise them. Code blocks, error messages, and file paths must also be preserved exactly.";

/// Build the full preamble for a level: the level-specific body followed by
/// the shared signal-preservation guard.
pub fn preamble_for(level: CavemanLevel) -> String {
    let body = match level {
        CavemanLevel::Lite => LITE_BODY,
        CavemanLevel::Full => FULL_BODY,
        CavemanLevel::Ultra => ULTRA_BODY,
        CavemanLevel::WenyanLite => WENYAN_LITE_BODY,
        CavemanLevel::WenyanFull => WENYAN_FULL_BODY,
        CavemanLevel::WenyanUltra => WENYAN_ULTRA_BODY,
    };
    format!("{}\n\n{}", body.trim_end(), SIGNAL_GUARD)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_all_levels() {
        assert_eq!(
            CavemanLevel::parse("lite").unwrap(),
            Some(CavemanLevel::Lite)
        );
        assert_eq!(
            CavemanLevel::parse("full").unwrap(),
            Some(CavemanLevel::Full)
        );
        assert_eq!(
            CavemanLevel::parse("ultra").unwrap(),
            Some(CavemanLevel::Ultra)
        );
        assert_eq!(
            CavemanLevel::parse("wenyan-lite").unwrap(),
            Some(CavemanLevel::WenyanLite)
        );
        assert_eq!(
            CavemanLevel::parse("wenyan-full").unwrap(),
            Some(CavemanLevel::WenyanFull)
        );
        assert_eq!(
            CavemanLevel::parse("wenyan-ultra").unwrap(),
            Some(CavemanLevel::WenyanUltra)
        );
    }

    #[test]
    fn off_parses_to_none() {
        assert_eq!(CavemanLevel::parse("off").unwrap(), None);
        assert_eq!(CavemanLevel::parse("OFF").unwrap(), None);
    }

    #[test]
    fn parse_is_case_insensitive() {
        assert_eq!(
            CavemanLevel::parse("FULL").unwrap(),
            Some(CavemanLevel::Full)
        );
        assert_eq!(
            CavemanLevel::parse("Wenyan-Ultra").unwrap(),
            Some(CavemanLevel::WenyanUltra)
        );
    }

    #[test]
    fn parse_trims_whitespace() {
        assert_eq!(
            CavemanLevel::parse("  lite  ").unwrap(),
            Some(CavemanLevel::Lite)
        );
    }

    #[test]
    fn parse_rejects_invalid() {
        assert!(CavemanLevel::parse("").is_err());
        assert!(CavemanLevel::parse("bogus").is_err());
        assert!(CavemanLevel::parse("wenyan").is_err());
        let err = CavemanLevel::parse("foo").unwrap_err();
        assert_eq!(err.value, "foo");
    }

    #[test]
    fn preamble_contains_signal_guard_for_every_level() {
        for level in [
            CavemanLevel::Lite,
            CavemanLevel::Full,
            CavemanLevel::Ultra,
            CavemanLevel::WenyanLite,
            CavemanLevel::WenyanFull,
            CavemanLevel::WenyanUltra,
        ] {
            let p = preamble_for(level);
            assert!(
                p.contains(SIGNAL_GUARD),
                "level {:?} missing SIGNAL_GUARD",
                level
            );
            assert!(!p.is_empty());
        }
    }

    // Persistence directive is the main reason drift returns mid-response.
    // Every level asset must carry the "ACTIVE EVERY RESPONSE" clause so the
    // LLM is pressured to hold the style through long agent bodies.
    #[test]
    fn each_preamble_contains_persistence_directive() {
        for level in [
            CavemanLevel::Lite,
            CavemanLevel::Full,
            CavemanLevel::Ultra,
            CavemanLevel::WenyanLite,
            CavemanLevel::WenyanFull,
            CavemanLevel::WenyanUltra,
        ] {
            let p = preamble_for(level);
            assert!(
                p.contains("ACTIVE EVERY RESPONSE"),
                "level {:?} missing persistence directive",
                level
            );
        }
    }

    // Agents in this repo write commits, PR bodies, and handoff files. Those
    // outputs should stay in normal English — the preamble must call that out
    // explicitly or agents will caveman-ify commit messages and PR bodies.
    #[test]
    fn each_preamble_exempts_commits() {
        for level in [
            CavemanLevel::Lite,
            CavemanLevel::Full,
            CavemanLevel::Ultra,
            CavemanLevel::WenyanLite,
            CavemanLevel::WenyanFull,
            CavemanLevel::WenyanUltra,
        ] {
            let p = preamble_for(level);
            assert!(
                p.contains("commit"),
                "level {:?} missing commit/PR exemption",
                level
            );
        }
    }

    // Not/Yes rewrite anchors the target starting token. Without it, LLMs
    // default to polite filler openers. Every level carries one so the first
    // few tokens of each response are already in-style.
    #[test]
    fn each_preamble_contains_not_yes_anchor() {
        for level in [
            CavemanLevel::Lite,
            CavemanLevel::Full,
            CavemanLevel::Ultra,
            CavemanLevel::WenyanLite,
            CavemanLevel::WenyanFull,
            CavemanLevel::WenyanUltra,
        ] {
            let p = preamble_for(level);
            assert!(
                p.contains("Not:") && p.contains("Yes:"),
                "level {:?} missing Not/Yes anchor",
                level
            );
        }
    }

    // Guards against include_str! path typos silently embedding the wrong file.
    #[test]
    fn each_preamble_contains_distinguishing_token() {
        assert!(preamble_for(CavemanLevel::Lite).contains("full sentences"));
        assert!(preamble_for(CavemanLevel::Full).contains("smart caveman"));
        assert!(preamble_for(CavemanLevel::Ultra).contains("Abbreviate"));
        // Classical Chinese characters for wenyan variants.
        assert!(preamble_for(CavemanLevel::WenyanLite).contains('之'));
        assert!(preamble_for(CavemanLevel::WenyanFull).contains("文言文"));
        assert!(preamble_for(CavemanLevel::WenyanUltra).contains("極簡"));
    }
}
