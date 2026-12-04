//! Abris 1 text aggregates: line lists, key=value records, nested packing/unpacking,
//! and unified index chains (`abrisman.htm:1110-1365`, `abrisref.htm` LIST/REC/VALUE/LOCALS).

use std::collections::BTreeMap;

/// Canonical boolean truth representation in Abris 1 (`abrisman.htm:566-570`).
pub const ABRIS_TRUE: &str = " ";

pub fn is_truthy(s: &str) -> bool {
    !s.is_empty()
}

pub fn bool_str(b: bool) -> String {
    if b {
        ABRIS_TRUE.to_string()
    } else {
        String::new()
    }
}

/// Parses an Abris numeric string (non-numeric strings evaluate to `0.0` per `abrisman.htm:1981`).
pub fn parse_num(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        0.0
    } else {
        t.parse::<f64>().unwrap_or(0.0)
    }
}

/// Formats a numeric result canonically (integers without `.0`, floats trimmed cleanly).
pub fn format_num(v: f64) -> String {
    if !v.is_finite() || v == 0.0 {
        return "0".to_string();
    }
    if (v - v.trunc()).abs() < 1e-12 && v.abs() < 9_007_199_254_740_992.0 {
        format!("{}", v.trunc() as i64)
    } else {
        let s = format!("{v:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Packs a possibly multi-line Abris value into a single line so it can sit inside a `LIST` or `REC`
/// (`abrisman.htm:1179-1211`: commas separate packed lines, quotes wrap elements containing commas/quotes).
pub fn pack_value(text: &str) -> String {
    if !text.contains('\n') && !text.contains('\r') {
        return text.to_string();
    }
    let lines = split_lines(text);
    let mut parts = Vec::with_capacity(lines.len());
    for line in lines {
        if line.contains(',') || line.contains('"') {
            let escaped = line.replace('"', "\"\"");
            parts.push(format!("\"{escaped}\""));
        } else {
            parts.push(line.to_string());
        }
    }
    parts.join(",")
}

/// Unpacks a single line previously packed by `pack_value` back into multi-line text.
pub fn unpack_value(packed: &str) -> String {
    if !packed.contains(',') && !packed.starts_with('"') {
        return packed.to_string();
    }
    let mut parts = Vec::new();
    let chars: Vec<char> = packed.chars().collect();
    let mut i = 0;
    let n = chars.len();
    while i < n {
        if chars[i] == '"' {
            i += 1;
            let mut item = String::new();
            while i < n {
                if chars[i] == '"' {
                    if i + 1 < n && chars[i + 1] == '"' {
                        item.push('"');
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    item.push(chars[i]);
                    i += 1;
                }
            }
            parts.push(item);
            if i < n && chars[i] == ',' {
                i += 1;
                if i == n {
                    parts.push(String::new());
                }
            }
        } else {
            let start = i;
            while i < n && chars[i] != ',' {
                i += 1;
            }
            parts.push(chars[start..i].iter().collect());
            if i < n && chars[i] == ',' {
                i += 1;
                if i == n {
                    parts.push(String::new());
                }
            }
        }
    }
    parts.join("\n")
}

/// Splits an Abris text aggregate into its elementary lines (empty text → 0 lines).
pub fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// Parses a `REC` text (`Key=Value` lines) into an ordered map (later keys win).
pub fn parse_record_map(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in split_lines(text) {
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.to_string(), v.to_string());
        } else if !line.is_empty() {
            map.insert(line.to_string(), String::new());
        }
    }
    map
}

/// Serializes an ordered map back to canonical `Key=Value` lines.
pub fn format_record_map(map: &BTreeMap<String, String>) -> String {
    map.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// One step in an Abris aggregate index chain (`abrisman.htm:1220-1294`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexStep {
    Num(usize),
    Key(String),
    LineCount,
    ByteSize,
    LinesOf(String),
    SizeOf(String),
    Has(String),
    Put(String),
    App(String),
    Del(String),
}

impl IndexStep {
    /// Parses a bare positional index value into `Num`, `LineCount`, `ByteSize`, or `Key`.
    pub fn from_bare(val: &str) -> Self {
        match val {
            "#" | "L#" | "#L" => Self::LineCount,
            "C#" | "#C" => Self::ByteSize,
            s if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) => {
                Self::Num(s.parse::<usize>().unwrap_or(0))
            }
            s => Self::Key(s.to_string()),
        }
    }

    pub fn from_named(name: &str, val: String) -> Option<Self> {
        match name {
            "NUM" => Some(Self::Num(val.trim().parse::<usize>().unwrap_or(0))),
            "KEY" => match val.as_str() {
                "#" | "L#" | "#L" => Some(Self::LineCount),
                "C#" | "#C" => Some(Self::ByteSize),
                _ => Some(Self::Key(val)),
            },
            "HAS" => Some(Self::Has(val)),
            "LINES" => Some(Self::LinesOf(val)),
            "SIZE" => Some(Self::SizeOf(val)),
            "PUT" => Some(Self::Put(val)),
            "APP" => Some(Self::App(val)),
            "DEL" => Some(Self::Del(val)),
            _ => None,
        }
    }
}

/// Applies an Abris index chain to a mutable string value.
/// Returns `(result_string, was_mutated)`.
pub fn apply_index_chain(target: &mut String, steps: &[IndexStep]) -> (String, bool) {
    if steps.is_empty() {
        return (target.clone(), false);
    }

    // Check if the final step is a mutating step (`PUT`, `APP`, `DEL`).
    match steps.last().unwrap() {
        IndexStep::Put(new_val) => {
            mutate_nested(target, &steps[..steps.len() - 1], |leaf| {
                *leaf = new_val.clone();
            });
            (String::new(), true)
        }
        IndexStep::App(suffix) => {
            mutate_nested(target, &steps[..steps.len() - 1], |leaf| {
                leaf.push_str(suffix);
            });
            (String::new(), true)
        }
        IndexStep::Del(sel) => {
            mutate_nested(target, &steps[..steps.len() - 1], |container| {
                delete_element(container, sel);
            });
            (String::new(), true)
        }
        _ => {
            let val = read_nested(target, steps);
            (val, false)
        }
    }
}

fn read_nested(root: &str, steps: &[IndexStep]) -> String {
    let mut cur = root.to_string();
    for step in steps {
        match step {
            IndexStep::Num(n) => {
                if *n == 0 {
                    return String::new();
                }
                let lines = split_lines(&cur);
                match lines.get(n - 1) {
                    Some(raw) => cur = unpack_value(raw),
                    None => return String::new(),
                }
            }
            IndexStep::Key(k) => {
                let map = parse_record_map(&cur);
                match map.get(k) {
                    Some(raw) => cur = unpack_value(raw),
                    None => return String::new(),
                }
            }
            IndexStep::LineCount => {
                return split_lines(&cur).len().to_string();
            }
            IndexStep::ByteSize => {
                return cur.len().to_string();
            }
            IndexStep::LinesOf(sel) => {
                let sub = read_nested(&cur, &[IndexStep::from_bare(sel)]);
                return split_lines(&sub).len().to_string();
            }
            IndexStep::SizeOf(sel) => {
                let sub = read_nested(&cur, &[IndexStep::from_bare(sel)]);
                return sub.len().to_string();
            }
            IndexStep::Has(k) => {
                let map = parse_record_map(&cur);
                return bool_str(map.contains_key(k));
            }
            IndexStep::Put(_) | IndexStep::App(_) | IndexStep::Del(_) => {
                return String::new();
            }
        }
    }
    cur
}

fn mutate_nested<F>(container: &mut String, path: &[IndexStep], op: F)
where
    F: FnOnce(&mut String),
{
    if path.is_empty() {
        op(container);
        return;
    }
    match &path[0] {
        IndexStep::Num(n) => {
            if *n == 0 {
                return;
            }
            let mut lines: Vec<String> = split_lines(container)
                .into_iter()
                .map(str::to_string)
                .collect();
            while lines.len() < *n {
                lines.push(String::new());
            }
            let mut elem = unpack_value(&lines[*n - 1]);
            mutate_nested(&mut elem, &path[1..], op);
            lines[*n - 1] = pack_value(&elem);
            *container = lines.join("\n");
        }
        IndexStep::Key(k) => {
            let mut map = parse_record_map(container);
            let mut elem = map.get(k).map(|raw| unpack_value(raw)).unwrap_or_default();
            mutate_nested(&mut elem, &path[1..], op);
            map.insert(k.clone(), pack_value(&elem));
            *container = format_record_map(&map);
        }
        _ => {}
    }
}

fn delete_element(container: &mut String, sel: &str) {
    if !sel.is_empty() && sel.chars().all(|c| c.is_ascii_digit()) {
        let idx = sel.parse::<usize>().unwrap_or(0);
        if idx == 0 {
            return;
        }
        let mut lines: Vec<String> = split_lines(container)
            .into_iter()
            .map(str::to_string)
            .collect();
        if idx <= lines.len() {
            lines.remove(idx - 1);
            *container = lines.join("\n");
        }
    } else {
        let mut map = parse_record_map(container);
        map.remove(sel);
        *container = format_record_map(&map);
    }
}

/// Applies an index chain directly to a key-value map pseudo-variable (`LOCALS`, `GLOBALS`, `ENV`).
pub fn apply_map_pseudo(map: &mut BTreeMap<String, String>, steps: &[IndexStep]) -> String {
    if steps.is_empty() {
        return format_record_map(
            &map.iter()
                .map(|(k, v)| (k.clone(), pack_value(v)))
                .collect(),
        );
    }
    match &steps[0] {
        IndexStep::LineCount => return map.len().to_string(),
        IndexStep::ByteSize => {
            let ser = format_record_map(
                &map.iter()
                    .map(|(k, v)| (k.clone(), pack_value(v)))
                    .collect(),
            );
            return ser.len().to_string();
        }
        IndexStep::Has(k) => return bool_str(map.contains_key(k)),
        IndexStep::Del(k) => {
            if steps.len() == 1 {
                map.remove(k);
                return String::new();
            }
        }
        IndexStep::LinesOf(k) => {
            return map
                .get(k)
                .map(|v| split_lines(v).len())
                .unwrap_or(0)
                .to_string();
        }
        IndexStep::SizeOf(k) => {
            return map.get(k).map(|v| v.len()).unwrap_or(0).to_string();
        }
        IndexStep::Key(k) => {
            if steps.len() == 1 {
                return map.get(k).cloned().unwrap_or_default();
            }
            if matches!(
                steps.last(),
                Some(IndexStep::Put(_) | IndexStep::App(_) | IndexStep::Del(_))
            ) {
                let entry = map.entry(k.clone()).or_default();
                apply_index_chain(entry, &steps[1..]);
                return String::new();
            }
            let mut val = map.get(k).cloned().unwrap_or_default();
            return apply_index_chain(&mut val, &steps[1..]).0;
        }
        IndexStep::Num(n) => {
            if *n == 0 {
                return String::new();
            }
            let key = map.keys().nth(n - 1).cloned();
            if let Some(k) = key {
                if steps.len() == 1 {
                    return map.get(&k).cloned().unwrap_or_default();
                }
                let mut val = map.get(&k).cloned().unwrap_or_default();
                return apply_index_chain(&mut val, &steps[1..]).0;
            }
            return String::new();
        }
        _ => {}
    }
    String::new()
}
