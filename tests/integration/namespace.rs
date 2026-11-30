//! `recognitor namespace <ns>` (doc 07 §12): the CLI twin of `load_namespace`.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Scratch {
    base: PathBuf,
    vault: PathBuf,
    project: PathBuf,
    db: PathBuf,
    config: PathBuf,
}

impl Scratch {
    fn new(files: &[(&str, &str)]) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base = std::env::temp_dir().join(format!("recognitor-namespace-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let vault = base.join("vault");
        fs::create_dir_all(&vault).unwrap();
        for (rel, text) in files {
            let path = vault.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let project = base.join("project");
        fs::create_dir_all(&project).unwrap();
        let s = Scratch {
            base: base.clone(),
            vault,
            project,
            db: base.join("index.db"),
            config: base.join("config.toml"),
        };
        // Deliberately no config file: the print command needs only a vault.
        s
    }

    fn write_config(&self, text: &str) {
        fs::write(&self.config, text).unwrap();
    }

    fn project_file(&self, name: &str, text: &str) {
        let path = self.project.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn vault_file(&self, name: &str, text: &str) {
        let path = self.vault.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_recognitor"));
        command
            .current_dir(&self.project)
            .env("RECOGNITOR_DB", &self.db)
            .env("RECOGNITOR_CONFIG", &self.config)
            .env_remove("RECOGNITOR_VAULT");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command()
            .args(args)
            .arg("--vault")
            .arg(&self.vault)
            .output()
            .unwrap()
    }

    fn run_without_vault(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn namespace_prints_the_entry_payload() {
    let s = Scratch::new(&[(
        "backend/index.md",
        "---\nsummary: Entry.\n---\n# Backend\n\nStart here.\n\n## Relations\n- indexes [[Auth Flow]]\n",
    )]);

    let out = s.run(&["namespace", "backend"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "# Backend\n\nStart here.\n\n## Relations\n- indexes [[Auth Flow]]\n\nPass ns: \"backend\" to search.\n"
    );
    assert_eq!(stderr(&out), "");
}

#[test]
fn namespace_uses_the_folder_spelling_and_prints_the_fallback_list() {
    let s = Scratch::new(&[("Shelf/Item.md", "# Item\n\nAn item.\n")]);

    let out = s.run(&["namespace", "SHELF"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "No index.md in \"Shelf\". Its notes:\n- Shelf/Item\n  An item.\n"
    );
}

#[test]
fn namespace_reports_the_same_errors_as_load_namespace() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);

    let out = s.run(&["namespace", "bootstrap"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: bootstrap is not loaded with load_namespace: call load_bootstrap for the standing instructions\n"
    );

    let out = s.run(&["namespace", "nope"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: No namespace \"nope\". Namespaces: \"backend\".\n");
}

#[test]
fn namespace_write_appends_the_block_and_reports_once() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.project_file("AGENTS.md", "# Project\n");
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.md\"]\n");

    let payload = stdout(&s.run(&["namespace", "backend"]));
    let block = recognitor::namespace_block::render_block("backend", payload.as_bytes());
    let expected = [b"# Project\n".as_slice(), &block].concat();

    let out = s.run(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("Wrote:\nbackend: {}\n", s.project.join("AGENTS.md").display())
    );
    assert_eq!(stderr(&out), "");
    assert_eq!(fs::read(s.project.join("AGENTS.md")).unwrap(), expected);

    let out = s.run(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
    assert_eq!(fs::read(s.project.join("AGENTS.md")).unwrap(), expected);
}

#[test]
fn namespace_write_replaces_a_stale_or_different_namespace_and_keeps_the_rest() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    let payload = stdout(&s.run(&["namespace", "backend"]));
    let old = [
        b"before\n\n".as_slice(),
        &recognitor::namespace_block::render_block("other", payload.as_bytes()),
        b"\nafter\n".as_slice(),
    ]
    .concat();
    s.project_file("AGENTS.md", "");
    fs::write(s.project.join("AGENTS.md"), &old).unwrap();
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.md\"]\n");

    let out = s.run(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let expected = [
        b"before\n\n".as_slice(),
        &recognitor::namespace_block::render_block("backend", payload.as_bytes()),
        b"\nafter\n".as_slice(),
    ]
    .concat();
    assert_eq!(fs::read(s.project.join("AGENTS.md")).unwrap(), expected);
}

#[test]
fn namespace_write_selects_the_first_file_and_warns_about_a_lower_block() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    let payload = stdout(&s.run(&["namespace", "backend"]));
    s.project_file("AGENTS.override.md", "override\n");
    let old = recognitor::namespace_block::render_block("backend", b"old payload\n");
    s.project_file("AGENTS.md", "shared\n");
    fs::write(s.project.join("AGENTS.md"), [b"shared\n".as_slice(), &old].concat()).unwrap();
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.override.md\", \"AGENTS.md\"]\n");

    let out = s.run(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("Wrote:\nbackend: {}\n", s.project.join("AGENTS.override.md").display())
    );
    assert!(
        stderr(&out).contains("AGENTS.md also holds a namespace block"),
        "{}",
        stderr(&out)
    );
    assert_eq!(
        fs::read(s.project.join("AGENTS.override.md")).unwrap(),
        [
            b"override\n".as_slice(),
            &recognitor::namespace_block::render_block("backend", payload.as_bytes())
        ]
        .concat()
    );
    assert_eq!(
        fs::read(s.project.join("AGENTS.md")).unwrap(),
        [b"shared\n".as_slice(), &old].concat()
    );
}

#[test]
fn namespace_write_uses_uncovered_harness_files_without_an_installed_directory() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.project_file("MY_AGENT.md", "mine\n");
    let absent = s.base.join("not-installed");
    s.write_config(&format!(
        "[harness.tool]\ndirectory = \"{}\"\nfiles = [\"MY_AGENT.md\"]\n",
        absent.display().to_string().replace('\\', "/")
    ));
    let payload = stdout(&s.run(&["namespace", "backend"]));

    let out = s.run(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        fs::read(s.project.join("MY_AGENT.md")).unwrap(),
        [
            b"mine\n".as_slice(),
            &recognitor::namespace_block::render_block("backend", payload.as_bytes())
        ]
        .concat()
    );
    assert!(!absent.exists());
}

#[test]
fn namespace_write_checks_every_selected_file_before_editing_any() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.project_file("GOOD.md", "good\n");
    s.project_file("BROKEN.md", "<!-- recognitor namespace end -->\n");
    s.write_config(
        "[namespace.good]\nfiles = [\"GOOD.md\"]\n\
         [namespace.broken]\nfiles = [\"BROKEN.md\"]\n",
    );

    let out = s.run_without_vault(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(stderr(&out).contains("misconfigured"), "{}", stderr(&out));
    assert_eq!(fs::read(s.project.join("GOOD.md")).unwrap(), b"good\n");
}

#[test]
fn namespace_write_refuses_a_payload_that_contains_a_marker() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n\n<!-- recognitor namespace end -->\n")]);
    s.project_file("AGENTS.md", "mine\n");
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.md\"]\n");

