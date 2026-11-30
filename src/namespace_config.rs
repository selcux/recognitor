// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Selçuk Öztürk.
// This file is subject to the Common Public Attribution License Version 1.0 (CPAL-1.0).
// See the LICENSE file in the repository root for full terms, including Exhibit A and Exhibit B.

//! Project instruction-file groups from `[namespace.<name>]` tables and cwd-only discovery for
//! `namespace write`, `namespace remove`, and `doctor`.

use std::fs;
use std::path::{Path, PathBuf};

use same_file::Handle;
use toml_edit::DocumentMut;

use crate::error::{Error, Result};
use crate::harness::{Harness, normalize_file_key, validate_file_list};

/// One ordered instruction-file family from `[namespace.<name>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamespaceGroup {
    /// Table key. A human-facing label, not a vault namespace.
    pub name: String,
    /// Relative files in priority order.
    pub files: Vec<String>,
}

/// One existing instruction file in the current project, in discovery order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Absolute path derived from the current working directory. This is the path shown to the user.
    pub path: PathBuf,
    /// Resolved paths to read and replace. A symlink contributes its target name; hard-link aliases contribute every
    /// name, because replacing one hard link would leave the others with the old bytes.
    pub targets: Vec<PathBuf>,
    /// Relative path as written in the config.
    pub file: String,
    /// Index into the namespace groups, or `None` for a custom harness file.
    pub group: Option<usize>,
    /// Position in the group's priority list; 0 for a custom harness file.
    pub priority: usize,
}

/// Existing candidates and the subset `namespace write` selects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    pub candidates: Vec<Candidate>,
    /// Indices into [`Discovery::candidates`].
    pub selected: Vec<usize>,
}

/// Parses `[namespace.<name>]` from the config file. The config file must exist.
pub fn load_groups(config_path: &Path) -> Result<Vec<NamespaceGroup>> {
    crate::config::require_file(config_path)?;
    let doc = crate::config::read_document(config_path)?;
    groups_from_document(config_path, &doc)
}

fn bad_config(path: &Path, message: impl Into<String>) -> Error {
    Error::Config {
        path: path.to_path_buf(),
        message: message.into(),
    }
}

fn groups_from_document(config_path: &Path, doc: &DocumentMut) -> Result<Vec<NamespaceGroup>> {
    let Some(item) = doc.get("namespace") else {
        return Ok(Vec::new());
    };
    let Some(table) = item.as_table() else {
        return Err(bad_config(
            config_path,
            "[namespace] must be a table of namespace groups",
        ));
    };

    let mut groups = Vec::new();
    for (key, item) in table.iter() {
        let Some(entry) = item.as_table() else {
            return Err(bad_config(config_path, format!("[namespace.{key}] must be a table")));
        };
        let table_name = format!("[namespace.{key}]");
        let mut files = None;
        for (field, value) in entry.iter() {
            match field {
                "files" => {
                    let Some(array) = value.as_array() else {
                        return Err(bad_config(
                            config_path,
                            format!("{table_name}.files must be an array of strings"),
                        ));
                    };
                    let mut list = Vec::with_capacity(array.len());
                    for (i, value) in array.iter().enumerate() {
                        let Some(file) = value.as_str() else {
                            return Err(bad_config(
                                config_path,
                                format!("{table_name}.files[{i}] must be a string"),
                            ));
                        };
                        list.push(file.to_string());
                    }
                    files = Some(list);
                }
                other => {
                    return Err(bad_config(
                        config_path,
                        format!("{table_name} has unknown field {other:?}; only files is valid"),
                    ));
                }
            }
        }
        let Some(files) = files else {
            return Err(bad_config(
                config_path,
                format!("{table_name} needs a non-empty files array"),
            ));
        };
        if files.is_empty() {
            return Err(bad_config(config_path, format!("{table_name}.files must not be empty")));
        }
        validate_file_list(config_path, &table_name, &files)?;
        groups.push(NamespaceGroup {
            name: key.to_string(),
            files,
        });
    }
    Ok(groups)
}

