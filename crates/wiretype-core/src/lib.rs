use serde::{Deserialize, Serialize};

mod engine;

pub use engine::{
    CandidateSource, DisplayCandidate, EngineEvent, EngineSession, EngineSettings, EngineUpdate,
    InputMode, Key, KeyEvent, KeyModifiers, PreeditSnapshot, PunctuationMode,
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ScriptMode {
    #[default]
    Simplified,
    Traditional,
    All,
}

impl ScriptMode {
    pub fn allows(self, script_class: &str) -> bool {
        match self {
            Self::All => true,
            Self::Simplified => matches!(script_class, "common" | "simplified" | "ambiguous"),
            Self::Traditional => matches!(script_class, "common" | "traditional" | "ambiguous"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct QueryCandidate {
    pub stable_id: usize,
    pub text: String,
    pub code: String,
    pub initials_length: usize,
    pub kind: String,
    pub frequency: i64,
    pub tier: String,
    pub script_class: String,
    pub source: String,
    pub is_primary: bool,
    pub match_cost: u32,
    pub explanation: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct QueryOptions {
    pub limit: usize,
    pub script_mode: ScriptMode,
    pub include_extended: bool,
    pub include_proper_names: bool,
    pub personalize: bool,
    /// When set, only candidates whose leading sound-initial segment has this
    /// exact length may participate in the result set.
    #[serde(default)]
    pub required_initials_length: Option<usize>,
}

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            limit: 10,
            script_mode: ScriptMode::Simplified,
            include_extended: false,
            include_proper_names: false,
            personalize: true,
            required_initials_length: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct QueryResult {
    pub candidate: QueryCandidate,
    /// Number of code letters skipped by relaxed phrase-shape matching.
    /// Exact code prefixes always have a zero skip cost.
    #[serde(default)]
    pub skip_cost: usize,
    pub wildcard_cost: u32,
    pub remaining_code_length: usize,
    pub segment_rank: u8,
    /// Ephemeral score supplied by the personalization layer. It lets the
    /// engine keep explicit user preference ahead of contextual evidence.
    #[serde(default, skip_serializing)]
    pub personalization_score: i64,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RankKey {
    pub skip_cost: usize,
    pub wildcard_cost: u32,
    pub match_cost: u32,
    pub tier_rank: u8,
    pub negative_adjusted_frequency: i64,
    pub segment_rank: u8,
    pub remaining_code_length: usize,
    pub stable_id: usize,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct QueryMatch {
    pub skip_cost: usize,
    pub wildcard_cost: u32,
}

pub fn tier_rank(tier: &str) -> u8 {
    match tier {
        "single" | "core" | "user" => 0,
        "proper-name" => 2,
        "extended" => 3,
        _ => 4,
    }
}

pub fn segment_rank(query_length: usize, initials_length: usize) -> u8 {
    if query_length == initials_length {
        0
    } else if query_length > initials_length {
        1
    } else {
        2
    }
}

pub fn adjusted_frequency(frequency: i64, segment_rank: u8) -> i64 {
    let multiplier = match segment_rank {
        0 => 115,
        1 => 100,
        _ => 85,
    };
    frequency.saturating_mul(multiplier) / 100
}

pub fn query_match_cost(query: &str, code: &str) -> Option<u32> {
    if query.len() > code.len() || !query.is_ascii() || !code.is_ascii() {
        return None;
    }
    let mut wildcard_cost = 0;
    for (expected, actual) in query.bytes().zip(code.bytes()) {
        if expected == actual {
            continue;
        }
        if expected == b'u' {
            wildcard_cost += 1;
            continue;
        }
        return None;
    }
    Some(wildcard_cost)
}

/// Matches a query against a candidate code.
///
/// Exact prefixes retain their existing behavior. For multi-character phrases,
/// once the complete sound-initial segment has been entered, subsequent query
/// letters may skip shape-code letters while preserving their order.
pub fn query_match(query: &str, code: &str, initials_length: usize) -> Option<QueryMatch> {
    if let Some(wildcard_cost) = query_match_cost(query, code) {
        return Some(QueryMatch {
            skip_cost: 0,
            wildcard_cost,
        });
    }
    if query.len() > code.len()
        || !query.is_ascii()
        || !code.is_ascii()
        || initials_length < 2
        || query.len() <= initials_length
        || initials_length > code.len()
    {
        return None;
    }

    let mut wildcard_cost = query_match_cost(&query[..initials_length], &code[..initials_length])?;
    let mut code_suffix = code[initials_length..].bytes();
    let mut skip_cost = 0;
    for expected in query[initials_length..].bytes() {
        loop {
            let actual = code_suffix.next()?;
            if expected == actual {
                break;
            }
            if expected == b'u' {
                wildcard_cost += 1;
                break;
            }
            skip_cost += 1;
        }
    }
    Some(QueryMatch {
        skip_cost,
        wildcard_cost,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_u_costs_less_than_expansion() {
        assert_eq!(query_match_cost("yu", "yue"), Some(0));
        assert_eq!(query_match_cost("yu", "yae"), Some(1));
    }

    #[test]
    fn u_matches_one_position_only() {
        assert_eq!(query_match_cost("ury", "mry"), Some(1));
        assert_eq!(query_match_cost("uy", "mry"), None);
    }

    #[test]
    fn phrase_shape_suffix_can_skip_letters_in_order() {
        assert_eq!(
            query_match("wtm", "wtmskyrp", 2),
            Some(QueryMatch {
                skip_cost: 0,
                wildcard_cost: 0,
            })
        );
        assert_eq!(
            query_match("wtk", "wtmskyrp", 2),
            Some(QueryMatch {
                skip_cost: 2,
                wildcard_cost: 0,
            })
        );
        assert_eq!(
            query_match("wtrp", "wtmskyrp", 2),
            Some(QueryMatch {
                skip_cost: 4,
                wildcard_cost: 0,
            })
        );
        assert_eq!(query_match("wtpk", "wtmskyrp", 2), None);
    }

    #[test]
    fn relaxed_matching_requires_a_complete_multi_character_initials_segment() {
        assert_eq!(query_match("wk", "wtmskyrp", 2), None);
        assert_eq!(query_match("mk", "msk", 1), None);
    }
}