    let out = s.run(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("namespace payload contains a marker line"),
        "{}",
        stderr(&out)
    );
    assert_eq!(fs::read(s.project.join("AGENTS.md")).unwrap(), b"mine\n");
}

#[test]
fn namespace_write_of_an_unknown_namespace_changes_nothing() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.project_file("AGENTS.md", "mine\n");
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.md\"]\n");

    let out = s.run(&["namespace", "write", "nope"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(stderr(&out).contains("No namespace \"nope\""), "{}", stderr(&out));
    assert_eq!(fs::read(s.project.join("AGENTS.md")).unwrap(), b"mine\n");
}

#[test]
fn namespace_write_without_a_candidate_fails_before_the_vault() {
    let s = Scratch::new(&[]);
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.md\"]\n");

    let out = s.run_without_vault(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let text = stderr(&out);
    assert!(text.contains("no project instruction file found"), "{text}");
    assert!(text.contains(&s.project.display().to_string()), "{text}");
    assert!(text.contains("config.example.toml"), "{text}");
}

#[test]
fn namespace_write_updates_hard_links_without_reporting_twice() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.project_file("AGENTS.md", "shared\n");
    fs::hard_link(s.project.join("AGENTS.md"), s.project.join("CLAUDE.md")).unwrap();
    s.write_config(
        "[namespace.claude]\nfiles = [\"CLAUDE.md\"]\n\
         [namespace.agents]\nfiles = [\"AGENTS.md\"]\n",
    );
    let payload = stdout(&s.run(&["namespace", "backend"]));

    let out = s.run(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("Wrote:\nbackend: {}\n", s.project.join("CLAUDE.md").display())
    );
    let expected = [
        b"shared\n".as_slice(),
        &recognitor::namespace_block::render_block("backend", payload.as_bytes()),
    ]
    .concat();
    assert_eq!(fs::read(s.project.join("CLAUDE.md")).unwrap(), expected);
    assert_eq!(fs::read(s.project.join("AGENTS.md")).unwrap(), expected);
}

