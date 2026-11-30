# Noria

[![Rust 2024](https://img.shields.io/badge/Rust-2024-9A3412?style=flat-square&logo=rust&logoColor=white)](https://doc.rust-lang.org/edition-guide/rust-2024/index.html)
[![Ratatui](https://img.shields.io/badge/Ratatui-7E22CE?style=flat-square)](https://ratatui.rs/)
[![Crossterm](https://img.shields.io/badge/Crossterm-0F766E?style=flat-square)](https://docs.rs/crossterm/)
[![Windows Terminal](https://img.shields.io/badge/Windows%20Terminal-1D4ED8?style=flat-square)](https://learn.microsoft.com/windows/terminal/)

Noria is an early-stage code editor written in Rust for Windows Terminal.
The repository currently contains a runnable scaffold.

## Getting started

On Windows, install [Rust via rustup](https://rustup.rs/) and the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)
with the **Desktop development with C++** workload, including the Windows SDK.
The repository's `rust-toolchain.toml` specifies the toolchain and components.

```powershell
git clone https://github.com/diegodev-22/noria.git
Set-Location noria
git switch develop
rustup toolchain install
cargo run --locked
```

The Cargo package is `noria-editor`, and the executable is `noria.exe` on Windows.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for the branching workflow, commit
conventions, and local checks.

## License

Licensed under either the [MIT License](LICENSE-MIT) or the
[Apache License, Version 2.0](LICENSE-APACHE), at your option.
