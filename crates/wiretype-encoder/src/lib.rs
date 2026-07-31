use std::collections::{HashMap, VecDeque};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

const UNKNOWN_GLYPHS: &[&str] = &["？", "?", "No glyph available"];
const MAX_COMPONENT_DEPTH: usize = 8;
const MAX_COMPONENTS: usize = 32;

#[derive(Clone, Debug)]
struct CharacterRecord {
    primary_pinyin: Option<String>,
    initial: Option<String>,
    radical: String,
    decomposition: String,
}

#[derive(Clone, Debug)]
struct ComponentNormalization {
    normalized_character: String,
    stored_code: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct IdsNode {
    value: String,
    children: Vec<Self>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EncodingCheckStats {
    pub schema_version: i64,
    pub characters: usize,
    pub component_normalizations: usize,
    pub character_variants: usize,
    pub phrase_codes: usize,
}

pub fn pinyin_spelling(input: &str) -> String {
    let lowered = input.to_lowercase().replace("u:", "v");
    lowered
        .chars()
        .filter_map(normalize_pinyin_character)
        .collect()
}

pub fn pinyin_initial(input: &str) -> Option<char> {
    pinyin_spelling(input).chars().next()
}

fn normalize_pinyin_character(character: char) -> Option<char> {
    match character {
        'a'..='z' => Some(character),
        'ā' | 'á' | 'ǎ' | 'à' => Some('a'),
        'ē' | 'é' | 'ě' | 'è' | 'ê' => Some('e'),
        'ī' | 'í' | 'ǐ' | 'ì' => Some('i'),
        'ō' | 'ó' | 'ǒ' | 'ò' => Some('o'),
        'ū' | 'ú' | 'ǔ' | 'ù' => Some('u'),
        'ü' | 'ǖ' | 'ǘ' | 'ǚ' | 'ǜ' => Some('v'),
        'ń' | 'ň' | 'ǹ' => Some('n'),
        'ḿ' => Some('m'),
        _ => None,
    }
}

pub fn round_robin_shape_suffix<'a>(
    word: &str,
    character_codes: impl Fn(char) -> Option<&'a str>,
) -> String {
    let suffixes: Vec<&str> = word
        .chars()
        .map(|character| {
            character_codes(character)
                .and_then(|code| code.get(1..))
                .unwrap_or("")
        })
        .collect();
    let maximum = suffixes
        .iter()
        .map(|suffix| suffix.len())
        .max()
        .unwrap_or(0);
    let mut output = String::new();
    for index in 0..maximum {
        for suffix in &suffixes {
            if let Some(character) = suffix.as_bytes().get(index) {
                output.push(char::from(*character));
            }
        }
    }
    output
}

pub fn verify_database(path: &Path) -> Result<EncodingCheckStats> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("failed to open encoding database {}", path.display()))?;
    let schema_version = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    ensure!(
        schema_version == 4,
        "encoding check requires SQLite schema v4"
    );

    let characters = load_characters(&connection)?;
    let normalizations = load_normalizations(&connection, &characters)?;
    verify_character_components(&connection, &characters)?;
    let primary_codes = verify_character_codes(&connection, &characters, &normalizations)?;
    let character_variants = verify_character_variants(&connection, &characters, &normalizations)?;
    let phrase_codes = verify_phrase_codes(&connection, &primary_codes)?;

    Ok(EncodingCheckStats {
        schema_version,
        characters: characters.len(),
        component_normalizations: normalizations.len(),
        character_variants,
        phrase_codes,
    })
}

fn load_characters(connection: &Connection) -> Result<HashMap<String, CharacterRecord>> {
    let mut statement = connection.prepare(
        "SELECT character, primary_pinyin, initial, radical, decomposition FROM characters",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            CharacterRecord {
                primary_pinyin: row.get(1)?,
                initial: row.get(2)?,
                radical: row.get(3)?,
                decomposition: row.get(4)?,
            },
        ))
    })?;
    rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
}

