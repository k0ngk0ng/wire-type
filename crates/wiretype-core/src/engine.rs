use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

use crate::{QueryCandidate, QueryOptions, QueryResult, ScriptMode, tier_rank};

const SURROUNDING_TEXT_LIMIT: usize = 32;
const CONTEXT_SUFFIX_LIMIT: usize = 4;
const CONTEXT_QUERY_EXPANSION: usize = 2;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InputMode {
    #[default]
    Chinese,
    Direct,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PunctuationMode {
    #[default]
    Chinese,
    Ascii,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct EngineSettings {
    pub page_size: usize,
    pub maximum_candidates: usize,
    pub script_mode: ScriptMode,
    pub include_extended: bool,
    pub include_proper_names: bool,
    pub punctuation_mode: PunctuationMode,
    pub learning_enabled: bool,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            page_size: 9,
            maximum_candidates: 90,
            script_mode: ScriptMode::Simplified,
            include_extended: false,
            include_proper_names: false,
            punctuation_mode: PunctuationMode::Chinese,
            learning_enabled: true,
        }
    }
}

impl EngineSettings {
    pub fn normalized(mut self) -> Self {
        self.page_size = self.page_size.clamp(1, 10);
        self.maximum_candidates = self.maximum_candidates.max(self.page_size).min(1_000);
        self
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub command: bool,
    pub caps_lock: bool,
}

impl KeyModifiers {
    fn has_shortcut_modifier(self) -> bool {
        self.control || self.alt || self.command
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Key {
    Character(char),
    Boundary,
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    Up,
    Down,
    PageUp,
    PageDown,
    Escape,
    Space,
    Enter,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct KeyEvent {
    pub key: Key,
    #[serde(default)]
    pub modifiers: KeyModifiers,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum EngineEvent {
    Key { event: KeyEvent },
    SelectCandidate { index: usize },
    ChangePage { delta: i32 },
    MoveCaret { delta: i32 },
    Commit,
    CommitRaw,
    Cancel,
    FocusIn,
    FocusOut,
    SetInputMode { mode: InputMode },
    ToggleInputMode,
    SetSettings { settings: EngineSettings },
    SetSurroundingText { text: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PreeditSnapshot {
    pub text: String,
    pub caret: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DisplayCandidate {
    pub absolute_index: usize,
    pub text: String,
    pub code: String,
    pub annotation: String,
    pub is_primary: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EngineUpdate {
    pub handled: bool,
    pub preedit: PreeditSnapshot,
    pub candidates: Vec<DisplayCandidate>,
    pub highlighted_index: Option<usize>,
    pub page_index: usize,
    pub page_count: usize,
    pub total_candidates: usize,
    pub commit_text: Option<String>,
    pub composition_visible: bool,
    pub candidate_window_visible: bool,
    pub input_mode: InputMode,
    pub punctuation_mode: PunctuationMode,
}

pub trait CandidateSource {
    fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult>;

    fn candidates_for_text(&self, _text: &str) -> Vec<QueryCandidate> {
        Vec::new()
    }

    fn record_selection(&self, _query: &str, _candidate: &QueryCandidate) {}
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EngineSession {
    raw_input: String,
    caret: usize,
    selected_candidate: usize,
    current_page: usize,
    input_mode: InputMode,
    settings: EngineSettings,
    #[serde(skip)]
    surrounding_text: String,
    focused: bool,
    open_double_quote: bool,
    open_single_quote: bool,
    #[serde(skip)]
    candidates: Vec<QueryResult>,
}

impl Default for EngineSession {
    fn default() -> Self {
        Self::new(EngineSettings::default())
    }
}

impl EngineSession {
    pub fn new(settings: EngineSettings) -> Self {
        Self {
            raw_input: String::new(),
            caret: 0,
            selected_candidate: 0,
            current_page: 0,
            input_mode: InputMode::Chinese,
            settings: settings.normalized(),
            surrounding_text: String::new(),
            focused: false,
            open_double_quote: true,
            open_single_quote: true,
            candidates: Vec::new(),
        }
    }

    pub fn raw_input(&self) -> &str {
        &self.raw_input
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn input_mode(&self) -> InputMode {
        self.input_mode
    }

    pub fn settings(&self) -> EngineSettings {
        self.settings
    }

    /// Returns whether a key would be consumed without mutating composition or
    /// recording a user selection. Platform adapters use this for their
    /// key-test callbacks before delivering the real key event.
    pub fn would_handle_key(&self, event: KeyEvent) -> bool {
        if event.modifiers.has_shortcut_modifier() || self.input_mode == InputMode::Direct {
            return false;
        }

        match event.key {
            Key::Character(character) if character.is_ascii_alphabetic() => true,
            Key::Boundary => !self.raw_input.is_empty(),
            Key::Character(character) if character.is_ascii_digit() => {
                let digit = character.to_digit(10).unwrap_or(0) as usize;
                digit > 0
                    && !self.raw_input.is_empty()
                    && self.current_page * self.settings.page_size + digit - 1
                        < self.candidates.len()
            }
            Key::Character(character) if self.raw_input.is_empty() => {
                self.settings.punctuation_mode == PunctuationMode::Chinese
                    && is_mapped_punctuation(character)
            }
            Key::Character(_) => false,
            Key::Backspace => self.caret > 0,
            Key::Delete => self.caret < self.raw_input.len(),
            Key::Left => self.caret > 0,
            Key::Right => self.caret < self.raw_input.len(),
            Key::Home | Key::End | Key::Escape | Key::Enter => !self.raw_input.is_empty(),
            Key::Up => self.selected_candidate > 0 && !self.candidates.is_empty(),
            Key::Down => self.selected_candidate + 1 < self.candidates.len(),
            Key::PageUp => self.current_page > 0,
            Key::PageDown => {
                self.current_page + 1 < self.candidates.len().div_ceil(self.settings.page_size)
            }
            Key::Space => !self.candidates.is_empty(),
        }
    }

    pub fn handle_event(
        &mut self,
        event: EngineEvent,
        source: &(impl CandidateSource + ?Sized),
    ) -> EngineUpdate {
        let mut handled = true;
        let mut commit_text = None;
        match event {
            EngineEvent::Key { event } => {
                let outcome = self.handle_key(event, source);
                handled = outcome.handled;
                commit_text = outcome.commit_text;
            }
            EngineEvent::SelectCandidate { index } => {
                commit_text = self.commit_candidate(index, source);
                handled = commit_text.is_some();
            }
            EngineEvent::ChangePage { delta } => {
                handled = self.change_page(delta);
            }
            EngineEvent::MoveCaret { delta } => {
                handled = self.move_caret(delta);
                if handled {
                    self.refresh(source);
                }
            }
            EngineEvent::Commit => {
                commit_text = self.commit_selected(source);
                handled = commit_text.is_some();
            }
            EngineEvent::CommitRaw => {
                commit_text = self.commit_raw();
                handled = commit_text.is_some();
            }
            EngineEvent::Cancel => {
                handled = !self.raw_input.is_empty();
                self.clear_composition();
            }
            EngineEvent::FocusIn => {
                self.focused = true;
            }
            EngineEvent::FocusOut => {
                self.focused = false;
                self.clear_composition();
                self.surrounding_text.clear();
            }
            EngineEvent::SetInputMode { mode } => {
                if self.input_mode != mode {
                    self.clear_composition();
                    self.input_mode = mode;
                }
            }
            EngineEvent::ToggleInputMode => {
                self.clear_composition();
                self.input_mode = match self.input_mode {
                    InputMode::Chinese => InputMode::Direct,
                    InputMode::Direct => InputMode::Chinese,
                };
            }
            EngineEvent::SetSettings { settings } => {
                self.settings = settings.normalized();
                self.reset_selection();
                self.refresh(source);
            }
            EngineEvent::SetSurroundingText { text } => {
                self.surrounding_text = trailing_characters(&text, SURROUNDING_TEXT_LIMIT);
                self.reset_selection();
                self.refresh(source);
            }
        }
        if let Some(text) = commit_text.as_deref() {
            self.note_committed_text(text);
        }
        self.snapshot(handled, commit_text)
    }

    pub fn snapshot(&self, handled: bool, commit_text: Option<String>) -> EngineUpdate {
        let page_size = self.settings.page_size;
        let page_count = self.candidates.len().div_ceil(page_size);
        let page_index = self.current_page.min(page_count.saturating_sub(1));
        let page_start = page_index * page_size;
        let page_end = (page_start + page_size).min(self.candidates.len());
        let candidates = self.candidates[page_start..page_end]
            .iter()
            .enumerate()
            .map(|(relative_index, result)| DisplayCandidate {
                absolute_index: page_start + relative_index,
                text: result.candidate.text.clone(),
                code: result.candidate.code.clone(),
                annotation: candidate_annotation(result),
                is_primary: result.candidate.is_primary,
            })
            .collect();
        let highlighted_index = (!self.candidates.is_empty())
            .then_some(self.selected_candidate.saturating_sub(page_start))
            .filter(|index| *index < page_size && page_start + *index < page_end);
        let composition_visible = !self.raw_input.is_empty();
        EngineUpdate {
            handled,
            preedit: PreeditSnapshot {
                text: self.raw_input.clone(),
                caret: self.caret,
            },
            candidates,
            highlighted_index,
            page_index,
            page_count,
            total_candidates: self.candidates.len(),
            commit_text,
            composition_visible,
            candidate_window_visible: composition_visible && !self.candidates.is_empty(),
            input_mode: self.input_mode,
            punctuation_mode: self.settings.punctuation_mode,
        }
    }

    fn handle_key(
        &mut self,
        event: KeyEvent,
        source: &(impl CandidateSource + ?Sized),
    ) -> KeyOutcome {
        if event.modifiers.has_shortcut_modifier() {
            return KeyOutcome::unhandled();
        }
        if self.input_mode == InputMode::Direct {
            return KeyOutcome::unhandled();
        }

        match event.key {
            Key::Character(character) if character.is_ascii_alphabetic() => {
                self.raw_input
                    .insert(self.caret, character.to_ascii_lowercase());
                self.caret += 1;
                self.reset_selection();
                self.refresh(source);
                KeyOutcome::handled()
            }
            Key::Boundary => {
                if self.raw_input.is_empty() {
                    return KeyOutcome::unhandled();
                }
                let existing = self.raw_input.find('\'');
                let insertion = self.caret.saturating_sub(usize::from(
                    existing.is_some_and(|index| index < self.caret),
                ));
                if insertion == 0 {
                    return KeyOutcome::handled();
                }
                if let Some(index) = existing {
                    self.raw_input.remove(index);
                }
                self.raw_input.insert(insertion, '\'');
                self.caret = insertion + 1;
                self.reset_selection();
                self.refresh(source);
                KeyOutcome::handled()
            }
            Key::Character(character) if character.is_ascii_digit() => {
                let digit = character.to_digit(10).unwrap_or(0) as usize;
                if digit == 0 || self.raw_input.is_empty() {
                    KeyOutcome::unhandled()
                } else {
                    let page_start = self.current_page * self.settings.page_size;
                    let index = page_start + digit - 1;
                    match self.commit_candidate(index, source) {
                        Some(text) => KeyOutcome::commit(text),
                        None => KeyOutcome::unhandled(),
                    }
                }
            }
            Key::Character(character) if self.raw_input.is_empty() => {
                if self.settings.punctuation_mode == PunctuationMode::Chinese {
                    if let Some(mapped) = self.map_punctuation(character) {
                        return KeyOutcome::commit(mapped);
                    }
                }
                KeyOutcome::unhandled()
            }
            Key::Character(_) => KeyOutcome::unhandled(),
            Key::Backspace => {
                if self.caret == 0 {
                    return KeyOutcome::unhandled();
                }
                self.caret -= 1;
                self.raw_input.remove(self.caret);
                self.reset_selection();
                self.refresh(source);
                KeyOutcome::handled()
            }
            Key::Delete => {
                if self.caret >= self.raw_input.len() {
                    return KeyOutcome::unhandled();
                }
                self.raw_input.remove(self.caret);
                self.reset_selection();
                self.refresh(source);
                KeyOutcome::handled()
            }
            Key::Left => {
                if self.caret == 0 {
                    KeyOutcome::unhandled()
                } else {
                    self.caret -= 1;
                    KeyOutcome::handled()
                }
            }
            Key::Right => {
                if self.caret >= self.raw_input.len() {
                    KeyOutcome::unhandled()
                } else {
                    self.caret += 1;
                    KeyOutcome::handled()
                }
            }
            Key::Home => {
                if self.raw_input.is_empty() {
                    KeyOutcome::unhandled()
                } else {
                    self.caret = 0;
                    KeyOutcome::handled()
                }
            }
            Key::End => {
                if self.raw_input.is_empty() {
                    KeyOutcome::unhandled()
                } else {
                    self.caret = self.raw_input.len();
                    KeyOutcome::handled()
                }
            }
            Key::Up => {
                if self.selected_candidate == 0 || self.candidates.is_empty() {
                    KeyOutcome::unhandled()
                } else {
                    self.selected_candidate -= 1;
                    self.current_page = self.selected_candidate / self.settings.page_size;
                    KeyOutcome::handled()
                }
            }
            Key::Down => {
                if self.selected_candidate + 1 >= self.candidates.len() {
                    KeyOutcome::unhandled()
                } else {
                    self.selected_candidate += 1;
                    self.current_page = self.selected_candidate / self.settings.page_size;
                    KeyOutcome::handled()
                }
            }
            Key::PageUp => KeyOutcome {
                handled: self.change_page(-1),
                commit_text: None,
            },
            Key::PageDown => KeyOutcome {
                handled: self.change_page(1),
                commit_text: None,
            },
            Key::Escape => {
                if self.raw_input.is_empty() {
                    KeyOutcome::unhandled()
                } else {
                    self.clear_composition();
                    KeyOutcome::handled()
                }
            }
            Key::Space => match self.commit_selected(source) {
                Some(text) => KeyOutcome::commit(text),
                None => KeyOutcome::unhandled(),
            },
            Key::Enter => match self.commit_raw() {
                Some(text) => KeyOutcome::commit(text),
                None => KeyOutcome::unhandled(),
            },
        }
    }

    fn refresh(&mut self, source: &(impl CandidateSource + ?Sized)) {
        if self.raw_input.is_empty() {
            self.candidates.clear();
            self.caret = 0;
            self.reset_selection();
            return;
        }
        let (query, required_initials_length) = self.query_and_boundary();
        let context = trailing_han_context(&self.surrounding_text);
        let requested_limit = if context.is_empty() {
            self.settings.maximum_candidates
        } else {
            self.settings
                .maximum_candidates
                .saturating_mul(CONTEXT_QUERY_EXPANSION)
                .min(1_000)
        };
        self.candidates = source.query(
            &query,
            QueryOptions {
                limit: requested_limit,
                script_mode: self.settings.script_mode,
                include_extended: self.settings.include_extended,
                include_proper_names: self.settings.include_proper_names,
                personalize: self.settings.learning_enabled,
                required_initials_length,
            },
        );
        if !context.is_empty() {
            apply_context_ranking(
                &mut self.candidates,
                &context,
                source,
                self.settings,
                self.settings.maximum_candidates,
            );
        }
        self.clamp_selection();
    }

    fn commit_selected(&mut self, source: &(impl CandidateSource + ?Sized)) -> Option<String> {
        self.commit_candidate(self.selected_candidate, source)
    }

    fn commit_candidate(
        &mut self,
        index: usize,
        source: &(impl CandidateSource + ?Sized),
    ) -> Option<String> {
        let candidate = self.candidates.get(index)?.candidate.clone();
        if self.settings.learning_enabled {
            let (query, _) = self.query_and_boundary();
            source.record_selection(&query, &candidate);
        }
        let text = candidate.text;
        self.clear_composition();
        Some(text)
    }

    fn commit_raw(&mut self) -> Option<String> {
        if self.raw_input.is_empty() {
            return None;
        }
        let text = self
            .raw_input
            .bytes()
            .filter(|character| *character != b'\'')
            .map(char::from)
            .collect();
        self.clear_composition();
        Some(text)
    }

    fn move_caret(&mut self, delta: i32) -> bool {
        if self.raw_input.is_empty() {
            return false;
        }
        let next =
            (self.caret as i64 + i64::from(delta)).clamp(0, self.raw_input.len() as i64) as usize;
        if next == self.caret {
            return false;
        }
        self.caret = next;
        true
    }

    fn change_page(&mut self, delta: i32) -> bool {
        let page_count = self.candidates.len().div_ceil(self.settings.page_size);
        if page_count == 0 {
            return false;
        }
        let next = (self.current_page as i64 + i64::from(delta))
            .clamp(0, page_count.saturating_sub(1) as i64) as usize;
        if next == self.current_page {
            return false;
        }
        self.current_page = next;
        self.selected_candidate = next * self.settings.page_size;
        true
    }

    fn reset_selection(&mut self) {
        self.selected_candidate = 0;
        self.current_page = 0;
    }

    fn clamp_selection(&mut self) {
        if self.candidates.is_empty() {
            self.reset_selection();
            return;
        }
        self.selected_candidate = self.selected_candidate.min(self.candidates.len() - 1);
        self.current_page = self.selected_candidate / self.settings.page_size;
    }

    fn clear_composition(&mut self) {
        self.raw_input.clear();
        self.caret = 0;
        self.candidates.clear();
        self.reset_selection();
    }

    fn note_committed_text(&mut self, text: &str) {
        self.surrounding_text.push_str(text);
        self.surrounding_text = trailing_characters(&self.surrounding_text, SURROUNDING_TEXT_LIMIT);
    }

    fn query_and_boundary(&self) -> (String, Option<usize>) {
        let boundary = self.raw_input.find('\'');
        let query = self
            .raw_input
            .bytes()
            .filter(|character| *character != b'\'')
            .map(char::from)
            .collect();
        (query, boundary)
    }

    fn map_punctuation(&mut self, character: char) -> Option<String> {
        let output = match character {
            ',' => "，",
            '.' => "。",
            '?' => "？",
            '!' => "！",
            ';' => "；",
            ':' => "：",
            '(' => "（",
            ')' => "）",
            '[' => "【",
            ']' => "】",
            '<' => "《",
            '>' => "》",
            '\\' => "、",
            '"' => {
                let output = if self.open_double_quote { "“" } else { "”" };
                self.open_double_quote = !self.open_double_quote;
                output
            }
            '\'' => {
                let output = if self.open_single_quote { "‘" } else { "’" };
                self.open_single_quote = !self.open_single_quote;
                output
            }
            _ => return None,
        };
        Some(output.to_owned())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
struct ContextEvidence {
    suffix_length: usize,
    tier_quality: Reverse<u8>,
    is_primary: bool,
    frequency: i64,
}

fn apply_context_ranking(
    candidates: &mut Vec<QueryResult>,
    context: &[char],
    source: &(impl CandidateSource + ?Sized),
    settings: EngineSettings,
    limit: usize,
) {
    let mut ranked: Vec<_> = candidates
        .drain(..)
        .enumerate()
        .map(|(base_rank, result)| {
            let evidence = context_evidence(context, &result.candidate.text, source, settings);
            (base_rank, evidence, result)
        })
        .collect();
    ranked.sort_by(|left, right| {
        let left_candidate = &left.2.candidate;
        let right_candidate = &right.2.candidate;
        (
            left.2.skip_cost,
            left.2.wildcard_cost,
            left_candidate.match_cost,
            tier_rank(&left_candidate.tier),
            Reverse(left.2.personalization_score),
            Reverse(left.1),
            left.0,
            left.2.remaining_code_length,
            left_candidate.stable_id,
        )
            .cmp(&(
                right.2.skip_cost,
                right.2.wildcard_cost,
                right_candidate.match_cost,
                tier_rank(&right_candidate.tier),
                Reverse(right.2.personalization_score),
                Reverse(right.1),
                right.0,
                right.2.remaining_code_length,
                right_candidate.stable_id,
            ))
    });
    candidates.extend(ranked.into_iter().map(|(_, _, result)| result).take(limit));
}

fn context_evidence(
    context: &[char],
    candidate_text: &str,
    source: &(impl CandidateSource + ?Sized),
    settings: EngineSettings,
) -> ContextEvidence {
    for suffix_length in (1..=context.len().min(CONTEXT_SUFFIX_LIMIT)).rev() {
        let mut phrase = context[context.len() - suffix_length..]
            .iter()
            .collect::<String>();
        phrase.push_str(candidate_text);
        let best = source
            .candidates_for_text(&phrase)
            .into_iter()
            .filter(|candidate| context_candidate_allowed(candidate, settings))
            .map(|candidate| ContextEvidence {
                suffix_length,
                tier_quality: Reverse(tier_rank(&candidate.tier)),
                is_primary: candidate.is_primary,
                frequency: candidate.frequency.max(0),
            })
            .max();
        if let Some(evidence) = best {
            return evidence;
        }
    }
    ContextEvidence::default()
}

fn context_candidate_allowed(candidate: &QueryCandidate, settings: EngineSettings) -> bool {
    settings.script_mode.allows(&candidate.script_class)
        && (candidate.tier != "extended" || settings.include_extended)
        && (candidate.tier != "proper-name" || settings.include_proper_names)
}

fn trailing_han_context(text: &str) -> Vec<char> {
    let mut output: Vec<_> = text
        .chars()
        .rev()
        .take_while(|character| is_han(*character))
        .take(CONTEXT_SUFFIX_LIMIT)
        .collect();
    output.reverse();
    output
}

fn trailing_characters(text: &str, limit: usize) -> String {
    let mut output: Vec<_> = text.chars().rev().take(limit).collect();
    output.reverse();
    output.into_iter().collect()
}

fn is_han(character: char) -> bool {
    matches!(
        character as u32,
        0x3400..=0x4dbf
            | 0x4e00..=0x9fff
            | 0xf900..=0xfaff
            | 0x20000..=0x2fa1f
            | 0x30000..=0x323af
    )
}

fn is_mapped_punctuation(character: char) -> bool {
    matches!(
        character,
        ',' | '.' | '?' | '!' | ';' | ':' | '(' | ')' | '[' | ']' | '<' | '>' | '\\' | '"' | '\''
    )
}

struct KeyOutcome {
    handled: bool,
    commit_text: Option<String>,
}

impl KeyOutcome {
    fn handled() -> Self {
        Self {
            handled: true,
            commit_text: None,
        }
    }

    fn unhandled() -> Self {
        Self {
            handled: false,
            commit_text: None,
        }
    }

    fn commit(text: String) -> Self {
        Self {
            handled: true,
            commit_text: Some(text),
        }
    }
}

fn candidate_annotation(result: &QueryResult) -> String {
    if result.candidate.explanation.is_empty() {
        result.candidate.code.clone()
    } else {
        format!(
            "{} · {}",
            result.candidate.code, result.candidate.explanation
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct MockSource {
        selections: RefCell<Vec<(String, String)>>,
    }

    impl CandidateSource for MockSource {
        fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
            (0..options.limit.min(20))
                .map(|index| QueryResult {
                    candidate: QueryCandidate {
                        stable_id: index,
                        text: format!("候选{query}{index}"),
                        code: format!("{query}x"),
                        initials_length: query.len(),
                        kind: "phrase".to_owned(),
                        frequency: 100 - index as i64,
                        tier: "core".to_owned(),
                        script_class: "common".to_owned(),
                        source: "test".to_owned(),
                        is_primary: true,
                        match_cost: 0,
                        explanation: String::new(),
                    },
                    skip_cost: 0,
                    wildcard_cost: 0,
                    remaining_code_length: 1,
                    segment_rank: 0,
                    personalization_score: 0,
                })
                .collect()
        }

        fn record_selection(&self, query: &str, candidate: &QueryCandidate) {
            self.selections
                .borrow_mut()
                .push((query.to_owned(), candidate.text.clone()));
        }
    }

    #[derive(Default)]
    struct BoundarySource {
        queries: RefCell<Vec<(String, Option<usize>)>>,
        selections: RefCell<Vec<(String, String)>>,
    }

    impl CandidateSource for BoundarySource {
        fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
            self.queries
                .borrow_mut()
                .push((query.to_owned(), options.required_initials_length));
            [("二字候选", 2usize, 200i64), ("三字候选", 3usize, 100i64)]
                .into_iter()
                .filter(|(_, initials_length, _)| {
                    options
                        .required_initials_length
                        .is_none_or(|required| required == *initials_length)
                })
                .map(|(text, initials_length, frequency)| QueryResult {
                    candidate: QueryCandidate {
                        stable_id: initials_length,
                        text: text.to_owned(),
                        code: "yhrx".to_owned(),
                        initials_length,
                        kind: "phrase".to_owned(),
                        frequency,
                        tier: "core".to_owned(),
                        script_class: "common".to_owned(),
                        source: "test".to_owned(),
                        is_primary: true,
                        match_cost: 0,
                        explanation: String::new(),
                    },
                    skip_cost: 0,
                    wildcard_cost: 0,
                    remaining_code_length: 1,
                    segment_rank: 1,
                    personalization_score: 0,
                })
                .take(options.limit)
                .collect()
        }

        fn record_selection(&self, query: &str, candidate: &QueryCandidate) {
            self.selections
                .borrow_mut()
                .push((query.to_owned(), candidate.text.clone()));
        }
    }

    struct ContextSource {
        personalized: bool,
        contextual_wildcard_cost: u32,
    }

    impl ContextSource {
        fn result(
            &self,
            stable_id: usize,
            text: &str,
            personalization_score: i64,
            wildcard_cost: u32,
        ) -> QueryResult {
            QueryResult {
                candidate: QueryCandidate {
                    stable_id,
                    text: text.to_owned(),
                    code: "bjx".to_owned(),
                    initials_length: 1,
                    kind: "phrase".to_owned(),
                    frequency: 100 - stable_id as i64,
                    tier: "core".to_owned(),
                    script_class: "common".to_owned(),
                    source: "test".to_owned(),
                    is_primary: true,
                    match_cost: 0,
                    explanation: String::new(),
                },
                skip_cost: 0,
                wildcard_cost,
                remaining_code_length: 2,
                segment_rank: 0,
                personalization_score,
            }
        }
    }

    impl CandidateSource for ContextSource {
        fn query(&self, _query: &str, options: QueryOptions) -> Vec<QueryResult> {
            [
                self.result(0, "背景", if self.personalized { 50_000 } else { 0 }, 0),
                self.result(1, "北京", 0, self.contextual_wildcard_cost),
                self.result(2, "北境", 0, 0),
            ]
            .into_iter()
            .take(options.limit)
            .collect()
        }

        fn candidates_for_text(&self, text: &str) -> Vec<QueryCandidate> {
            if text != "去北京" {
                return Vec::new();
            }
            vec![QueryCandidate {
                stable_id: 100,
                text: text.to_owned(),
                code: "qbj".to_owned(),
                initials_length: 3,
                kind: "phrase".to_owned(),
                frequency: 10_000,
                tier: "core".to_owned(),
                script_class: "common".to_owned(),
                source: "test".to_owned(),
                is_primary: true,
                match_cost: 0,
                explanation: String::new(),
            }]
        }
    }

    fn key(character: char) -> EngineEvent {
        EngineEvent::Key {
            event: KeyEvent {
                key: Key::Character(character),
                modifiers: KeyModifiers::default(),
            },
        }
    }

    fn special(key: Key) -> EngineEvent {
        EngineEvent::Key {
            event: KeyEvent {
                key,
                modifiers: KeyModifiers::default(),
            },
        }
    }

    #[test]
    fn typing_selecting_and_committing_is_deterministic() {
        let source = MockSource::default();
        let mut session = EngineSession::default();
        session.handle_event(EngineEvent::FocusIn, &source);
        session.handle_event(key('Y'), &source);
        let update = session.handle_event(key('h'), &source);
        assert_eq!(update.preedit.text, "yh");
        assert_eq!(update.total_candidates, 20);
        assert!(update.candidate_window_visible);
        let committed = session.handle_event(special(Key::Space), &source);
        assert_eq!(committed.commit_text.as_deref(), Some("候选yh0"));
        assert!(!committed.composition_visible);
        assert_eq!(
            source.selections.borrow().as_slice(),
            &[("yh".to_owned(), "候选yh0".to_owned())]
        );
    }

    #[test]
    fn editing_page_selection_and_focus_out_work() {
        let source = MockSource::default();
        let mut session = EngineSession::new(EngineSettings {
            page_size: 3,
            maximum_candidates: 20,
            ..EngineSettings::default()
        });
        session.handle_event(key('a'), &source);
        session.handle_event(key('b'), &source);
        session.handle_event(special(Key::Left), &source);
        session.handle_event(key('c'), &source);
        assert_eq!(session.raw_input(), "acb");
        assert_eq!(session.caret(), 2);
        let page = session.handle_event(special(Key::PageDown), &source);
        assert_eq!(page.page_index, 1);
        let committed = session.handle_event(key('2'), &source);
        assert_eq!(committed.commit_text.as_deref(), Some("候选acb4"));
        session.handle_event(key('x'), &source);
        let focus = session.handle_event(EngineEvent::FocusOut, &source);
        assert!(!focus.composition_visible);
        assert_eq!(session.raw_input(), "");
    }

    #[test]
    fn direct_mode_shortcuts_and_chinese_punctuation_are_safe() {
        let source = MockSource::default();
        let mut session = EngineSession::default();
        let punctuation = session.handle_event(key(','), &source);
        assert_eq!(punctuation.commit_text.as_deref(), Some("，"));
        session.handle_event(EngineEvent::ToggleInputMode, &source);
        assert_eq!(session.input_mode(), InputMode::Direct);
        assert!(!session.handle_event(key('a'), &source).handled);
        session.handle_event(EngineEvent::ToggleInputMode, &source);
        let shortcut = session.handle_event(
            EngineEvent::Key {
                event: KeyEvent {
                    key: Key::Character('c'),
                    modifiers: KeyModifiers {
                        command: true,
                        ..KeyModifiers::default()
                    },
                },
            },
            &source,
        );
        assert!(!shortcut.handled);
    }

    #[test]
    fn key_testing_is_side_effect_free_and_matches_session_state() {
        let source = MockSource::default();
        let mut session = EngineSession::default();
        let letter = KeyEvent {
            key: Key::Character('y'),
            modifiers: KeyModifiers::default(),
        };
        assert!(session.would_handle_key(letter));
        assert!(session.would_handle_key(KeyEvent {
            key: Key::Character(','),
            modifiers: KeyModifiers::default(),
        }));
        assert!(!session.would_handle_key(KeyEvent {
            key: Key::Space,
            modifiers: KeyModifiers::default(),
        }));

        session.handle_event(EngineEvent::Key { event: letter }, &source);
        assert!(session.would_handle_key(KeyEvent {
            key: Key::Space,
            modifiers: KeyModifiers::default(),
        }));
        assert!(session.would_handle_key(KeyEvent {
            key: Key::Character('1'),
            modifiers: KeyModifiers::default(),
        }));
        assert!(source.selections.borrow().is_empty());
    }

    #[test]
    fn disabled_learning_does_not_record_candidate_selection() {
        let source = MockSource::default();
        let mut session = EngineSession::new(EngineSettings {
            learning_enabled: false,
            ..EngineSettings::default()
        });
        session.handle_event(key('x'), &source);
        let update = session.handle_event(special(Key::Space), &source);
        assert!(update.commit_text.is_some());
        assert!(source.selections.borrow().is_empty());
    }

    #[test]
    fn optional_boundary_filters_word_length_without_polluting_queries() {
        let source = BoundarySource::default();
        let mut session = EngineSession::default();
        session.handle_event(key('y'), &source);
        session.handle_event(key('h'), &source);
        session.handle_event(special(Key::Boundary), &source);
        let update = session.handle_event(key('r'), &source);

        assert_eq!(update.preedit.text, "yh'r");
        assert_eq!(update.preedit.caret, 4);
        assert_eq!(update.total_candidates, 1);
        assert_eq!(update.candidates[0].text, "二字候选");
        assert_eq!(
            source.queries.borrow().last(),
            Some(&("yhr".to_owned(), Some(2)))
        );

        let committed = session.handle_event(special(Key::Space), &source);
        assert_eq!(committed.commit_text.as_deref(), Some("二字候选"));
        assert_eq!(
            source.selections.borrow().as_slice(),
            &[("yhr".to_owned(), "二字候选".to_owned())]
        );
    }

    #[test]
    fn surrounding_text_reranks_active_candidates_from_dictionary_evidence() {
        let source = ContextSource {
            personalized: false,
            contextual_wildcard_cost: 0,
        };
        let mut session = EngineSession::default();
        let initial = session.handle_event(key('b'), &source);
        assert_eq!(initial.candidates[0].text, "背景");

        let contextual = session.handle_event(
            EngineEvent::SetSurroundingText {
                text: "我们去".to_owned(),
            },
            &source,
        );
        assert_eq!(contextual.candidates[0].text, "北京");

        let punctuation_break = session.handle_event(
            EngineEvent::SetSurroundingText {
                text: "我们去。".to_owned(),
            },
            &source,
        );
        assert_eq!(punctuation_break.candidates[0].text, "背景");
    }

    #[test]
    fn user_preference_and_literal_match_stay_ahead_of_context() {
        let mut personalized_session = EngineSession::default();
        let personalized_source = ContextSource {
            personalized: true,
            contextual_wildcard_cost: 0,
        };
        personalized_session.handle_event(
            EngineEvent::SetSurroundingText {
                text: "去".to_owned(),
            },
            &personalized_source,
        );
        let personalized = personalized_session.handle_event(key('b'), &personalized_source);
        assert_eq!(personalized.candidates[0].text, "背景");

        let mut literal_session = EngineSession::default();
        let literal_source = ContextSource {
            personalized: false,
            contextual_wildcard_cost: 1,
        };
        literal_session.handle_event(
            EngineEvent::SetSurroundingText {
                text: "去".to_owned(),
            },
            &literal_source,
        );
        let literal = literal_session.handle_event(key('b'), &literal_source);
        assert_eq!(literal.candidates[0].text, "背景");
    }

    #[test]
    fn surrounding_text_is_bounded_and_cleared_on_focus_out() {
        let source = MockSource::default();
        let mut session = EngineSession::default();
        session.handle_event(
            EngineEvent::SetSurroundingText {
                text: "前".repeat(100),
            },
            &source,
        );
        assert_eq!(
            session.surrounding_text.chars().count(),
            SURROUNDING_TEXT_LIMIT
        );
        session.handle_event(EngineEvent::FocusOut, &source);
        assert!(session.surrounding_text.is_empty());
    }

    #[test]
    fn repeated_idle_focus_cycles_resume_without_stale_state() {
        let source = ContextSource {
            personalized: false,
            contextual_wildcard_cost: 0,
        };
        let mut session = EngineSession::default();
        session.handle_event(
            EngineEvent::SetSurroundingText {
                text: "去".to_owned(),
            },
            &source,
        );
        let contextual = session.handle_event(key('b'), &source);
        assert_eq!(contextual.candidates[0].text, "北京");

        for _ in 0..10_000 {
            session.handle_event(EngineEvent::FocusOut, &source);
            session.handle_event(EngineEvent::FocusIn, &source);
        }
        let resumed = session.handle_event(key('b'), &source);
        assert_eq!(resumed.preedit.text, "b");
        assert_eq!(resumed.candidates[0].text, "背景");
        assert!(session.focused);
        assert!(session.surrounding_text.is_empty());
    }

    #[test]
    fn boundary_is_editable_and_not_committed_as_raw_text() {
        let source = BoundarySource::default();
        let mut session = EngineSession::default();
        assert!(
            !session
                .handle_event(special(Key::Boundary), &source)
                .handled
        );
        session.handle_event(key('y'), &source);
        session.handle_event(key('h'), &source);
        session.handle_event(special(Key::Boundary), &source);
        session.handle_event(key('r'), &source);
        session.handle_event(special(Key::Left), &source);
        session.handle_event(special(Key::Boundary), &source);
        assert_eq!(session.raw_input(), "yh'r");

        let committed = session.handle_event(special(Key::Enter), &source);
        assert_eq!(committed.commit_text.as_deref(), Some("yhr"));
    }

    #[test]
    fn replay_produces_identical_snapshots() {
        let events = [
            EngineEvent::FocusIn,
            key('y'),
            key('h'),
            special(Key::Down),
            special(Key::Backspace),
            key('u'),
        ];
        let source = MockSource::default();
        let replay = || {
            let mut session = EngineSession::default();
            events
                .iter()
                .cloned()
                .map(|event| session.handle_event(event, &source))
                .collect::<Vec<_>>()
        };
        assert_eq!(replay(), replay());
    }

    #[test]
    fn forced_candidate_close_clears_composition_and_focus_can_resume() {
        let source = MockSource::default();
        let mut session = EngineSession::default();
        session.handle_event(EngineEvent::FocusIn, &source);
        let composing = session.handle_event(key('y'), &source);
        assert!(composing.composition_visible);
        assert!(composing.candidate_window_visible);

        let closed = session.handle_event(EngineEvent::Cancel, &source);
        assert!(closed.handled);
        assert!(!closed.composition_visible);
        assert!(!closed.candidate_window_visible);
        assert!(closed.preedit.text.is_empty());

        session.handle_event(EngineEvent::FocusOut, &source);
        session.handle_event(EngineEvent::FocusIn, &source);
        let resumed = session.handle_event(key('c'), &source);
        assert_eq!(resumed.preedit.text, "c");
        assert!(resumed.candidate_window_visible);
    }

    #[test]
    fn one_hundred_thousand_events_are_deterministic_and_preserve_invariants() {
        fn run() -> (u64, usize) {
            let source = MockSource::default();
            let mut session = EngineSession::default();
            let mut random = 0x243f_6a88_85a3_08d3u64;
            let mut digest = 0xcbf2_9ce4_8422_2325u64;
            for _ in 0..100_000 {
                random = random
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let event = if session.raw_input().len() >= 24 {
                    special(Key::Escape)
                } else {
                    match random % 24 {
                        0 => key('a'),
                        1 => key('u'),
                        2 => key('z'),
                        3 => key('1'),
                        4 => key(','),
                        5 => special(Key::Boundary),
                        6 => special(Key::Backspace),
                        7 => special(Key::Delete),
                        8 => special(Key::Left),
                        9 => special(Key::Right),
                        10 => special(Key::Home),
                        11 => special(Key::End),
                        12 => special(Key::Up),
                        13 => special(Key::Down),
                        14 => special(Key::PageUp),
                        15 => special(Key::PageDown),
                        16 => special(Key::Space),
                        17 => special(Key::Enter),
                        18 => special(Key::Escape),
                        19 => EngineEvent::FocusIn,
                        20 => EngineEvent::FocusOut,
                        21 | 22 => EngineEvent::ToggleInputMode,
                        _ => EngineEvent::Cancel,
                    }
                };
                let update = session.handle_event(event, &source);

                assert!(update.preedit.caret <= update.preedit.text.len());
                assert!(
                    update
                        .preedit
                        .text
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte == b'\'')
                );
                assert!(update.preedit.text.matches('\'').count() <= 1);
                assert_eq!(update.composition_visible, !update.preedit.text.is_empty());
                assert_eq!(
                    update.candidate_window_visible,
                    update.composition_visible && update.total_candidates > 0
                );
                if let Some(index) = update.highlighted_index {
                    assert!(index < update.candidates.len());
                }

                digest = mix(digest, u64::from(update.handled));
                digest = mix(digest, update.preedit.caret as u64);
                digest = mix(digest, update.total_candidates as u64);
                digest = mix(digest, update.page_index as u64);
                digest = mix(digest, update.page_count as u64);
                for byte in update.preedit.text.bytes() {
                    digest = mix(digest, u64::from(byte));
                }
                if let Some(text) = update.commit_text {
                    for byte in text.bytes() {
                        digest = mix(digest, u64::from(byte));
                    }
                }
            }
            (digest, source.selections.borrow().len())
        }

        fn mix(hash: u64, value: u64) -> u64 {
            (hash ^ value).wrapping_mul(0x1000_0000_01b3)
        }

        assert_eq!(run(), run());
    }
}
