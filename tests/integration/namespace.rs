//! `recognitor namespace <ns>` (doc 07 §12): the CLI twin of `load_namespace`.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Scratch {
    base: PathBuf,
    vault: PathBuf,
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
        let s = Scratch {
            base: base.clone(),
            vault,
            db: base.join("index.db"),
            config: base.join("config.toml"),
        };
        // Deliberately no config file: the print command needs only a vault.
        fs::create_dir_all(&s.base).unwrap();
        s
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_recognitor"));
        command
            .args(args)
            .arg("--vault")
            .arg(&self.vault)
            .env("RECOGNITOR_DB", &self.db)
            .env("RECOGNITOR_CONFIG", &self.config)
            .env_remove("RECOGNITOR_VAULT");
        command.output().unwrap()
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
fn namespace_needs_exactly_one_argument() {
    let s = Scratch::new(&[("backend/index.md", "# Backend\n")]);

    for (args, message) in [
        (&["namespace"][..], "namespace needs a namespace"),
        (&["namespace", "backend", "extra"], "unexpected argument: extra"),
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