fn load_normalizations(
    connection: &Connection,
    characters: &HashMap<String, CharacterRecord>,
) -> Result<HashMap<String, ComponentNormalization>> {
    let mut statement = connection
        .prepare("SELECT component, normalized_character, code FROM component_normalizations")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            ComponentNormalization {
                normalized_character: row.get(1)?,
                stored_code: row.get(2)?,
            },
        ))
    })?;
    let normalizations: HashMap<String, ComponentNormalization> =
        rows.collect::<rusqlite::Result<_>>()?;
    for (component, normalization) in &normalizations {
        let actual = characters
            .get(&normalization.normalized_character)
            .and_then(|record| record.initial.as_deref())
            .with_context(|| {
                format!("normalization {component:?} targets a character without an initial")
            })?;
        ensure!(
            actual == normalization.stored_code,
            "normalization code differs for {component:?}: expected {actual:?}, stored {:?}",
            normalization.stored_code
        );
    }
    Ok(normalizations)
}

fn verify_character_components(
    connection: &Connection,
    characters: &HashMap<String, CharacterRecord>,
) -> Result<()> {
    let mut statement = connection.prepare(
        "SELECT character, progressive_components_json FROM characters ORDER BY unicode_codepoint",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (character, stored_json) = row?;
        let stored: Vec<String> = serde_json::from_str(&stored_json)
            .with_context(|| format!("invalid components JSON for {character}"))?;
        let actual = progressive_components(&character, characters);
        ensure!(
            actual == stored,
            "progressive components differ for {character}: expected {stored:?}, generated {actual:?}"
        );
    }
    Ok(())
}

fn verify_character_codes(
    connection: &Connection,
    characters: &HashMap<String, CharacterRecord>,
    normalizations: &HashMap<String, ComponentNormalization>,
) -> Result<HashMap<char, String>> {
    let mut statement = connection
        .prepare("SELECT character, code FROM codes WHERE scheme = 'readable-fallback-full'")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut primary_codes = HashMap::new();
    for row in rows {
        let (character, stored_code) = row?;
        let actual = generate_character_code(&character, characters, normalizations)
            .with_context(|| format!("cannot generate character code for {character}"))?;
        ensure!(
            actual == stored_code,
            "character code differs for {character}: expected {stored_code:?}, generated {actual:?}"
        );
        let scalar = single_character(&character)?;
        primary_codes.insert(scalar, actual);
    }
    Ok(primary_codes)
}

fn verify_character_variants(
    connection: &Connection,
    characters: &HashMap<String, CharacterRecord>,
    normalizations: &HashMap<String, ComponentNormalization>,
) -> Result<usize> {
    let mut statement = connection.prepare(
        "SELECT character, code, initial, pronunciation, components_json \
         FROM character_code_variants ORDER BY character, variant_index",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut count = 0;
    for row in rows {
        let (character, stored_code, initial, pronunciation, components_json) = row?;
        let components: Vec<String> = serde_json::from_str(&components_json)
            .with_context(|| format!("invalid variant components for {character}"))?;
        let shape: Option<String> = components
            .iter()
            .map(|component| component_code(component, characters, normalizations))
            .collect();
        let shape = shape.with_context(|| format!("opaque variant component for {character}"))?;
        let actual = if shape.is_empty() {
            pinyin_spelling(&pronunciation)
        } else {
            format!("{initial}{shape}")
        };
        ensure!(
            actual == stored_code,
            "character variant differs for {character}: expected {stored_code:?}, generated {actual:?}"
        );
        count += 1;
    }
    Ok(count)
}

fn verify_phrase_codes(
    connection: &Connection,
    primary_codes: &HashMap<char, String>,
) -> Result<usize> {
    let mut statement = connection.prepare(
        "SELECT x.word, p.syllables_json, p.initials, x.initials, x.shape_suffix, x.code \
         FROM phrase_codes AS x \
         JOIN phrase_pronunciations AS p \
           ON p.word = x.word AND p.pronunciation_index = x.pronunciation_index \
         ORDER BY x.word, x.pronunciation_index",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
        ))
    })?;
    let mut count = 0;
    for row in rows {
        let (word, syllables_json, pronunciation_initials, code_initials, shape, code) = row?;
        let syllables: Vec<String> = serde_json::from_str(&syllables_json)
            .with_context(|| format!("invalid syllables JSON for {word}"))?;
        ensure!(
            syllables.len() == word.chars().count(),
            "syllable count differs for {word}"
        );
        let actual_initials: Option<String> = syllables
            .iter()
            .map(|syllable| pinyin_initial(syllable))
            .collect();
        let actual_initials =
            actual_initials.with_context(|| format!("cannot generate initials for {word}"))?;
        ensure!(
            actual_initials == pronunciation_initials && actual_initials == code_initials,
            "phrase initials differ for {word}: generated {actual_initials:?}, pronunciation {pronunciation_initials:?}, code {code_initials:?}"
        );
        let actual_shape = round_robin_shape_suffix(&word, |character| {
            primary_codes.get(&character).map(String::as_str)
        });
        ensure!(
            actual_shape == shape,
            "phrase shape differs for {word}: expected {shape:?}, generated {actual_shape:?}"
        );
        let actual_code = format!("{actual_initials}{actual_shape}");
        ensure!(
            actual_code == code,
            "phrase code differs for {word}: expected {code:?}, generated {actual_code:?}"
        );
        count += 1;
    }
    Ok(count)
}

