# Improvement of injection guarantee bootstrap and namespace loading

This is a temporary file to discuss and document the improvements made to the injection guarantee bootstrap and namespace loading.
After the changes, this file will be removed and the content will be moved to the main documentation.

## Bootstrap

`recognitor bootstrap` prints the compiled payload. Session-start hooks keep using that command. `recognitor bootstrap --list` is unchanged.

`recognitor doctor` is the read-only check of the bootstrap block in harness instruction files and the namespace blocks in the current project's instruction files. The bootstrap part is unchanged. The namespace part is described below.

`recognitor bootstrap write <harness>...` inserts the block, or replaces it when the bytes differ.
`recognitor bootstrap remove <harness>...` strips the block.

For now, `write` and `remove` require at least one harness name. Later, no name means every harness in the config.

### Harness config

Harnesses live in the same `config.toml` as the other settings: the file from `ProjectDirs::config_local_dir()`, or the path in `RECOGNITOR_CONFIG`. The file is the only source of harness declarations. The four common harnesses are the default content of that file, described below. They are not a fallback inside the binary.

A command that can finish without declarations treats a missing config file as an empty document. For example, `recognitor search <query> --vault <path>` works with no config file. A command that needs declarations treats a missing file as an error and stops before it opens the vault or edits a file. This covers `doctor`, `bootstrap write`, `bootstrap remove`, `namespace write`, and `namespace remove`. An existing empty file is not missing. The error names the expected path and points to `config.example.toml` in the Recognitor repository, `https://gitlab.com/selcux/recognitor/-/blob/main/config.example.toml`. A command that needs a vault and finds none keeps its existing error, which also points to that example.

Scalar keys stay `section.name` (`vault.path`, `db.path`, `bootstrap.max_tokens`, `read.max_tokens`). `config get` and `config set` do not read or write harness entries. They leave a harness table in the file as it is, the same way a `set` already keeps unknown keys.

One table per harness, keyed by the name the CLI accepts:

```toml
[harness.my-tool]
directory = "~/.my-tool"
files = ["AGENTS.md"]
```

- `directory` is a string. It is a full path: home-relative (`~/.claude`) or absolute (`c:\bin\my_harness`). The value shows where the directory hangs from.
- `files` is an array of strings. It is optional. Omitted or `[]` means one file, `AGENTS.md`, in that directory. A non-empty array is the whole list: those files only.
- No other field is valid. A typo such as `file` is an error, so it cannot fall through to `AGENTS.md`.

#### Pre-defined harnesses

The default `config.toml` content lists these four harnesses, in this order. A file set up with that content declares them; a missing file declares none.

| Name | Directory | Files | On Windows |
| :--- | :--- | :--- | :--- |
| `claude` | `~/.claude` | `CLAUDE.md` | `%USERPROFILE%\.claude\CLAUDE.md` |
| `antigravity` | `~/.gemini` | omitted, so `AGENTS.md` | `%USERPROFILE%\.gemini\AGENTS.md` |
| `codex` | `~/.codex` | omitted, so `AGENTS.md` | `%USERPROFILE%\.codex\AGENTS.md` |
| `opencode` | `~/.config/opencode` | omitted, so `AGENTS.md` | `%USERPROFILE%\.config\opencode\AGENTS.md` |

They are ordinary `[harness.<name>]` tables. The binary has no hardcoded harness list and no overlay. It reads exactly the tables in the file. A table that is absent means that harness does not exist.

Codex's own global scope reads `AGENTS.override.md` in that directory when the file exists, and `AGENTS.md` otherwise. The `files` list names `AGENTS.md`. The override stays out of `files`, because a missing named file is an error and the override is usually absent.

OpenCode's path is `%USERPROFILE%\.config\opencode`, the path `opencode debug paths` reports, not `%APPDATA%\opencode`.

These are the directories in the default content. `CODEX_HOME`, `XDG_CONFIG_HOME`, and `OPENCODE_CONFIG_DIR` are not read. A harness whose directory was moved gets a new `directory` in the config file.

Each table is complete on its own:

