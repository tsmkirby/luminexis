//! Compare the shipped callbacks against migrations through native history import.
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};

use lx_history::{
    History, ImageMetadata, ImportedHistory, ImportedRow, Instance, IopOrder, LoadOptions,
    OrderVersion,
};

const FIXTURE: &str = "legacy-fixture";

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn main() {
    let path = std::env::args().nth(1).expect("legacy capture TSV path");
    let stream = BufReader::new(std::fs::File::open(path).unwrap());
    let mut cases: BTreeMap<_, _> = include_str!("../oracle/legacy-layouts.txt")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut fields = line.split_whitespace();
            let operation = fields.next().unwrap();
            let version: i32 = fields.next().unwrap().parse().unwrap();
            let size: usize = fields.next().unwrap().parse().unwrap();
            ((operation.to_owned(), version, size), 0_u8)
        })
        .collect();
    let mut accepted = 0;
    let mut rejected = 0;
    let mut failures = 0;
    for line in stream.lines() {
        let line = line.unwrap();
        let fields: Vec<_> = line.split('\t').collect();
        if fields[0] != "V" {
            continue;
        }
        let operation = fields[1];
        let version = fields[2].parse().unwrap();
        let target: i32 = fields[3].parse().unwrap();
        let pattern: u8 = fields[4].parse().unwrap();
        let status: i32 = fields[5].parse().unwrap();
        let params = hex(fields[6]);
        let patterns = cases
            .get_mut(&(operation.to_owned(), version, params.len()))
            .unwrap();
        assert!(pattern < 3 && *patterns & (1 << pattern) == 0);
        *patterns |= 1 << pattern;
        let input = ImportedRow {
            instance: Instance::base(operation),
            version,
            enabled: true,
            params,
            blend_version: 0,
            blend: Vec::new(),
            instance_name: FIXTURE.to_owned(),
            hand_edited: true,
        };
        let history = History::load_import(
            ImageMetadata::default(),
            LoadOptions::default(),
            ImportedHistory {
                rows: vec![input],
                history_end: 1,
                order: IopOrder::builtin(OrderVersion::V50Jpeg).unwrap(),
                auto_presets_applied: true,
                masks_history: Vec::new(),
            },
        )
        .unwrap();
        let migrated = history
            .active_rows()
            .iter()
            .find(|row| row.instance_name == FIXTURE);
        let exact = if status == 1 {
            rejected += 1;
            migrated.is_none()
                && (!history.import_issues().is_empty()
                    || !lx_history::modules()[operation].records_history())
        } else {
            accepted += 1;
            let expected = hex(fields[7]);
            migrated.is_some_and(|row| row.version == target && row.params == expected)
        };
        if !exact {
            failures += 1;
            eprintln!(
                "{operation} v{version}, pattern {pattern}, oracle status {status}, native issues {:?}",
                history.import_issues()
            );
            if let Some(row) = migrated {
                let expected = hex(fields[7]);
                let differing_words: Vec<_> = row
                    .params
                    .chunks(4)
                    .zip(expected.chunks(4))
                    .enumerate()
                    .filter(|(_, (a, b))| a != b)
                    .map(|(i, _)| i)
                    .collect();
                eprintln!(
                    "  lengths {} and {}, differing words {differing_words:?}",
                    row.params.len(),
                    expected.len()
                );
            }
        }
    }
    assert!(cases.values().all(|patterns| *patterns == 0b111));
    println!(
        "{} version cases: {accepted} conversions, {rejected} rejections, {failures} mismatches",
        cases.len()
    );
    if failures != 0 {
        std::process::exit(1);
    }
}