fn generate_character_code(
    character: &str,
    characters: &HashMap<String, CharacterRecord>,
    normalizations: &HashMap<String, ComponentNormalization>,
) -> Option<String> {
    let record = characters.get(character)?;
    let initial = record.initial.as_deref()?;
    let components = progressive_components(character, characters);
    let shape: String = components
        .iter()
        .filter_map(|component| component_code(component, characters, normalizations))
        .collect();
    if shape.is_empty() {
        record.primary_pinyin.as_deref().map(pinyin_spelling)
    } else {
        Some(format!("{initial}{shape}"))
    }
}

fn component_code(
    component: &str,
    characters: &HashMap<String, CharacterRecord>,
    normalizations: &HashMap<String, ComponentNormalization>,
) -> Option<String> {
    if UNKNOWN_GLYPHS.contains(&component) || component.starts_with('&') {
        return None;
    }
    let normalized = normalizations
        .get(component)
        .map_or(component, |entry| entry.normalized_character.as_str());
    characters.get(normalized)?.initial.clone()
}

fn progressive_components(
    character: &str,
    characters: &HashMap<String, CharacterRecord>,
) -> Vec<String> {
    let first_layer = raw_components(character, false, characters);
    let mut result = first_layer.clone();
    let mut queue: VecDeque<(String, Vec<String>, usize)> = first_layer
        .into_iter()
        .map(|component| (component, vec![character.to_owned()], 0))
        .collect();

    while let Some((component, path, depth)) = queue.pop_front() {
        if result.len() >= MAX_COMPONENTS {
            break;
        }
        if depth >= MAX_COMPONENT_DEPTH || path.contains(&component) {
            continue;
        }
        let children = raw_components(&component, false, characters);
        let remaining = MAX_COMPONENTS - result.len();
        for child in children.into_iter().take(remaining) {
            result.push(child.clone());
            let mut child_path = path.clone();
            child_path.push(component.clone());
            queue.push_back((child, child_path, depth + 1));
        }
    }
    result
}

fn raw_components(
    character: &str,
    allow_self_radical: bool,
    characters: &HashMap<String, CharacterRecord>,
) -> Vec<String> {
    let Some(record) = characters.get(character) else {
        return Vec::new();
    };
    if !allow_self_radical && record.radical == character {
        return Vec::new();
    }
    let Some(first) = record.decomposition.chars().next() else {
        return Vec::new();
    };
    if first == '？' || first == '?' {
        return Vec::new();
    }
    let Ok(root) = parse_ids(&record.decomposition) else {
        return Vec::new();
    };
    let mut leaves = Vec::new();
    flatten_leaves(&root, &mut leaves);
    if leaves.len() == 1 && leaves[0] == character {
        Vec::new()
    } else {
        leaves
    }
}

