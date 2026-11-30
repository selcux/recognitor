// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Selçuk Öztürk.
// This file is subject to the Common Public Attribution License Version 1.0 (CPAL-1.0).
// See the LICENSE file in the repository root for full terms, including Exhibit A and Exhibit B.

//! `recognitor namespace remove`: strip namespace blocks from project instruction files.

use std::path::PathBuf;

use crate::error::Result;
use crate::namespace_block::{self, Block};
use crate::namespace_write::Target;

/// One block removed from one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub ns: String,
    pub path: PathBuf,
}

/// What `namespace remove` changed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoveReport {
    pub files: Vec<Removed>,
}

impl RemoveReport {
    /// The stdout text: `Removed:` and one `<ns>: <path>` line per modified file.
    pub fn render(&self) -> String {
        if self.files.is_empty() {
            return String::new();
        }
        let mut out = String::from("Removed:\n");
        for file in &self.files {
            out.push_str(&format!("{}: {}\n", file.ns, file.path.display()));
        }
        out
    }
}

/// Deletes every complete namespace block from every target. All targets must already have passed preflight.
pub fn remove(targets: &[Target]) -> Result<RemoveReport> {
    let mut report = RemoveReport::default();
    for target in targets {
        let Block::Complete(span) = &target.block else {
            continue;
        };
        let bytes = namespace_block::remove_block(&target.bytes, span);
        for path in &target.candidate.targets {
            crate::write::replace_file(path, &bytes).map_err(|e| crate::error::Error::io(&target.candidate.path, e))?;
        }
        report.files.push(Removed {
            ns: span.marker.ns.clone(),
            path: target.candidate.path.clone(),
        });
    }
    Ok(report)
}
