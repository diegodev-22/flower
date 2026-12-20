# Releasing Flower

Flower runs on Windows and Linux. The Windows x64 release package is a
portable ZIP containing `flower.exe` and the MIT license. Linux users
[build from source](../../README.md#linux), using the release tag for a stable
version. Git, GitHub CLI, and language servers are installed separately when
needed.

## Prepare the release

1. Confirm the version in `Cargo.toml`, `Cargo.lock`, and `flower --version`.
   Keep version numbers increasing for existing builds. Use a minor increment
   for backward-compatible features and a patch increment for fixes.
2. Run the [local checks](../../CONTRIBUTING.md#local-checks) and review changes
   and assets for credentials, private data, and machine-specific paths.
3. When the release date is set, move the `Unreleased` entries into the
   versioned changelog section. Update the compare links as described in
   [Contributing](../../CONTRIBUTING.md#changelog).
4. Follow the [Gitflow release process](../../CONTRIBUTING.md#branching-workflow).
   Tag the tested merge commit on `main` as `v<version>`. For the first release,
   use the changelog as the release notes rather than a list of old commit titles.

## Build and verify the archive

From the release checkout, run PowerShell on Windows x64 with the Rust
toolchain and the MSVC build tools already installed:

```powershell
.\scripts\package-windows.ps1
```

The script builds with the locked dependencies and omits local source and
debug-symbol paths from the executable. It writes the ZIP and its `.sha256`
file to `target/dist/`. Build from the exact tagged revision for publication.

Before publishing, compare the SHA-256 from `Get-FileHash` with the checksum,
then extract the archive to a clean directory. Run the extracted
`flower.exe --version` and open a disposable project in Windows Terminal.
Edit and save a file, open the integrated terminal, and quit with `Ctrl+Q`.
Verify that the shell prompt and normal terminal input return. Upload only
the verified archive and checksum as release assets.