fn parse_ids(expression: &str) -> Result<IdsNode> {
    let tokens = tokenize_ids(expression)?;
    ensure!(!tokens.is_empty(), "empty IDS expression");
    let (root, end) = parse_ids_at(&tokens, 0)?;
    ensure!(end == tokens.len(), "trailing IDS tokens");
    Ok(root)
}

fn tokenize_ids(expression: &str) -> Result<Vec<String>> {
    let mut tokens: Vec<String> = Vec::new();
    let mut characters = expression.chars().peekable();
    while let Some(character) = characters.next() {
        if character.is_whitespace() {
            continue;
        }
        if character == '&' {
            let mut entity = String::from(character);
            let mut terminated = false;
            for next in characters.by_ref() {
                entity.push(next);
                if next == ';' {
                    terminated = true;
                    break;
                }
            }
            ensure!(terminated, "unterminated IDS entity");
            tokens.push(entity);
            continue;
        }
        if is_variation_selector(character) {
            let Some(previous) = tokens.last_mut() else {
                bail!("variation selector without a preceding IDS token");
            };
            previous.push(character);
            continue;
        }
        tokens.push(character.to_string());
    }
    Ok(tokens)
}

fn parse_ids_at(tokens: &[String], index: usize) -> Result<(IdsNode, usize)> {
    let token = tokens.get(index).context("incomplete IDS expression")?;
    let arity = ids_arity(token);
    if arity == 0 {
        return Ok((
            IdsNode {
                value: token.clone(),
                children: Vec::new(),
            },
            index + 1,
        ));
    }
    let mut children = Vec::with_capacity(arity);
    let mut next = index + 1;
    for _ in 0..arity {
        let (child, child_next) = parse_ids_at(tokens, next)?;
        children.push(child);
        next = child_next;
    }
    Ok((
        IdsNode {
            value: token.clone(),
            children,
        },
        next,
    ))
}

fn ids_arity(token: &str) -> usize {
    match token {
        "⿰" | "⿱" | "⿴" | "⿵" | "⿶" | "⿷" | "⿸" | "⿹" | "⿺" | "⿻" | "⿼" | "⿽" => {
            2
        }
        "⿲" | "⿳" => 3,
        "⿾" | "⿿" => 1,
        _ => 0,
    }
}

fn flatten_leaves(node: &IdsNode, output: &mut Vec<String>) {
    if node.children.is_empty() {
        output.push(node.value.clone());
        return;
    }
    for child in &node.children {
        flatten_leaves(child, output);
    }
}

fn is_variation_selector(character: char) -> bool {
    matches!(character as u32, 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

fn single_character(value: &str) -> Result<char> {
    let mut characters = value.chars();
    let character = characters.next().context("missing character")?;
    ensure!(
        characters.next().is_none(),
        "expected one character: {value:?}"
    );
    Ok(character)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinyin_normalization_handles_tones_and_umlaut() {
        assert_eq!(pinyin_spelling("nǚ"), "nv");
        assert_eq!(pinyin_spelling("lü4"), "lv");
        assert_eq!(pinyin_initial("yǐn"), Some('y'));
    }

    #[test]
    fn ids_parser_flattens_nested_structures_and_entities() {
        let node = parse_ids("⿱相⿰心&CDP-1234;").unwrap();
        let mut leaves = Vec::new();
        flatten_leaves(&node, &mut leaves);
        assert_eq!(leaves, ["相", "心", "&CDP-1234;"]);
    }

    #[test]
    fn phrase_shapes_are_interleaved_left_to_right() {
        let codes = HashMap::from([('休', "xrm"), ('息', "xx")]);
        assert_eq!(
            round_robin_shape_suffix("休息", |character| codes.get(&character).copied()),
            "rxm"
        );
    }
}
