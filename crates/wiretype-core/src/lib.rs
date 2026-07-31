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
    pub wildcard_cost: u32,
    pub match_cost: u32,
    pub tier_rank: u8,
    pub negative_adjusted_frequency: i64,
    pub segment_rank: u8,
    pub remaining_code_length: usize,
    pub stable_id: usize,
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
}
