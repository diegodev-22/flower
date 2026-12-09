"""Measure the Windows release workbench through ConPTY using synthetic files."""

import argparse
import math
import os
import platform
from pathlib import Path
from queue import Empty, Queue
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread
from time import perf_counter, sleep

import psutil
from winpty import Backend, PtyProcess


MIB = 1024**2
LAUNCHES = 20
IDLE_SECONDS = 10
TIMEOUT = 10
CSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
# Each character appears at most once, so a prior redraw cannot satisfy a probe.
KEYS = "§«»¶ßàáâäåæçèéêëìíîïðñòóôöøùúûüýþÿ"


def p95(samples):
    """Return the nearest-rank 95th percentile."""
    return sorted(samples)[math.ceil(0.95 * len(samples)) - 1]


def isolated_environment(profile):
    env = dict(os.environ)
    env["FLOWER_PROFILE_DIR"] = str(profile)
    # Remove developer tools from the child PATH so they cannot start servers.
    env["PATH"] = str(Path(os.environ["SystemRoot"]) / "System32")
    return env


def verify_profile_support(exe, workspace):
    """Reject old binaries before they can restore or modify the user's session."""
    config = workspace / "preflight" / "config"
    config.mkdir(parents=True)
    for language, title in (
        ("en-US", "Flower terminal editor"),
        ("es-ES", "Flower, editor de terminal"),
    ):
        (config / "language").write_text(language, encoding="ascii")
        help_text = subprocess.run(
            [exe, "--help"],
            env=isolated_environment(config.parent),
            capture_output=True,
            check=True,
            timeout=TIMEOUT,
        ).stdout
        if not help_text.startswith(title.encode("ascii")):
            raise RuntimeError("The executable does not support FLOWER_PROFILE_DIR")


class Workbench:
    """Drive a single flower.exe and time responses from its terminal stream."""

    def __init__(self, exe, cwd, profile, launch_path):
        self.output = Queue()
        env = isolated_environment(profile)
        self.started = perf_counter()
        self.terminal = PtyProcess.spawn(
            [str(exe), *launch_path],
            cwd=str(cwd),
            env=env,
            dimensions=(30, 120),
            # PtyProcess treats a numeric zero as automatic backend selection.
            backend=str(Backend.ConPTY),
        )
        self.process = psutil.Process(self.terminal.pid)
        self.reader = Thread(target=self.read_output, daemon=True)
        self.reader.start()

    def read_output(self):
        try:
            while True:
                text = self.terminal.read(4096)
                self.output.put((perf_counter(), text))
        except (EOFError, OSError):
            self.output.put((perf_counter(), None))

    def wait_for(self, marker, started):
        """Time until output containing a marker is received, in milliseconds."""
        deadline = started + TIMEOUT
        pending = ""
        try:
            while True:
                received, text = self.output.get(timeout=max(0, deadline - perf_counter()))
                if text is None:
                    break
                if received >= started:
                    pending += text
                    # The terminal may send one styled delta per character.
                    if marker in CSI.sub("", pending):
                        return (received - started) * 1000
                pending = pending[-2048:]
                if perf_counter() >= deadline:
                    break
        except Empty:
            pass
        raise RuntimeError(f"No terminal output for {marker!r}; recent output: {pending[-500:]!r}")

    def send(self, keys, marker):
        started = perf_counter()
        self.terminal.write(keys)
        return self.wait_for(marker, started)

    def idle(self):
        # Allow syntax initialization and the first periodic refresh to finish.
        sleep(2)
        started = perf_counter()
        before = self.process.cpu_times()
        sleep(IDLE_SECONDS)
        after = self.process.cpu_times()
        cpu_percent = 100 * ((after.user - before.user) + (after.system - before.system))
        cpu_percent /= perf_counter() - started
        return self.process.memory_info().rss / MIB, cpu_percent

    def quit(self):
        self.terminal.write("\x11")  # Ctrl+Q
        self.process.wait(TIMEOUT)
        if self.terminal.exitstatus != 0:
            raise RuntimeError(f"Flower exited with status {self.terminal.exitstatus}")

    def save_edits(self, fixture):
        expected_size = fixture.stat().st_size + len(KEYS.encode("utf-8"))
        self.terminal.write("\x13")  # Ctrl+S
        deadline = perf_counter() + TIMEOUT
        while perf_counter() < deadline:
            # Wait for the atomic replacement before opening the file on Windows.
            if fixture.stat().st_size == expected_size:
                with fixture.open(encoding="utf-8") as source:
                    if KEYS in source.readline():
                        return
                break
            sleep(0.01)
        raise RuntimeError("The synthetic edits were not saved")

    def close(self):
        self.terminal.close(force=True)
        self.reader.join(TIMEOUT)


