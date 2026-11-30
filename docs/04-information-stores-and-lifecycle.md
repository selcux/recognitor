# Recognitor Information Architecture & Lifecycle Specification

This specification defines where information lives in Recognitor and how the engine treats it: what loads at session start, what is retrieved on demand, and what stays frozen. Every store uses the same Markdown format ([03-markdown-format-and-edge-syntax.md](03-markdown-format-and-edge-syntax.md)). Only the engine's treatment differs.

---

## 1. Three Stores

Information in an agent environment changes at different speeds and is read in different ways. Grounding facts and global rules must be present before the first reply; domain knowledge is pulled in only when a task needs it; raw session records are kept but rarely read. Recognitor separates these by **location**, not by frontmatter `type`:

```text
+--------------------------------------------------------------------------+
| bootstrap/      profile · behavior · rules     load_bootstrap()          | <- every session, whole link tree
+--------------------------------------------------------------------------+
| <namespace>/    index.md                       load_namespace(ns)        | <- when a session enters a namespace
|                 all other notes                search, graph walks       | <- on demand
+--------------------------------------------------------------------------+
| archive/        session records, transcripts   explicit request only     | <- frozen
+--------------------------------------------------------------------------+
```

| | Bootstrap | Knowledge namespaces | Archive |
| :--- | :--- | :--- | :--- |
| **Location** | `bootstrap/` | Every other top-level folder | `archive/` |
| **Read as** | Instructions and grounding | Data | Data |
| **Loaded** | Whole link tree, once per session | `index.md` on entry; everything else on demand | Only on explicit request |
| **Engine treatment** | Tree walk from `index.md` | Full-text search, vector search (optional), graph walks | Full-text search on request |
| **In search results** | Never | Yes, ranked higher when the search names their namespace | Only when the search names `archive` |
| **Main writer** | The user | Agents and the user | Agents, append only |

