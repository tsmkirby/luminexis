// Port of Lensfun auxfun.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// SPDX-License-Identifier: LGPL-3.0-only

use std::{cmp::Ordering, sync::OnceLock};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalizedString {
    segments: Vec<String>,
}

impl LocalizedString {
    pub fn set(&mut self, value: impl Into<String>, language: Option<&str>) {
        let value = value.into();
        if let Some(language) = language {
            self.segments.push(language.to_owned());
            self.segments.push(value);
        } else if let Some(default) = self.segments.first_mut() {
            *default = value;
        } else {
            self.segments.push(value);
        }
    }

    pub fn default_text(&self) -> Option<&str> {
        self.segments.first().map(String::as_str)
    }

    pub fn translations(&self) -> impl Iterator<Item = (&str, &str)> {
        self.segments
            .get(1..)
            .unwrap_or_default()
            .chunks(2)
            .take_while(|pair| !pair[0].is_empty())
            .map(|pair| (pair[0].as_str(), pair.get(1).map_or("", String::as_str)))
    }

    /// Resolve an explicit Lensfun language code with the English fallback.
    pub fn get(&self, language: &str) -> Option<&str> {
        let mut fallback = self.default_text();
        for (code, value) in self.translations() {
            if code == language {
                return Some(value);
            }
            if code == "en" {
                fallback = Some(value);
            }
            if value.is_empty() {
                break;
            }
        }
        fallback
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &str> {
        self.default_text()
            .into_iter()
            .chain(self.translations().map(|(_, value)| value))
    }
}

fn glib_space(ch: char) -> bool {
    crate::unicode::SPACE.binary_search(&(ch as u32)).is_ok()
}

fn lower(ch: char) -> char {
    let code = ch as u32;
    let ranges = crate::unicode::LOWER;
    let index = ranges.partition_point(|(start, _, _)| *start <= code);
    if let Some(&(_, end, offset)) = index.checked_sub(1).and_then(|index| ranges.get(index)) {
        if code <= end {
            return char::from_u32(code.wrapping_add_signed(offset)).unwrap();
        }
    }
    ch
}

fn casefold(value: &str) -> String {
    if value.is_ascii() {
        return value.to_ascii_lowercase();
    }

    let exceptions = crate::unicode::FOLD_EXCEPTIONS;
    let mut folded = String::with_capacity(value.len());
    for ch in value.chars() {
        if let Ok(index) = exceptions.binary_search_by_key(&(ch as u32), |(code, _)| *code) {
            folded.push_str(exceptions[index].1);
        } else {
            folded.push(lower(ch));
        }
    }
    folded
}

fn compare_chars(value: &str) -> impl Iterator<Item = char> + '_ {
    let mut words = value.split(glib_space).filter(|word| !word.is_empty());
    words
        .next()
        .into_iter()
        .flat_map(str::chars)
        .chain(words.flat_map(|word| std::iter::once(' ').chain(word.chars())))
        .map(lower)
}

pub(crate) fn compare(a: Option<&str>, b: Option<&str>) -> Ordering {
    let a = a.filter(|s| !s.is_empty());
    let b = b.filter(|s| !s.is_empty());
    match (a, b) {
        (Some(a), Some(b)) => compare_chars(a).cmp(compare_chars(b)),
        _ => a.cmp(&b),
    }
}

/// The first equal midpoint is significant for insertion and camera lookup.
pub(crate) fn midpoint_search<T>(
    values: &[T],
    compare: impl Fn(&T) -> Ordering,
) -> Result<usize, usize> {
    let mut left = 0;
    let mut right = values.len();
    while left < right {
        let midpoint = left + (right - left - 1) / 2;
        match compare(&values[midpoint]) {
            Ordering::Less => left = midpoint + 1,
            Ordering::Greater => right = midpoint,
            Ordering::Equal => return Ok(midpoint),
        }
    }
    Err(left)
}

pub(crate) fn insert_sorted<T>(values: &mut Vec<T>, item: T, compare: impl Fn(&T, &T) -> Ordering) {
    let index = midpoint_search(values, |current| compare(current, &item))
        .map_or_else(|index| index, |index| index + 1);
    values.insert(index, item);
}

pub(crate) fn number(value: &str) -> f64 {
    // The database uses atof, including its prefix parsing and f64 rounding.
    static FLOAT: OnceLock<regex::Regex> = OnceLock::new();
    let prefix = FLOAT.get_or_init(|| {
        regex::Regex::new(r"(?i)^[\t\n\x0B\x0C\r ]*([+-]?(?:inf(?:inity)?|nan|(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:e[+-]?[0-9]+)?))").unwrap()
    });
    prefix
        .captures(value)
        .and_then(|capture| capture[1].parse().ok())
        .unwrap_or(0.0)
}

fn c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

fn words(value: &str) -> Vec<String> {
    let bytes = value.as_bytes();
    let mut start = 0;
    let mut words = Vec::new();
    while start < bytes.len() {
        let first = bytes[start];
        let mut end = start + 1;
        if c_space(first) {
            start = end;
            continue;
        }
        let continues = |byte: u8| {
            if first.is_ascii_digit() {
                byte.is_ascii_digit() || byte == b'.'
            } else if first.is_ascii_punctuation() {
                byte.is_ascii_punctuation()
            } else {
                !c_space(byte) && !byte.is_ascii_digit() && !byte.is_ascii_punctuation()
            }
        };
        while end < bytes.len() && continues(bytes[end]) {
            end += 1;
        }
        if end - start > 1
            || !first.is_ascii_punctuation() && !first.eq_ignore_ascii_case(&b'f')
            || matches!(first, b'*' | b'+')
        {
            words.push(casefold(&value[start..end]));
        }
        start = end;
    }
    words.sort_unstable();
    words
}

pub(crate) struct Fuzzy {
    pattern: Vec<String>,
    all_words: bool,
}

impl Fuzzy {
    pub(crate) fn new(pattern: Option<&str>, all_words: bool) -> Self {
        Self {
            pattern: pattern.map(words).unwrap_or_default(),
            all_words,
        }
    }

    fn compare(&self, candidate: &str) -> i32 {
        let candidate = words(candidate);
        if self.pattern.is_empty() || candidate.is_empty() {
            return 0;
        }

        let mut next = 0;
        let mut score = 0;
        for word in &self.pattern {
            let mut index = next;
            while index < candidate.len() && candidate[index] < *word {
                index += 1;
            }
            if candidate.get(index) == Some(word) {
                score += 1;
                next = index + 1;
            } else if self.all_words {
                return 0;
            }
        }
        (score * 200 / (self.pattern.len() + candidate.len())) as i32
    }

    pub(crate) fn score(&self, candidate: &LocalizedString) -> i32 {
        let mut score = 0;
        for value in candidate.values().take_while(|value| !value.is_empty()) {
            score = score.max(self.compare(value));
            if score >= 100 {
                break;
            }
        }
        score
    }
}