- `[harness.claude]` with `directory` but no `files` uses `AGENTS.md`. It does not inherit `CLAUDE.md` from anywhere. To use Claude's file, write `files = ["CLAUDE.md"]`.
- A new name is a new table. Its `directory` is required.
- Names that differ only by case are an error.
- A name is ASCII lowercase letters, digits, and hyphens, and it starts with a letter. The CLI matches it case-insensitively and reports the canonical spelling. `Claude` selects `claude`.
- Tables keep the order they have in the file. `doctor`, `write`, and `remove` walk that order.

There is no `enabled` field. A harness whose directory is absent is skipped.

Recognitor does not rewrite `config.toml` to add or materialize harness tables. The tables are part of the file; a missing table means the harness is not configured.

#### Directory resolution

`directory` has two forms.

- A home-relative path starts with `~`, then `/` or `\`, then the rest. `~/.claude` and `~\.claude` are the same path. `~` is the user profile from `directories::BaseDirs::home_dir()`: `%USERPROFILE%` on Windows, `$HOME` on Unix. On Windows, `~/.claude` resolves to `%USERPROFILE%\.claude`. `~` alone, or `~` plus a username, is an error.
- An absolute path is used as given. `c:\bin\my_harness` and `D:\apps\claude` stay on that drive. A test config points at a temp folder the same way.

A path with no `~` and no drive or root, such as `.claude` or `bin\my_harness`, is an error. It does not say whether it hangs off the user profile or the current folder, and Recognitor does not guess from the current folder. An empty `directory` is an error. A `~` path with no user profile is an error. An absolute path does not need one.

A harness whose directory is absent is not installed. `doctor`, `write`, and `remove` skip it. They do not create the directory, and the absence is not an error. When every named harness is skipped, `write` and `remove` change nothing and exit 0. A path that exists and is not a directory is an error, and `write` and `remove` exit before any edit.

#### Files

Each `files` entry is a relative path inside the harness directory.

- Absolute, empty, or a `..` component is an error.
- A repeated path in one harness is an error.
- An installed harness has its directory. A named instruction file that is missing inside that directory is an error. `write` and `remove` exit before they edit any file. `doctor` reports the missing file.

#### When a bad table fails

`doctor`, `write`, and `remove` read this table first and exit before any edit when the file is missing, the table is not a table, a field is the wrong type, a name or path is illegal, or a named harness has no table in the config file. `search`, `config get`, and `config set` do not interpret harness fields. A TOML syntax error still fails every command that parses the file, as it does today.

A harness name that no table declares is an error. `write` and `remove` exit before they edit any file.

When this note moves into the main docs, doc 07 §12 needs one sentence: harness entries are `[harness.<name>]` tables, and they are not `config get/set` keys.

### Markers

The block is two lines around the payload:

```markdown
<!-- recognitor bootstrap sha=<64 hex> -->
...compiled payload...
<!-- recognitor bootstrap end -->
```

The sha is the full SHA-256 of the bytes between those lines. `doctor` and `write` hash those bytes and compare them with the current compiled payload. A stamp that disagrees with the bytes means the block is out of date.

`write` refuses when the compiled payload itself contains either marker line, and it changes no file. A block that contained its own end line would be misconfigured as soon as it was written.

### File states

| Markers | Bytes | State |
| :--- | :--- | :--- |
| Neither line |  | Block absent |
| Both lines | Hash matches the current payload | Up to date |
| Both lines | Hash differs, or the stamp disagrees with the bytes | Out of date |
| One line |  | Misconfigured |

### `recognitor doctor`

`doctor` reads the config and skips every harness that is not installed. For each remaining file it reports one state from the table above.

For a missing block or an out-of-date block, it suggests `recognitor bootstrap write <harness>`.

A misconfigured file is reported as misconfigured. `doctor` does not suggest `write` for it. The file stays as it is until someone fixes it by hand. `doctor` still lists the other harnesses.

### `recognitor bootstrap write`

1. Reject a harness name that is not in the config. Exit before any edit.
2. Skip harnesses that are not installed.
3. Reject a missing instruction file, and a file with only one marker line. Exit before any edit.
4. Append the block to a file that has neither marker line.
5. Leave a file whose bytes already match the current payload.
6. Replace the block in a file whose bytes differ.
7. Report the files that were modified.

The error for one marker line says that the bootstrap block is misconfigured, that the file was not changed, and that the fix is by hand.

### `recognitor bootstrap remove`

`remove` uses the same checks as `write` for unknown names, uninstalled harnesses, missing files, and one marker line.

It deletes a complete block and leaves the rest of the file. A file with no block is unchanged. It reports the files that were modified.

## Namespace loading

`recognitor namespace <ns>` prints the same payload as the MCP tool `load_namespace(ns)`: `<ns>/index.md` without frontmatter, `## Relations` kept, and the closing `Pass ns: "<ns>" to search.` line (or the 10-note fallback list when `index.md` is missing). Session-start hooks and human inspection use this command. A command that supplies a vault with `--vault` or `RECOGNITOR_VAULT` needs no config file, because this command reads no declaration from it.

