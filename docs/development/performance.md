# Performance budget

Noria targets low-end Windows PCs. The initial reference target is a two-core
PC with 4 GiB of RAM and an SSD, running Windows 11. Treat the limits below as
requirements to validate on that hardware. Results from faster machines are
useful as a baseline for regressions.

## Limits and initial baseline

Two runs on December 8, 2026: Windows 11 Pro x64 (build 26300), Intel
Core i5-12400F, 16 GiB RAM, NVMe SSD. The release build of Noria 1.3.1
with the Run menu and profile override produced an executable of 8,269,312
bytes. A ZIP containing only that executable, created with PowerShell's
`Compress-Archive -CompressionLevel Optimal`, was 3,914,962 bytes (3.73 MiB).

| Metric | Baseline | Maximum |
| --- | ---: | ---: |
| Release executable | 7.89 MiB | 10 MiB |
| Empty startup, p95 | 81.77–86.93 ms | 250 ms |
| Empty idle RAM | 9.58–9.61 MiB | 24 MiB |
| Empty peak RAM | 9.58–9.61 MiB | 32 MiB |
| Empty idle CPU, one logical core | 0.16–0.62% | 1% |
| Project startup, p95 | 44.74–79.49 ms | 500 ms |
| Open 10,000-line file, p95 | 50.46–52.08 ms | 300 ms |
| Project idle RAM | 26.46–26.92 MiB | 48 MiB |
| Project peak RAM | 29.03–29.39 MiB | 64 MiB |
| Project idle CPU, one logical core | 1.09% | 2% |
| Typing latency, p95 | 1.08–1.46 ms | 50 ms |

Both runs passed every limit on the measurement PC. Qualification
on the low-end reference hardware is pending.

## Repeat the benchmark

From the repository root on Windows, use the current Rust toolchain and a
dedicated Python virtual environment:

```powershell
cargo build --locked --release
python -m venv "$env:TEMP\noria-bench-venv"
$benchPython = "$env:TEMP\noria-bench-venv\Scripts\python.exe"
& $benchPython -m pip install pywinpty==3.1.2 psutil==7.2.2
& $benchPython scripts/benchmark.py --check
```

`--check` returns a failing exit status if a measured value exceeds its budget.
Run the benchmark on the same machine and power plan when comparing changes.
Keep the machine idle during the measurement and compare repeat runs if a
timing is close to its limit.

The benchmark launches the normal release executable in a 120×30 Windows
pseudoconsole (ConPTY). It uses a new profile for every launch, so preferences
and session state are separate from your normal work. To use a separate profile
manually, set `NORIA_PROFILE_DIR` to an absolute directory before launching
Noria. Preferences go in its `config` subdirectory and session state goes in
`data`. When the variable is unset or empty, Noria uses its normal profile.

## Workloads and measurement

- **Empty:** start with no open workspace or files.
- **Project:** open a folder with 1,000 small Python modules and a separate
  10,000-line Python file (~254 KiB). Open that file from the workbench and
  leave it visible for the idle and typing measurements.
- **Startup and file open:** take the 95th percentile of 20 launches per
  workload and 20 file opens, with the Windows disk cache left in its usual
  state. Startup includes creating the pseudoconsole and runs until the
  workbench appears in its output. File open runs from submitting the path
  until source text appears.
- **Idle CPU and memory:** after a two-second settling period, take a
  ten-second sample on the final launch of each workload. CPU is measured
  relative to one logical core. Idle RAM is the process working set at the
  end of that sample. Peak RAM is the highest Windows process peak working
  set over each workload's launches, including the typing exercise.
- **Typing:** take the 95th percentile across individual keystrokes on the
  open Python file. Measure from sending a key until the changed text appears
  in the terminal stream.

The executable size refers to `noria.exe`, excluding debug symbols, the
Rust toolchain, and project files. CPU and memory are for the Noria process;
the terminal host, language servers, shells, and compilers have separate
costs. The benchmark does not include Windows Terminal's on-screen rendering,
Git repositories, project search, or cold starts after reboot. Validate
perceived typing and scrolling in Windows Terminal on the reference PC as
well.