What each tool may do in each store: [07-interface-contracts.md §1.1](07-interface-contracts.md#11-store-access).

### Default Store Rule

> **Rule:** A note's location decides its store. Every other top-level folder is knowledge. Frontmatter `type` is free metadata and never decides how a note is loaded or searched.

- Casual Markdown notes without frontmatter land in knowledge and are never injected into startup context.
- A typo in `type:` can neither drop a note from the bootstrap nor promote one into it. Routing by location fails closed.

---

## 2. Bootstrap Store

The bootstrap holds everything an agent needs before its first reply: who the user is, how to talk to the user, and the global rules that apply in every project.

### 2.1 Layout

```text
bootstrap/
├── index.md                 entry point
├── profile/                 who the user is
├── behavior/                how to talk to the user
│   └── personas/            folder names are free; only links decide what loads
└── rules/                   global rules
```

- **Convention, not semantics:** `profile/`, `behavior/` and `rules/` organize the files for humans. The engine reserves no folder names inside the bootstrap.
- **Global rules only:** everything the bootstrap loads applies in every project and namespace. Recognitor serves no per-namespace rules; project rules live in the project repository's own instruction files (§5.2).
- **Fixed location:** the bootstrap is always `<vault>/bootstrap/`, and `bootstrap` is a reserved namespace name. This version has no custom bootstrap directory (DR2-11).

### 2.2 Loading: `load_bootstrap()`

The bootstrap is loaded as a tree, starting from `index.md` and following links in one direction:

1. Load `bootstrap/index.md`.
2. Follow its `## Relations` links whose relation word is `indexes` or `has_part`, the words that point down a tree (compared in lowercase, so `Has_Part` counts), depth-first, in the order they are written (`edges.position`).
3. Load every note reached, then follow its links the same way.
4. Never follow:
   - any other relation word: `relates_to`, `supersedes` (a retired version), `part_of` and the rest. A bootstrap note can cross-reference another note without loading it;
   - inline `[[mentions]]` in prose, and lines under `## Relations` without a relation word (`- [[Mentor]]`), which count as plain links ([03-markdown-format-and-edge-syntax.md §3](03-markdown-format-and-edge-syntax.md#3-graph-edge-syntax)). The payload does not mention them; `sync` warns and `lint` reports them;
   - links in the reverse direction: a `part_of` written in the target note is not an edge out of the source;
   - links that leave the bootstrap;
   - ghost links, and notes already visited.
5. Return one Markdown payload: each note's content as written, with frontmatter and `## Relations` stripped, and a blank line between notes. When a note's content does not start with a level-1 heading line (`#` and a space), `# <title>` is added above it ([03-markdown-format-and-edge-syntax.md §2](03-markdown-format-and-edge-syntax.md#2-note-anatomy--layout)), so every note starts with a heading. Nothing else is added or changed.

**Selection is linking.** Bootstrap notes that no link reaches are not loaded. With ten personas in `behavior/personas/`, only the one that a loaded note links to is loaded. Switching persona means editing one link.

- **Budget:** the payload size is measured on every load, as characters ÷ 4 of the payload with its ghost line. Above the configured `bootstrap.max_tokens` (default 4,000), the payload ends with one more line: `warning: the bootstrap is 7071 tokens (estimate), above bootstrap.max_tokens (4000)`. There are no fixed per-section token targets.
- **CLI twin:** `recognitor bootstrap` prints the same payload, for harness hooks (§5.1). `recognitor bootstrap --list` is for humans only; no MCP tool returns it. It prints which notes load, without their content, as a tree in load order, rooted at `bootstrap/index.md`: each note sits under the note whose link loaded it, shown as the link as written, `→`, and the file name it resolved to (name only, no folder). A ghost appears where its link is, on a dashed branch (`├╌╌`, `└╌╌`) with no file, marked `(not written yet)` or `(ambiguous)`, so `--list` needs no separate ghost line. A link to a note that already loaded elsewhere is marked `(already loaded)` and not expanded again. It carries no budget warning.

  ```text
  bootstrap/index.md
  └── Profile → Profile.md
      ├── identity → identity.md
      │   ├── languages → languages.md
      │   └── spoken english → spoken english.md
      ├── Tools & sourcing → tools.md
      ├── languages → languages.md  (already loaded)
      ├╌╌ Mentor  (not written yet)
      └╌╌ Tone  (ambiguous)
  ```

- **`## Relations` stripped:** from its heading to the next level-1 or level-2 heading, or to the end of the file, the same section the parser reads relations from.
- **No entry point:** `load_bootstrap` reads only the index. When the index has no `bootstrap/index.md` (no `bootstrap/` folder, no `index.md`, or a case twin), the tool returns an error instead of the payload ([07-interface-contracts.md §2.1](07-interface-contracts.md#21-what-agents-see)): ``bootstrap/index.md not found. Run `recognitor lint`.`` `recognitor bootstrap` prints it on stderr after the `error:` prefix, with nothing on stdout, and exits with a non-zero code. A vault without a bootstrap is valid: the user decides whether the session-start hook calls it. `lint` names the cause ([02-open-questions-and-tradeoffs.md §8](02-open-questions-and-tradeoffs.md)).
- **Ghost links in the tree:** the payload ends with one line listing them: `not loaded: behavior/personas/Mentor (not written yet)`. Several ghosts share the line, in load order, each once, as their links wrote them: `not loaded: Mentor (not written yet), Tone (ambiguous)`. A link that matches more than one note says `(ambiguous)`. Without ghosts, the line is left out.

### 2.3 Writes

Bootstrap notes are read as instructions in every future session, so writes to them carry more weight than knowledge writes (DR1-08):

- When an MCP write or edit touches a note in the bootstrap, the tool result states that the note loads as instructions at session start, or after a delete that it no longer does ([07-interface-contracts.md §1.1](07-interface-contracts.md#11-store-access)).
- A new bootstrap note loads only once a loaded note links to it, so an agent cannot add instructions without editing a note that already loads. That edit shows in the vault's git history.

---

## 3. Knowledge Namespaces

Every top-level folder other than `bootstrap/` and `archive/` is a knowledge namespace ([03-markdown-format-and-edge-syntax.md §4](03-markdown-format-and-edge-syntax.md#4-note-identity-and-link-resolution)).

### 3.1 Entry: `load_namespace(ns)`

- Returns `<ns>/index.md`, the namespace's entry point, without its frontmatter ([07-interface-contracts.md §3](07-interface-contracts.md#3-load_namespacens)), plus one tool-generated line telling the agent to pass `ns` to `search`.
- Keeps no state. The agent passes `ns` to later searches, which rank the namespace's notes higher without filtering out the rest ([07-interface-contracts.md §3-4](07-interface-contracts.md#3-load_namespacens)).
- A namespace without `index.md` returns its note list instead, and lint reports it.
- `bootstrap` cannot be loaded this way; `load_bootstrap()` loads it. `archive` can be loaded explicitly ([07-interface-contracts.md §1.1](07-interface-contracts.md#11-store-access)).
- **CLI twin:** `recognitor namespace <ns>` prints the same payload as `load_namespace(ns)`. A session-start hook can run it when the project instruction file only needs a pointer to Recognitor instead of a written block ([07-interface-contracts.md §12.8](07-interface-contracts.md#128-namespace-ns)).

### 3.2 On-Demand Retrieval

All other knowledge notes are cold storage, queried through full-text search, vector search (optional feature), and graph walks. Results return compact skeletons first and full notes only on request ([03-markdown-format-and-edge-syntax.md §5](03-markdown-format-and-edge-syntax.md)). Bootstrap notes never appear in these results, and graph walks never enter the bootstrap.

---

## 4. Archive Store

### Archive Path Rule (DR1-08)

> **Rule:** Any note in the `archive` namespace (top-level folder `archive/`) is archive material, whatever its `type`.

- Routing by `type` would fail open: a misspelled `type: sesion_record` would land a raw transcript in knowledge and expose it to every standard search. The path rule fails closed.
- Archive notes are searched only on explicit request: a search that names `archive` as its namespace. `context` lists them marked `(archive)`, and agents only create them and append to them ([07-interface-contracts.md §1.1](07-interface-contracts.md#11-store-access)).
- **Graph-silent:** archive notes are full-text searchable, but the parser creates no observations and no edges from them. Raw transcripts would otherwise flood the graph with false observations and ghost links ([03-markdown-format-and-edge-syntax.md §3](03-markdown-format-and-edge-syntax.md)).

---

## 5. Harness Integration

### 5.1 Session Start

These ways deliver the session-start content without a model tool call:

- **Bootstrap block:** `recognitor bootstrap write <harness>...` copies the payload into the global harness instruction file, between two marker lines (§5.3); `recognitor bootstrap remove <harness>...` strips it again. The harness reads it as part of its own instructions, so no tool call is needed at session start, and `doctor` reports when the block is stale.
- **Namespace block:** `recognitor namespace write <ns>` copies the namespace entry payload into the current project's instruction file (§5.4); `recognitor namespace remove` strips it again. This replaces the instruction-only session start below for a project file that can hold the block.
- **Instruction:** the harness instruction file says: "Session start: call `load_bootstrap()`, then `load_namespace('<project>')`."
- **Hook (preferred where supported):** a session-start hook runs `recognitor bootstrap` and `recognitor namespace <project>`, and the harness adds their output to the context. Loading then does not depend on the model following an instruction. Claude Code supports such hooks.

### 5.2 Harness Instruction Files

Harnesses load their own instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, Cursor rules) and combine them with whatever Recognitor returns. Recognitor cannot change that order or precedence; its output usually carries less authority than the harness's own files. To avoid conflicts, each rule has exactly one home:

| Lives in harness instruction files | Lives in the Recognitor bootstrap |
| :--- | :--- |
| Repository facts shared with other contributors: build and test commands, code conventions, project rules | Who the user is and how to talk to the user |
| The pointer to Recognitor, or the written bootstrap or namespace block (§5.1) | Global rules that apply in every project |
| Project rules that apply only to this repository | |
| Harness-only mechanics: permissions, hooks, tool settings | |

A rule stored in both places drifts, and the two copies eventually conflict. A block is not a second home: `bootstrap write` and `namespace write` generate it from vault notes, and `doctor` reports when it no longer matches.

### 5.3 The bootstrap block

`recognitor doctor` is the read-only check of the blocks in harness and project instruction files. This section describes its bootstrap part; the namespace part is §5.4. For the bootstrap, `recognitor bootstrap write <harness>...` is the fix: it inserts the block, or replaces it when the bytes differ. `recognitor bootstrap remove <harness>...` strips the block again. The report lines and exit codes are [07-interface-contracts.md §12.5](07-interface-contracts.md#125-doctor); the write command and its checks are [§12.6](07-interface-contracts.md#126-bootstrap-write-harness) there, and remove is [§12.7](07-interface-contracts.md#127-bootstrap-remove-harness).

The block is two lines around the text `recognitor bootstrap` prints. That text is the payload of §2.2, and the budget warning when the estimate is over `bootstrap.max_tokens`.

```markdown
<!-- recognitor bootstrap sha=<64 hex digits> -->
...payload...
<!-- recognitor bootstrap end -->
```

The sha is the SHA-256 of the bytes between those lines, as 64 lowercase hex digits. `doctor` and `write` hash those bytes and compare them with the current payload. A stamp that disagrees with the bytes, or bytes that disagree with the payload, means the block is out of date.

A marker is a whole line. One trailing carriage return is stripped before the line is recognized. No other whitespace is ignored.

- **Start:** `<!-- recognitor bootstrap sha=` then 64 hex digits then ` -->`. Either hex case matches the line. The stamp matches the bytes when it equals their lowercase SHA-256, ignoring hex case.
- **End:** `<!-- recognitor bootstrap end -->`.
- **Bytes between the lines:** the raw file bytes after the newline that ends the start line, and before the end line. Line endings are not normalized, so a block stored with carriage returns does not match the line-feed payload the command prints.
- **No marker line:** block absent.
- **One start and one end, and the end line begins after the start:** `up to date` when the stamp and the bytes both match the payload, otherwise `out of date`.
- **Any other arrangement** (one of the two lines, the end before the start, or more than one of either): `misconfigured`.
- **The named file is not on disk:** `missing`.

For a missing bootstrap block or an out-of-date bootstrap block, `doctor` suggests `recognitor bootstrap write <harness>`, with the harness names separated by spaces so the printed command runs. A misconfigured file is reported as misconfigured, with no suggestion. The file stays as it is until someone fixes it by hand. `doctor` still lists the other harnesses. A missing file is reported the same way: listed, no suggestion, and the other files still follow.

A harness whose directory is absent is not installed. `doctor`, `write`, and `remove` skip it, do not create the directory, and do not treat the absence as an error.

`bootstrap write` and `bootstrap remove` read the `[harness.<name>]` tables. `doctor` reads those tables and the `[namespace.<name>]` tables in §5.4. A command that needs declarations treats a missing config file as an error and stops before the vault or an edit. The error points to `config.example.toml` in the repository. An existing empty file declares no harness. The file is not rewritten. `files` omitted or `[]` means `AGENTS.md` in that directory. A table with no `directory` is an error.

One config that names the four common tools:

```toml
[harness.claude]
directory = "~/.claude"
files = ["CLAUDE.md"]

[harness.antigravity]
directory = "~/.gemini"

[harness.codex]
directory = "~/.codex"

[harness.opencode]
directory = "~/.config/opencode"
```

`~` is the user profile (`directories::BaseDirs::home_dir()`). `CODEX_HOME`, `XDG_CONFIG_HOME`, and `OPENCODE_CONFIG_DIR` are not read. OpenCode's usual directory is the user profile's `.config\opencode`, not `%APPDATA%\opencode`. Codex also reads `AGENTS.override.md` in that directory when the file exists. Leave that name out of `files`: a missing named file is an error, and the override is usually absent.

There is no `enabled` field. A harness whose directory is absent is skipped. The table rules are [07-interface-contracts.md §12.5](07-interface-contracts.md#125-doctor).

`bootstrap write` checks every named file before it edits any. An unknown harness name, a harness directory that exists and is not a directory, a missing instruction file, and a file with one marker line are errors, and no file is changed. A file with no block gets the block appended. A file whose block is out of date gets the block replaced, and the text around it keeps its bytes. A file that is already up to date is left as it is. A payload that itself contains a marker line is refused, because the block it would build could not be read back.

`write` prints `Wrote:` and one `<harness>: <path>` line per modified file, or nothing when nothing changed. When every named harness is skipped, it changes nothing, exits 0, and does not open the vault.

`bootstrap remove` uses the same checks. It deletes a complete block, whether it is up to date or out of date, and leaves the rest of the file. A file with no block is unchanged. It prints `Removed:` and one `<harness>: <path>` line per modified file, or nothing when nothing changed. It does not compile the payload and does not open the vault.

### 5.4 The namespace block

`recognitor namespace write <ns>` puts the `recognitor namespace <ns>` payload into the current project's instruction files. `recognitor namespace remove` strips it. The commands read the current working directory only and never register a project. The full contracts are [07-interface-contracts.md §12.8](07-interface-contracts.md#128-namespace-ns) to §12.10.

Project instruction-file groups are ordinary `[namespace.<name>]` tables in the config file. They are the only source of these groups; the binary has no fallback list. The default config content names the common families:

```toml
[namespace.claude]
files = ["CLAUDE.local.md", "CLAUDE.md"]

[namespace.agents]
files = ["AGENTS.override.md", "AGENTS.md"]

[namespace.gemini]
files = ["GEMINI.md"]
```

A missing config file is an error for `namespace write`, `namespace remove`, and `doctor`. The error points to `config.example.toml` in the repository. `namespace <ns>` itself needs only a vault, so it still works without a config file.

- **Discovery:** namespace groups are read in table order. Each group is an ordered priority list. Custom paths in `[harness.<name>].files` are also candidates in the current directory, unless a namespace group already covers the path. The harness's global directory does not need to exist.
- **Write:** the first existing file in each namespace group, plus every unique custom harness file that exists. A lower-priority file in the same group is left alone. If it already holds a complete namespace block, stderr warns that the project may load the block twice.
- **Remove and doctor:** inspect every existing candidate, including lower-priority files.
- **One file once:** candidates that are symlinks, junctions, hard links, or alternate path spellings of one file are processed once. Writes go to the resolved target, so a symlink keeps its name and hard-link aliases stay in step.
- **No candidate:** `write` and `remove` stop with an error before opening the vault. `doctor` prints no namespace rows.

The namespace block is the payload from `load_namespace(ns)`, between two marker lines:

```markdown
<!-- recognitor namespace=<ns> sha=<64 hex digits> -->
...payload...
<!-- recognitor namespace end -->
```

The start line is the shared prefix, then the namespace name, then ` sha=`, then 64 hex digits, then ` -->`. The last ` sha=` separates the name from the stamp, so a namespace name may contain spaces or `=`. The stored namespace is the folder's spelling in the vault. A marker is a whole line, and one trailing carriage return is stripped before it is recognized.

The sha is the SHA-256 of the raw bytes between the lines. Line endings are not normalized, as in the bootstrap block. `write` refuses a payload that contains a namespace marker line.

| Markers and bytes | State |
| :--- | :--- |
| No marker line | Block absent |
| One start and one end, canonical namespace, stamp and bytes match the payload | Up to date |
| One start and one end, namespace, stamp, or bytes differ | Out of date |
| One marker line, more than one line of either marker, or the end before the start | Misconfigured |

A stored namespace that no longer loads is reported by `doctor` even though its complete block is structurally valid.

`doctor` checks only project files that already carry a namespace marker. It reads the namespace from the marker, compiles each distinct namespace once, and prints rows such as `namespace recognitor AGENTS.md +`. The marks are `+` up to date, `↑` out of date, `?` misconfigured, and `×` a namespace that cannot be loaded. It prints no namespace fix command: use `namespace remove` and then `namespace write <ns>` when the block should be regenerated.

---

## 6. Observation Granularity & Open Categories

Recognitor treats the **Note** as the canonical file on disk, but treats individual **Observations** as indexed atomic units in SQLite:

```markdown
## Observations
- [fact] Access tokens expire after 15 minutes.
- [rule] Refresh tokens must be rotated on every exchange.
- [avoid] Storing refresh tokens in browser localStorage.
```

- **Open Vocabulary:** Users and models may author arbitrary brackets (`[fact]`, `[rule]`, `[avoid]`, `[decision]`, `[hypothesis]`, `[measurement]`).
- **Surgical Retrieval:** Agents can query specific rules or facts without loading the complete parent note into prompt context.
- **Storage:** the `observations` table in [05-database-schema-specification.md §2.3](05-database-schema-specification.md).
