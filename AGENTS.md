# Flower repository guidelines

These guidelines apply throughout the repository. Write identifiers, comments,
documentation, file and directory names, commit messages, and pull requests in
English. Follow [CONTRIBUTING.md](CONTRIBUTING.md) for Gitflow and Conventional
Commits. End the commit title created by merging a pull request with its actual
number, such as `docs: add repository guidelines (#42)`.

## Git permissions for agents

- Agents may create local branches and commits without asking.
- Get explicit user authorization before pushing any branch, including its
  first publication, opening a pull request, or merging changes.
- Authorization for one action does not authorize the others.

## Changelog

Record every notable change in [`CHANGELOG.md`](CHANGELOG.md) as part of the
same work. Add entries under `Unreleased` in the appropriate Keep a Changelog
category, following [CONTRIBUTING.md](CONTRIBUTING.md#changelog). Describe the
effect on users or contributors in English. Skip individual commit titles
and routine internal edits that do not affect them.

Before publishing a branch or opening a pull request, review the full diff
against its target branch and check that the changelog covers all notable
changes.

## Secrets and private data

Keep passwords, access tokens, private keys, and personal or customer data
out of source code, test fixtures, documentation, and logs committed to Git.
Use a local credential store or environment variables for secrets. Tracked
configuration examples, such as `.env.example`, must use placeholders only.

Review the staged changes with `git diff --cached` before committing.
Use a public `noreply` address for commits if the author's email should
remain private. Git stores author and committer addresses in commit metadata
even when the files themselves contain no private data.

`.gitignore` matches paths; it cannot detect secrets inside tracked files or
remove them from Git history. Revoke or rotate any credential that has been
committed.

## Rust and the terminal

- Use Rust 2024 and the toolchain in `rust-toolchain.toml`. Windows Terminal
  is the first supported terminal.
- Use [Ratatui](https://ratatui.rs/) for terminal rendering and widgets, and
  [Crossterm](https://docs.rs/crossterm/latest/crossterm/) as its backend for
  terminal input and session control. An application framework is unnecessary
  for the initial editor: Flower owns its event loop, editor state, and command
  handling.
- Add dependencies when a feature needs them. Check maintenance, Windows
  support, and license compatibility. When adding Ratatui and Crossterm, check
  [version compatibility](https://ratatui.rs/concepts/backends/#crossterm-version-compatibility)
  so rendering and event handling share the same Crossterm version.
- Isolate terminal APIs from the editor core so editing behavior can be
  tested without opening a terminal. Keep terminal setup and restoration
  together so raw mode, the alternate screen, and cursor state are restored
  on exit and after errors, including partial setup failures.

## Organization and naming

Follow the [Cargo package layout](https://doc.rust-lang.org/cargo/guide/project-layout.html).
Keep one application crate until there is a concrete reason to split it.
Group production code by responsibility in `src/`, with `mod.rs` as the
entry point for each top-level module directory. Introduce submodules as
their responsibilities appear.

| Location | Responsibility |
| --- | --- |
| `src/main.rs` | Application entry point, startup, and top-level error reporting. |
| `src/app/` | Application state, commands, and input routing. |
| `src/editor/` | Document state, text editing, and syntax highlighting. |
| `src/i18n/` | Fluent catalog loading and message formatting. |
| `src/lsp/` | Language-server selection, process communication, and completion data. |
| `src/settings/` | User preferences and their persistence. |
| `src/terminal/` | Terminal lifecycle and the input/render loop. |
| `src/ui/` | Layout, rendering, and widgets. Editor commands own document mutations. |
| `locales/` | Fluent catalogs organized by locale. |
| `tests/` | Cargo integration tests that exercise behavior through normal entry points. |
| `tests/unit/` | Unit tests grouped by the module they cover. |
| `docs/` | Project documentation that warrants its own page. |

- Keep test bodies in `tests/`. Link unit tests from their owning modules
  with `#[cfg(test)]` and `#[path = "..."]` so they can test private behavior
  without widening production visibility.
- Use `snake_case` for Rust modules, module files and directories, functions,
  variables, and fields; `UpperCamelCase` for types, traits, and enum variants;
  and `UPPER_SNAKE_CASE` for constants and statics. Use `kebab-case` for new
  package names, binary names, and documentation filenames where no standard
  name applies.
- Name files and items by their responsibility, such as `text_buffer.rs` or
  `cursor_position`. Place shared logic in the module that owns the behavior
  and keep it as private as callers allow.

## Clean Rust code

- Read the related code before adding new logic. Reuse existing functions,
  types, and standard library APIs when they already express the same behavior.
  Consolidate repeated rules so fixes apply to every caller. Extract a helper
  or trait when it makes the calling code and ownership clearer.
- Keep functions focused and control flow easy to follow. Prefer clear names,
  explicit types for meaningful distinctions, and idiomatic Rust over dense
  expressions. Prefer borrowing over cloning when ownership can stay with the
  caller.
- Return `Result` for recoverable failures and add context where it helps the
  caller or user act on the error. Use safe Rust by default. Do not panic or
  blindly unwrap errors from file I/O, terminal I/O, or user input.
- Use `Path` and `PathBuf` for filesystem paths. For text and cursor logic,
  distinguish byte offsets, grapheme boundaries, and terminal display columns.
  Make the unit clear in names and document assumptions at conversions.

## Required comments and Rust documentation

Every new Rust source file must be documented in English. Start it with `//!`
module documentation explaining its purpose, responsibilities, and any
assumptions readers need before working in it. Keep that documentation current
when the file changes. Follow the
[Rustdoc Book](https://doc.rust-lang.org/rustdoc/how-to-write-documentation.html)
and the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/documentation.html).

- Use `///` to document the contract of exposed APIs and private items with
  non-obvious behavior. Begin with a one-sentence summary, then add separate
  paragraphs for relevant inputs, units, return values, side effects, and
  invariants. Use intra-doc links such as `` [`Result`] `` for related types
  and functions.
- Add a `# Examples` section when a realistic example clarifies usage. Use
  runnable snippets and verify them as doctests where supported. In fallible
  examples, prefer `?` to `unwrap` or `expect` when propagating the error is
  the normal behavior.
- In `# Errors`, describe the conditions that cause each documented error.
  Use `# Panics` for conditions that can panic and `# Safety` for requirements
  the caller of an unsafe API must uphold. Include only applicable sections.
- Put `//` comments next to the code they explain. Explain why the code takes
  that approach, why operation order matters, how an edge case is handled, or
  what must remain true. For example:

  ```rust
  // Measure cursor placement in terminal cells because some graphemes
  // occupy two cells.
  ```

- Include as much detail as a maintainer needs, even when that takes several
  paragraphs. Use headings, lists, or examples in longer documentation.
  Skip comments that only repeat a clear statement or name.
- If an `unsafe` block is necessary, add a nearby `// SAFETY:` comment
  explaining why its preconditions hold at that point.
- Update or remove stale comments in the same change as the code they describe.

## Verification

Run the local checks in [CONTRIBUTING.md](CONTRIBUTING.md#local-checks) for Rust
changes. Verify behavior through its normal entry point, and add or update tests
when existing coverage does not protect the changed behavior. For terminal
behavior, also verify the affected interaction in Windows Terminal, including
restoration on exit when the change affects the terminal session.
