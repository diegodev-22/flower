# Noria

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