#[cfg(windows)]
#[test]
fn namespace_write_keeps_a_symlink() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.project_file("AGENTS.md", "shared\n");
    if std::os::windows::fs::symlink_file(s.project.join("AGENTS.md"), s.project.join("CLAUDE.md")).is_err() {
        return;
    }
    s.write_config(
        "[namespace.claude]\nfiles = [\"CLAUDE.md\"]\n\
         [namespace.agents]\nfiles = [\"AGENTS.md\"]\n",
    );
    let payload = stdout(&s.run(&["namespace", "backend"]));

    let out = s.run(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        fs::symlink_metadata(s.project.join("CLAUDE.md"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read(s.project.join("AGENTS.md")).unwrap(),
        [
            b"shared\n".as_slice(),
            &recognitor::namespace_block::render_block("backend", payload.as_bytes())
        ]
        .concat()
    );
}

#[cfg(unix)]
#[test]
fn namespace_write_keeps_a_symlink() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.project_file("AGENTS.md", "shared\n");
    std::os::unix::fs::symlink("AGENTS.md", s.project.join("CLAUDE.md")).unwrap();
    s.write_config(
        "[namespace.claude]\nfiles = [\"CLAUDE.md\"]\n\
         [namespace.agents]\nfiles = [\"AGENTS.md\"]\n",
    );
    let payload = stdout(&s.run(&["namespace", "backend"]));

    let out = s.run(&["namespace", "write", "backend"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        fs::symlink_metadata(s.project.join("CLAUDE.md"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read(s.project.join("AGENTS.md")).unwrap(),
        [
            b"shared\n".as_slice(),
            &recognitor::namespace_block::render_block("backend", payload.as_bytes())
        ]
        .concat()
    );
}

#[test]
fn namespace_remove_strips_every_candidate_without_a_vault() {
    let s = Scratch::new(&[]);
    let first = recognitor::namespace_block::render_block("backend", b"one\n");
    let second = recognitor::namespace_block::render_block("other", b"two\n");
    s.project_file("AGENTS.override.md", "override\n");
    fs::write(
        s.project.join("AGENTS.override.md"),
        [b"override\n".as_slice(), &first].concat(),
    )
    .unwrap();
    fs::write(s.project.join("AGENTS.md"), [b"shared\n".as_slice(), &second].concat()).unwrap();
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.override.md\", \"AGENTS.md\"]\n");

    let out = s.run_without_vault(&["namespace", "remove"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!(
            "Removed:\nbackend: {}\nother: {}\n",
            s.project.join("AGENTS.override.md").display(),
            s.project.join("AGENTS.md").display()
        )
    );
    assert_eq!(stderr(&out), "");
    assert_eq!(fs::read(s.project.join("AGENTS.override.md")).unwrap(), b"override\n");
    assert_eq!(fs::read(s.project.join("AGENTS.md")).unwrap(), b"shared\n");

    let out = s.run_without_vault(&["namespace", "remove"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
}

#[test]
fn namespace_remove_checks_every_file_before_editing_any() {
    let s = Scratch::new(&[]);
    let good = [
        b"good\n".as_slice(),
        &recognitor::namespace_block::render_block("backend", b"one\n"),
    ]
    .concat();
    s.project_file("GOOD.md", "");
    fs::write(s.project.join("GOOD.md"), &good).unwrap();
    s.project_file("BROKEN.md", "<!-- recognitor namespace end -->\n");
    s.write_config(
        "[namespace.good]\nfiles = [\"GOOD.md\"]\n\
         [namespace.broken]\nfiles = [\"BROKEN.md\"]\n",
    );

    let out = s.run_without_vault(&["namespace", "remove"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(stderr(&out).contains("misconfigured"), "{}", stderr(&out));
    assert_eq!(fs::read(s.project.join("GOOD.md")).unwrap(), good);
}

#[test]
fn namespace_remove_without_a_candidate_fails_before_the_vault() {
    let s = Scratch::new(&[]);
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.md\"]\n");

    let out = s.run_without_vault(&["namespace", "remove"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("no project instruction file found"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn doctor_is_silent_for_project_files_without_namespace_markers() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.vault_file("bootstrap/index.md", "# Bootstrap\n");
    s.project_file("AGENTS.md", "mine\n");
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.md\"]\n");

    let out = s.run(&["doctor"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
}

#[test]
fn doctor_reports_an_up_to_date_namespace_block() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.vault_file("bootstrap/index.md", "# Bootstrap\n");
    let payload = stdout(&s.run(&["namespace", "backend"]));
    let block = recognitor::namespace_block::render_block("backend", payload.as_bytes());
    s.project_file("AGENTS.md", "");
    fs::write(s.project.join("AGENTS.md"), &block).unwrap();
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.md\"]\n");

    let out = s.run(&["doctor"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "namespace backend AGENTS.md +\n");
    assert_eq!(stderr(&out), "");
}

#[test]
fn doctor_reports_stale_malformed_and_unavailable_namespaces_and_keeps_going() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.vault_file("bootstrap/index.md", "# Bootstrap\n");
    s.project_file("MALFORMED.md", "<!-- recognitor namespace end -->\n");
    let gone = recognitor::namespace_block::render_block("gone", b"old\n");
    s.project_file("GONE.md", "");
    fs::write(s.project.join("GONE.md"), &gone).unwrap();
    let stale = recognitor::namespace_block::render_block("backend", b"old\n");
    s.project_file("STALE.md", "");
    fs::write(s.project.join("STALE.md"), &stale).unwrap();
    s.write_config(
        "[namespace.malformed]\nfiles = [\"MALFORMED.md\"]\n\
         [namespace.gone]\nfiles = [\"GONE.md\"]\n\
         [namespace.stale]\nfiles = [\"STALE.md\"]\n",
    );

    let out = s.run(&["doctor"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "namespace MALFORMED.md ?\nnamespace gone GONE.md \u{00d7}\nnamespace backend STALE.md \u{2191}\n"
    );
    assert_eq!(stderr(&out), "");
}

#[test]
fn doctor_checks_lower_priority_namespace_files_too() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);
    s.vault_file("bootstrap/index.md", "# Bootstrap\n");
    let payload = stdout(&s.run(&["namespace", "backend"]));
    let current = recognitor::namespace_block::render_block("backend", payload.as_bytes());
    let stale = recognitor::namespace_block::render_block("backend", b"old\n");
    s.project_file("AGENTS.override.md", "");
    fs::write(s.project.join("AGENTS.override.md"), &current).unwrap();
    s.project_file("AGENTS.md", "");
    fs::write(s.project.join("AGENTS.md"), &stale).unwrap();
    s.write_config("[namespace.agents]\nfiles = [\"AGENTS.override.md\", \"AGENTS.md\"]\n");

    let out = s.run(&["doctor"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "namespace backend AGENTS.override.md +\nnamespace backend AGENTS.md \u{2191}\n"
    );
}

#[test]
fn namespace_needs_exactly_one_argument() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);

    for (args, message) in [
        (&["namespace"][..], "namespace needs a namespace"),
        (&["namespace", "write"], "namespace write needs a namespace"),
        (&["namespace", "backend", "extra"], "unexpected argument: extra"),
        (&["namespace", "remove", "extra"], "unexpected argument: extra"),
    ] {
        let out = s.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "");
        assert!(
            stderr(&out).starts_with(&format!("error: {message}\n")),
            "{args:?}: {}",
            stderr(&out)
        );
    }
}