/// Finds existing instruction files under `cwd`. No parent folder is read and nothing is created.
///
/// A namespace group's first existing file is selected for `write`. Every existing custom harness path is selected.
/// `remove` and `doctor` inspect every candidate.
pub fn discover(cwd: &Path, groups: &[NamespaceGroup], harnesses: &[Harness]) -> Result<Discovery> {
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut seen: Vec<(Handle, usize)> = Vec::new();
    let mut selected = Vec::new();

    for (index, group) in groups.iter().enumerate() {
        let mut first = true;
        for (priority, file) in group.files.iter().enumerate() {
            let Some((path, target, handle)) = existing(cwd, file)? else {
                continue;
            };
            let candidate = match seen.iter().find(|(seen, _)| seen == &handle) {
                Some((_, candidate)) => {
                    let candidate = *candidate;
                    if !candidates[candidate].targets.contains(&target) {
                        candidates[candidate].targets.push(target);
                    }
                    candidate
                }
                None => {
                    candidates.push(Candidate {
                        path,
                        targets: vec![target],
                        file: file.clone(),
                        group: Some(index),
                        priority,
                    });
                    let candidate = candidates.len() - 1;
                    seen.push((handle, candidate));
                    candidate
                }
            };
            if first {
                push_selected(&mut selected, candidate);
                first = false;
            }
        }
    }

    let covered: Vec<String> = groups
        .iter()
        .flat_map(|group| group.files.iter().map(|file| normalize_file_key(file)))
        .collect();
    let mut custom_seen: Vec<String> = Vec::new();
    for harness in harnesses {
        for file in &harness.files {
            let key = normalize_file_key(file);
            if covered.contains(&key) || custom_seen.contains(&key) {
                continue;
            }
            custom_seen.push(key);
            let Some((path, target, handle)) = existing(cwd, file)? else {
                continue;
            };
            let candidate = match seen.iter().find(|(seen, _)| seen == &handle) {
                Some((_, candidate)) => {
                    let candidate = *candidate;
                    if !candidates[candidate].targets.contains(&target) {
                        candidates[candidate].targets.push(target);
                    }
                    candidate
                }
                None => {
                    candidates.push(Candidate {
                        path,
                        targets: vec![target],
                        file: file.clone(),
                        group: None,
                        priority: 0,
                    });
                    let candidate = candidates.len() - 1;
                    seen.push((handle, candidate));
                    candidate
                }
            };
            push_selected(&mut selected, candidate);
        }
    }

    Ok(Discovery { candidates, selected })
}

fn push_selected(selected: &mut Vec<usize>, candidate: usize) {
    if !selected.contains(&candidate) {
        selected.push(candidate);
    }
}