def measure(exe, workspace):
    empty = workspace / "empty"
    empty.mkdir()
    project = workspace / "project"
    project.mkdir()
    for index in range(1000):
        (project / f"module_{index:04}.py").write_bytes(b"VALUE = 1\n")
    fixture = project / "fixture.py"
    fixture.write_bytes(b"# workbench-ready\n" + b"value = sum([1, 2, 3, 4])\n" * 9999)

    metrics = {}
    for name, cwd, launch_path, marker in (
        ("empty", empty, [], "start editing."),
        ("project", project, ["."], "fixture.py"),
    ):
        launches = []
        opens = []
        print(f"Measuring {name} ({LAUNCHES} launches)...", flush=True)
        for index in range(LAUNCHES):
            profile = workspace / "profiles" / f"{name}-{index}"
            bench = Workbench(exe, cwd, profile, launch_path)
            try:
                launches.append(bench.wait_for(marker, bench.started))
                if name == "project":
                    bench.send("\x0f", "relative path.")  # Ctrl+O
                    bench.send(fixture.name, fixture.name)
                    opens.append(bench.send("\r", "workbench-ready"))
                if index == LAUNCHES - 1:
                    rss, cpu = bench.idle()
                    metrics[f"{name} idle RAM (MiB)"] = rss
                    metrics[f"{name} idle CPU (% of one core)"] = cpu
                    if name == "project":
                        latencies = []
                        bench.terminal.write("\x1b[C")  # Move right, into the comment.
                        for key in KEYS:
                            sleep(0.06)
                            latencies.append(bench.send(key, key))
                        bench.save_edits(fixture)
                        metrics["typing p95 (ms)"] = p95(latencies)
                peak = bench.process.memory_info().peak_wset / MIB
                key = f"{name} peak RAM (MiB)"
                metrics[key] = max(metrics.get(key, 0), peak)
                bench.quit()
                if not (profile / "data").is_dir():
                    raise RuntimeError("Flower did not use the isolated profile directory")
            finally:
                bench.close()
        metrics[f"{name} startup p95 (ms)"] = p95(launches)
        if opens:
            metrics["file open p95 (ms)"] = p95(opens)
    return metrics


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=Path("target/release/flower.exe"))
    parser.add_argument("--temp-dir", type=Path, help="Parent directory for temporary fixtures")
    parser.add_argument("--check", action="store_true", help="Exit nonzero if a budget is exceeded")
    args = parser.parse_args()
    exe = args.exe.resolve(strict=True)
    print(f"{platform.platform()} ({platform.machine()})")
    size = exe.stat().st_size
    print(f"Executable: {size:,} bytes ({size / MIB:.2f} MiB)", flush=True)
    with TemporaryDirectory(prefix="flower-bench-", dir=args.temp_dir) as workspace:
        workspace = Path(workspace).resolve()
        verify_profile_support(exe, workspace)
        metrics = measure(exe, workspace)
    metrics["executable (MiB)"] = size / MIB
    budgets = {
        "executable (MiB)": 10,
        "empty startup p95 (ms)": 250,
        "empty idle RAM (MiB)": 24,
        "empty peak RAM (MiB)": 32,
        "empty idle CPU (% of one core)": 1,
        "project startup p95 (ms)": 500,
        "file open p95 (ms)": 300,
        "project idle RAM (MiB)": 48,
        "project peak RAM (MiB)": 64,
        "project idle CPU (% of one core)": 2,
        "typing p95 (ms)": 50,
    }
    print(f"{'Metric':<38} {'Result':>9} {'Budget':>9}")
    exceeded = False
    for metric, budget in budgets.items():
        value = metrics[metric]
        exceeded |= value > budget
        status = " over budget" if value > budget else ""
        print(f"{metric:<38} {value:>9.2f} {budget:>9.2f}{status}")
    return int(args.check and exceeded)


if __name__ == "__main__":
    sys.exit(main())