`recognitor namespace write <ns>` inserts the namespace block into the instruction files of the current working directory, or replaces it when the bytes differ. `recognitor namespace remove` strips the blocks from those files. Neither command registers a project or changes the current working directory.

`write` and `remove` directly after `namespace` are subcommands. A vault namespace with one of those names is loaded through MCP or renamed; the CLI does not resolve the ambiguity.

### Namespace config

Project-level instruction file groups live in `config.toml` as ordinary `[namespace.<name>]` tables alongside `[harness.<name>]`. They are the only source of these groups: the binary has no hardcoded fallback list. The three common groups below are the default content of the config file. A file with that content declares them; a missing file supplies none, so the commands that need a group stop with the config error below. `config get` and `config set` leave `[namespace.<name>]` tables untouched.

```toml
[namespace.claude]
files = ["CLAUDE.local.md", "CLAUDE.md"]

[namespace.agents]
files = ["AGENTS.override.md", "AGENTS.md"]

[namespace.gemini]
files = ["GEMINI.md"]
```

- `files` is required and is a non-empty array of strings. Its order is the family's priority order.
- Each entry is a relative path inside the current working directory. The same path rules as `[harness.<name>].files` apply: an absolute path, an empty path, and a `..` component are errors; a repeated path in one group is an error. `/` and `\` are the same separator and `.` components are dropped for the repeat check, while case counts as written.
- No other field is valid.
- `[namespace]` must be a table, each entry must be a table, and `files` must be a non-empty array of strings.
- Group names are labels for humans and reports. They are not vault namespace names and are not selected on the command line.
- Groups keep the order they have in the file.

`namespace write`, `namespace remove`, and `doctor` require the config file to exist. A missing file is the config error described under Harness config, and it stops the command before discovery, the vault, or any edit. A malformed `[namespace.<name>]` table fails before any edit with the same `<config path>: <message>` shape as a harness table.

### Instruction file discovery

Discovery inspects the current working directory only. It never traverses to a parent folder and never creates a file. Candidates come from two sources, in this order:

1. **Namespace groups from `[namespace.<name>]` tables**, walked in config table order. Each group keeps its `files` priority order.
2. **Custom filenames from `[harness.<name>].files`**, walked in harness table order. A path already covered by a namespace group, compared by the normalized relative path key, is skipped. Each remaining unique path is a single-file candidate. A harness's global `directory` does not need to exist for its `files` entries to count in the current directory.

Selection rules:

* **`write`:**
  - Select the first existing file in each namespace group.
  - Select every existing custom harness candidate.
  - Leave every other file in a group untouched.
  - If an unselected lower-priority file in the same group still holds a complete namespace block, print a warning to stderr. The project may load both files.
* **`remove` and `doctor`:** inspect every existing candidate, including lower-priority files, so a block left behind is still found.
* **Deduplication:** if several candidates resolve to the same underlying file, through a symlink, junction, hard link, or differing path spelling, process that file once. Write to the resolved target so a symlink or junction keeps its own name. The first candidate in discovery order supplies the path shown in output.
* **No instruction file:** if no candidate exists in the current directory, `write` and `remove` exit with an error and change nothing. The error names the current directory and points to the `[namespace.<name>]` example in `config.example.toml`. `doctor` prints no namespace rows and does not fail for the absence.
* **Path shape:** a candidate that exists and is not a regular file is an error. `write` and `remove` stop before any edit. `doctor` reports the error on stderr with no partial report.

### Markers

The block is two lines around the payload:

```markdown
<!-- recognitor namespace=<ns> sha=<64 hex> -->
...namespace payload...
<!-- recognitor namespace end -->
```

The start line is `<!-- recognitor namespace=`, then the namespace name, then ` sha=`, then 64 hex digits, then ` -->`. The last ` sha=` separates the name from the stamp, so a namespace name may contain spaces or `=`. The namespace is stored as its folder is spelled in the vault.

The sha is the full SHA-256 of the bytes written between the marker lines, as 64 lowercase hex digits. The bytes follow the bootstrap block rules: raw file bytes, no normalisation, one trailing carriage return stripped from a marker line only.

`write` refuses when the compiled payload itself contains either namespace marker line. It changes no file in that case: a block that contained its own end line could not be read back.

### File states

| Markers | Namespace and bytes | State |
| :--- | :--- | :--- |
| Neither line |  | Block absent |
| Both lines | Namespace equals the canonical folder spelling, and the stamp and bytes match the current payload | Up to date |
| Both lines | Namespace differs, or the stamp disagrees with the bytes, or the bytes differ from the current payload | Out of date |
| One line |  | Misconfigured |
| More than one start or end, or an end before a start |  | Misconfigured |

A namespace whose stored marker cannot be loaded, because it no longer exists, is reported separately by `doctor`. `remove` still removes its complete block.

### `recognitor namespace write <ns>`

1. Require the config file and parse the namespace and harness tables. Exit before any edit on a bad table.
2. Select the files by the discovery rules. Exit before any edit when no candidate exists.
3. Read and check every selected file. A path that is not a regular file and a file with a malformed marker stop the command before any edit.
4. Compile the namespace payload once. Fail if the namespace does not exist, if the namespace is `bootstrap`, or if the payload contains a marker line.
5. Append the block to a file with neither marker line.
6. Leave a file whose canonical namespace, stamp, and bytes already match.
7. Replace a complete block in a file whose namespace, stamp, or bytes differ. The block may name another namespace.
8. Report the modified files once, after the writes, and warn about unselected lower-priority blocks on stderr.

The output is:

```text
Wrote:
<canonical namespace>: <path in the current directory>
```

A second run with nothing changed prints nothing. A payload-marker refusal says `the namespace payload contains a marker line; no file was changed`.

A malformed marker says:

```text
<path>: the namespace block is misconfigured; the file was not changed. Fix it by hand.
```

### `recognitor namespace remove`

1. Require the config file and parse the namespace and harness tables. Exit before any edit on a bad table.
2. Inspect every existing candidate, in discovery order.
3. A path that is not a regular file and a malformed marker stop the command before any edit.
4. Delete every complete namespace block, whichever namespace it names and whichever state it is in. Leave the rest of the file byte for byte.
5. A file with no block is unchanged.
6. Report the modified files once, after the writes. If no candidate exists, exit with the same no-instruction-file error as `write`. When candidates exist but hold no block, print nothing and exit 0.

The output is:

```text
Removed:
<namespace stored in the block>: <path in the current directory>
```

`remove` never compiles a payload and never opens the vault. An old namespace that no longer exists in the vault is still removable.

### `recognitor doctor`

The bootstrap part runs first and is unchanged: installed harness files, their marks, and the `recognitor bootstrap write` suggestion.

The namespace part then inspects every existing discovery candidate, in discovery order. A file with no namespace marker produces no row and does not affect the exit code. A file with a complete block supplies its stored namespace to the check. Each distinct namespace is compiled once.

```text
namespace <ns> <file> +
namespace <ns> <file> ↑
namespace <file> ?
namespace <ns> <file> ×
```

- `+`: up to date.
- `↑`: out of date, because the namespace spelling, stamp, or bytes differ from the current payload.
- `?`: the marker arrangement is misconfigured.
- `×`: the block names a namespace that cannot be loaded.

The stored namespace is shown as written. A malformed arrangement has no reliable namespace, so its row shows only the file. File paths are relative to the current working directory.

`doctor` prints no namespace fix command. `namespace remove` followed by `namespace write <ns>` is the fix when the block should be regenerated, because one `write` cannot update a lower-priority file that `write` deliberately leaves untouched. The error texts and the help that points to `config.example.toml` stay on stderr.

Exit is 1 when any bootstrap or namespace row is not `+`, and 0 when every printed row is `+` or no row is printed. Configuration and filesystem failures exit 1 before a partial report. Bad arguments exit 2.
