// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Selçuk Öztürk.
// This file is subject to the Common Public Attribution License Version 1.0 (CPAL-1.0).
// See the LICENSE file in the repository root for full terms, including Exhibit A and Exhibit B.

//! The namespace part of `recognitor doctor`: classify existing project blocks against their stored namespaces.

use std::collections::HashMap;
use std::fs;

use crate::error::{Error, Result};
use crate::harness::FileState;
use crate::index::Index;
use crate::namespace::Payload;
use crate::namespace_block::{self, Block};
use crate::namespace_config::Discovery;

/// One checked namespace block. `ns` is `None` only when malformed markers cannot supply one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub ns: Option<String>,
    pub file: String,
    pub state: NamespaceState,
}

/// The state of one namespace block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamespaceState {
    UpToDate,
    OutOfDate,
    Misconfigured,
    Unavailable,
}

impl NamespaceState {
    fn mark(self) -> &'static str {
        match self {
            NamespaceState::UpToDate => "+",
            NamespaceState::OutOfDate => "\u{2191}", // ↑
            NamespaceState::Misconfigured => "?",
            NamespaceState::Unavailable => "\u{00d7}", // ×
        }
    }

    fn failed(self) -> bool {
        self != NamespaceState::UpToDate
    }
}

/// Namespace rows for `doctor`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NamespaceReport {
    pub rows: Vec<Row>,
}

impl NamespaceReport {
    pub fn failed(&self) -> bool {
        self.rows.iter().any(|row| row.state.failed())
    }

    /// One row per file with a namespace marker. A file with no marker is silent.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for row in &self.rows {
            match &row.ns {
                Some(ns) => out.push_str(&format!("namespace {} {} {}\n", ns, row.file, row.state.mark())),
                None => out.push_str(&format!("namespace {} {}\n", row.file, row.state.mark())),
            }
        }
        out
    }
}

enum Loaded {
    Payload(Payload),
    Unavailable,
}

/// Compiles each distinct stored namespace once and classifies every marked candidate in discovery order.
pub fn doctor(index: &mut Index, discovery: &Discovery) -> Result<NamespaceReport> {
    let mut cache: HashMap<String, Loaded> = HashMap::new();
    let mut rows = Vec::new();
    for candidate in &discovery.candidates {
        let Some(path) = candidate.targets.first() else {
            continue;
        };
        let bytes = fs::read(path).map_err(|e| Error::io(&candidate.path, e))?;
        let marker = match namespace_block::block(&bytes) {
            Block::None => continue,
            Block::Misconfigured => {
                rows.push(Row {
                    ns: None,
                    file: candidate.file.clone(),
                    state: NamespaceState::Misconfigured,
                });
                continue;
            }
            Block::Complete(span) => span.marker,
        };

        if !cache.contains_key(&marker.ns) {
            let loaded = match index.namespace_payload(&marker.ns) {
                Ok(payload) => Loaded::Payload(payload),
                Err(Error::NoNamespace { .. } | Error::BootstrapNotANamespace) => Loaded::Unavailable,
                Err(e) => return Err(e),
            };
            cache.insert(marker.ns.clone(), loaded);
        }
        let state = match cache.get(&marker.ns) {
            Some(Loaded::Payload(payload)) => {
                match namespace_block::classify_bytes(&bytes, &payload.ns, payload.text.as_bytes()) {
                    FileState::UpToDate => NamespaceState::UpToDate,
                    FileState::BlockAbsent | FileState::OutOfDate | FileState::Misconfigured => {
                        NamespaceState::OutOfDate
                    }
                    FileState::Missing => NamespaceState::Unavailable,
                }
            }
            Some(Loaded::Unavailable) | None => NamespaceState::Unavailable,
        };
        rows.push(Row {
            ns: Some(marker.ns),
            file: candidate.file.clone(),
            state,
        });
    }
    Ok(NamespaceReport { rows })
}
