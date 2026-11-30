// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Selçuk Öztürk.
// This file is subject to the Common Public Attribution License Version 1.0 (CPAL-1.0).
// See the LICENSE file in the repository root for full terms, including Exhibit A and Exhibit B.

//! `recognitor namespace write <ns>`: put the current namespace payload into project instruction files.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::harness::FileState;
use crate::index::Index;
use crate::namespace_block::{self, Block};
use crate::namespace_config::{Candidate, Discovery};

/// One selected instruction file, read and checked before any namespace file is edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub candidate: Candidate,
    pub bytes: Vec<u8>,
    pub block: Block,
}

/// Selected files and warnings, ready before the vault is opened and the payload compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    pub targets: Vec<Target>,
    pub warnings: Vec<PathBuf>,
}

/// What `namespace write` changed and what it noticed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteReport {
    pub ns: String,
    pub files: Vec<PathBuf>,
    pub warnings: Vec<PathBuf>,
}

impl WriteReport {
    /// The stdout text: `Wrote:` and one `<ns>: <path>` line per modified file.
    pub fn render(&self) -> String {
        if self.files.is_empty() {
            return String::new();
        }
        let mut out = String::from("Wrote:\n");
        for path in &self.files {
            out.push_str(&format!("{}: {}\n", self.ns, path.display()));
        }
        out
    }
}

/// Reads selected targets from their resolved write paths. A malformed namespace block stops before any edit.
pub fn read_targets(candidates: &[Candidate]) -> Result<Vec<Target>> {
    let mut targets = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let Some(path) = candidate.targets.first() else {
            continue;
        };
        let bytes = fs::read(path).map_err(|e| Error::io(&candidate.path, e))?;
        let block = namespace_block::block(&bytes);
        if matches!(block, Block::Misconfigured) {
            return Err(Error::InstructionFile {
                path: candidate.path.clone(),
                message: "the namespace block is misconfigured; the file was not changed. Fix it by hand.".to_string(),
            });
        }
        targets.push(Target {
            candidate: candidate.clone(),
            bytes,
            block,
        });
    }
    Ok(targets)
}

/// Reads and checks every selected file before the vault is opened.
///
/// A lower-priority file that already holds a complete namespace block is collected as a warning because the harness
/// may load both files.
pub fn prepare(cwd: &Path, discovery: &Discovery) -> Result<Prepared> {
    let selected: Vec<Candidate> = discovery
        .selected
        .iter()
        .map(|&index| discovery.candidates[index].clone())
        .collect();
    if selected.is_empty() {
        return Err(Error::NoProjectInstruction { cwd: cwd.to_path_buf() });
    }
    Ok(Prepared {
        targets: read_targets(&selected)?,
        warnings: duplicate_warnings(discovery),
    })
}

/// Writes `ns` into the prepared files. The payload is compiled once, after every file has passed preflight.
pub fn write(index: &mut Index, prepared: &Prepared, ns: &str) -> Result<WriteReport> {
    let payload = index.namespace_payload(ns)?;
    if namespace_block::has_marker_line(payload.text.as_bytes()) {
        return Err(Error::NamespacePayloadHasMarker);
    }

    let mut files = Vec::new();
    for target in &prepared.targets {
        let new_bytes = match namespace_block::classify_bytes(&target.bytes, &payload.ns, payload.text.as_bytes()) {
            FileState::UpToDate => continue,
            FileState::BlockAbsent => {
                namespace_block::append_block(&target.bytes, &payload.ns, payload.text.as_bytes())
            }
            FileState::OutOfDate => match &target.block {
                Block::Complete(span) => {
                    namespace_block::replace_block(&target.bytes, span, &payload.ns, payload.text.as_bytes())
                }
                Block::None | Block::Misconfigured => continue,
            },
            FileState::Misconfigured | FileState::Missing => continue,
        };
        for path in &target.candidate.targets {
            crate::write::replace_file(path, &new_bytes).map_err(|e| Error::io(&target.candidate.path, e))?;
        }
        files.push(target.candidate.path.clone());
    }

    Ok(WriteReport {
        ns: payload.ns,
        files,
        warnings: prepared.warnings.clone(),
    })
}

/// Complete namespace blocks in lower-priority files of a group whose first file was selected for writing.
fn duplicate_warnings(discovery: &Discovery) -> Vec<PathBuf> {
    let selected: HashSet<usize> = discovery.selected.iter().copied().collect();
    let mut warnings = Vec::new();
    for (index, candidate) in discovery.candidates.iter().enumerate() {
        if !selected.contains(&index) {
            continue;
        }
        let Some(group) = candidate.group else {
            continue;
        };
        for (other_index, other) in discovery.candidates.iter().enumerate() {
            if selected.contains(&other_index) || other.group != Some(group) || other.priority <= candidate.priority {
                continue;
            }
            let Some(path) = other.targets.first() else {
                continue;
            };
            let Ok(bytes) = fs::read(path) else {
                continue;
            };
            if matches!(namespace_block::block(&bytes), Block::Complete(_)) {
                warnings.push(other.path.clone());
            }
        }
    }
    warnings
}