/// The alias path, resolved write target, and file identity of an existing regular file.
fn existing(cwd: &Path, file: &str) -> Result<Option<(PathBuf, PathBuf, Handle)>> {
    let path = cwd.join(file);
    let meta = match fs::metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Error::io(&path, e)),
    };
    if !meta.is_file() {
        return Err(Error::InstructionFile {
            path: path.clone(),
            message: "is not a regular file; expected an instruction file".to_string(),
        });
    }
    let target = fs::canonicalize(&path).map_err(|e| Error::io(&path, e))?;
    let handle = Handle::from_path(&target).map_err(|e| Error::io(&path, e))?;
    Ok(Some((path, target, handle)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct Temp {
        base: PathBuf,
        cwd: PathBuf,
    }

    impl Temp {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let base = std::env::temp_dir().join(format!("recognitor-namespace-config-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            let cwd = base.join("project");
            fs::create_dir_all(&cwd).unwrap();
            Temp { base, cwd }
        }

        fn config(&self) -> PathBuf {
            self.base.join("config.toml")
        }

        fn write_config(&self, text: &str) {
            fs::write(self.config(), text).unwrap();
        }

        fn project_file(&self, name: &str) {
            let path = self.cwd.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("{name}\n")).unwrap();
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn harness(name: &str, files: &[&str]) -> Harness {
        Harness {
            name: name.to_string(),
            directory: PathBuf::from("/not/installed"),
            files: files.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    #[test]
    fn groups_keep_table_and_file_order() {
        let t = Temp::new();
        t.write_config(
            "[namespace.claude]\nfiles = [\"CLAUDE.local.md\", \"CLAUDE.md\"]\n\
             [namespace.agents]\nfiles = [\"AGENTS.override.md\", \"AGENTS.md\"]\n",
        );
        let groups = load_groups(&t.config()).unwrap();
        assert_eq!(
            groups,
            [
                NamespaceGroup {
                    name: "claude".into(),
                    files: vec!["CLAUDE.local.md".into(), "CLAUDE.md".into()]
                },
                NamespaceGroup {
                    name: "agents".into(),
                    files: vec!["AGENTS.override.md".into(), "AGENTS.md".into()]
                }
            ]
        );
    }

    #[test]
    fn no_namespace_table_means_no_groups_and_a_missing_file_is_an_error() {
        let t = Temp::new();
        let err = load_groups(&t.config()).unwrap_err();
        assert!(err.to_string().contains("needs a config file"), "{err}");
        t.write_config("[vault]\npath = \"/x\"\n");
        assert!(load_groups(&t.config()).unwrap().is_empty());
    }

    #[test]
    fn namespace_tables_reject_bad_fields_and_paths() {
        let t = Temp::new();
        for (text, needle) in [
            ("namespace = 1\n", "[namespace] must be a table"),
            ("[namespace.a]\n", "needs a non-empty files array"),
            ("[namespace.a]\nfiles = []\n", "must not be empty"),
            ("[namespace.a]\nfiles = [\"a.md\"]\nextra = true\n", "unknown field"),
            ("[namespace.a]\nfiles = [\"../a.md\"]\n", ".."),
            ("[namespace.a]\nfiles = [\"/a.md\"]\n", "absolute"),
            ("[namespace.a]\nfiles = [\"a.md\", \"./a.md\"]\n", "repeats"),
        ] {
            t.write_config(text);
            let err = load_groups(&t.config()).unwrap_err();
            assert!(err.to_string().contains(needle), "{needle}: {err}");
        }
    }

    #[test]
    fn write_selects_the_first_existing_file_and_remove_sees_every_candidate() {
        let t = Temp::new();
        t.project_file("CLAUDE.md");
        t.project_file("AGENTS.override.md");
        t.project_file("AGENTS.md");
        t.project_file("custom/EXTRA.md");
        let groups = [
            NamespaceGroup {
                name: "claude".into(),
                files: vec!["CLAUDE.local.md".into(), "CLAUDE.md".into()],
            },
            NamespaceGroup {
                name: "agents".into(),
                files: vec!["AGENTS.override.md".into(), "AGENTS.md".into()],
            },
        ];
        let harnesses = [
            harness("custom", &["custom/EXTRA.md", "AGENTS.md", "EXTRA.md"]),
            harness("also", &["custom/EXTRA.md", "OTHER.md"]),
        ];
        let discovery = discover(&t.cwd, &groups, &harnesses).unwrap();
        let files: Vec<&str> = discovery
            .candidates
            .iter()
            .map(|candidate| candidate.file.as_str())
            .collect();
        assert_eq!(
            files,
            ["CLAUDE.md", "AGENTS.override.md", "AGENTS.md", "custom/EXTRA.md"]
        );
        let selected: Vec<&str> = discovery
            .selected
            .iter()
            .map(|&i| discovery.candidates[i].file.as_str())
            .collect();
        assert_eq!(selected, ["CLAUDE.md", "AGENTS.override.md", "custom/EXTRA.md"]);
    }

    #[test]
    fn custom_harness_paths_are_relative_to_the_project_and_have_no_duplicates() {
        let t = Temp::new();
        t.project_file("AGENTS.md");
        t.project_file("MY_AGENT.md");
        let groups = [NamespaceGroup {
            name: "agents".into(),
            files: vec!["AGENTS.md".into()],
        }];
        let harnesses = [
            harness("a", &["AGENTS.md", "MY_AGENT.md"]),
            harness("b", &["./MY_AGENT.md"]),
        ];
        let discovery = discover(&t.cwd, &groups, &harnesses).unwrap();
        assert_eq!(
            discovery.candidates.iter().map(|c| c.file.as_str()).collect::<Vec<_>>(),
            ["AGENTS.md", "MY_AGENT.md"]
        );
        assert_eq!(
            discovery
                .selected
                .iter()
                .map(|&i| discovery.candidates[i].file.as_str())
                .collect::<Vec<_>>(),
            ["AGENTS.md", "MY_AGENT.md"]
        );
    }

    #[test]
    fn hard_links_are_one_candidate_and_one_selected_write() {
        let t = Temp::new();
        fs::write(t.cwd.join("AGENTS.md"), "shared\n").unwrap();
        fs::hard_link(t.cwd.join("AGENTS.md"), t.cwd.join("CLAUDE.md")).unwrap();
        let groups = [
            NamespaceGroup {
                name: "claude".into(),
                files: vec!["CLAUDE.md".into()],
            },
            NamespaceGroup {
                name: "agents".into(),
                files: vec!["AGENTS.md".into()],
            },
        ];
        let discovery = discover(&t.cwd, &groups, &[]).unwrap();
        assert_eq!(discovery.candidates.len(), 1, "{:?}", discovery.candidates);
        assert_eq!(discovery.selected, [0]);
        assert_eq!(discovery.candidates[0].path, t.cwd.join("CLAUDE.md"));
        assert_eq!(
            discovery.candidates[0].targets,
            [
                fs::canonicalize(t.cwd.join("CLAUDE.md")).unwrap(),
                fs::canonicalize(t.cwd.join("AGENTS.md")).unwrap()
            ]
        );
    }

    #[test]
    fn a_symlink_is_one_candidate_that_writes_its_target() {
        let t = Temp::new();
        fs::write(t.cwd.join("AGENTS.md"), "shared\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("AGENTS.md", t.cwd.join("CLAUDE.md")).unwrap();
        #[cfg(windows)]
        if std::os::windows::fs::symlink_file(t.cwd.join("AGENTS.md"), t.cwd.join("CLAUDE.md")).is_err() {
            return;
        }
        let groups = [
            NamespaceGroup {
                name: "claude".into(),
                files: vec!["CLAUDE.md".into()],
            },
            NamespaceGroup {
                name: "agents".into(),
                files: vec!["AGENTS.md".into()],
            },
        ];
        let discovery = discover(&t.cwd, &groups, &[]).unwrap();
        assert_eq!(discovery.candidates.len(), 1);
        assert_eq!(discovery.selected, [0]);
        assert_eq!(discovery.candidates[0].path, t.cwd.join("CLAUDE.md"));
        assert_eq!(
            discovery.candidates[0].targets,
            [fs::canonicalize(t.cwd.join("AGENTS.md")).unwrap()]
        );
    }

    #[test]
    fn a_candidate_that_is_a_directory_is_an_error_and_missing_files_are_skipped() {
        let t = Temp::new();
        fs::create_dir_all(t.cwd.join("AGENTS.md")).unwrap();
        let groups = [NamespaceGroup {
            name: "agents".into(),
            files: vec!["AGENTS.md".into()],
        }];
        let err = discover(&t.cwd, &groups, &[]).unwrap_err();
        assert!(err.to_string().contains("not a regular file"), "{err}");

        fs::remove_dir_all(t.cwd.join("AGENTS.md")).unwrap();
        let discovery = discover(&t.cwd, &groups, &[]).unwrap();
        assert!(discovery.candidates.is_empty());
        assert!(discovery.selected.is_empty());
    }
}
