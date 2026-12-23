#!/usr/bin/env python3
"""Serial comparison using the unmodified full hex reproducer, never a subset.

Build both compiler executables beforehand with the same Rust profile. Run with
no tests/compilations in parallel. --baseline points to the preserved executable.
macOS /usr/bin/time reports maximum resident set size in bytes (not summed RSS).
"""
import argparse
import datetime
import hashlib
import json
import platform
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = {
    "client.crb": ROOT / "docs/reproducers/std-hex/client.crb",
    "isolated.crb": ROOT / "docs/reproducers/std-hex/isolated.crb",
    "stdlib/encoding/hex/hex.crb": ROOT / "docs/reproducers/std-hex/hex.crb",
    "stdlib/result.crb": ROOT / "stdlib/src/result.crb",
}
EXPECTED = {
    "client.crb": "920b778633ec2faefbf5e0792afdb2ed0cc4a2771b7115eebb04e5deb120d72d",
    "isolated.crb": "c6bb2101a9a8ca06800ef6445864fed00d85ffb1fae85e41044bbad26bd2fa92",
    "stdlib/encoding/hex/hex.crb": "4ac589dd5c93422736b4b8527caac3903ca7d4c010dccb50292babbeffb2392d",
    "stdlib/result.crb": "f9a5754594f1be76f0f2f00e8c39a217317de6776f68682a2576d9f2a80d7915",
}

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def command(args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--baseline", type=Path, required=True)
    p.add_argument("--current", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    args = p.parse_args()
    hashes = {name: sha(path) for name, path in FIXTURES.items()}
    if hashes != EXPECTED:
        raise SystemExit("The preserved measurement fixtures changed; refusing a different workload")
    workspace = Path(tempfile.mkdtemp(prefix="corbo-evolving-hex-measure-"))
    for name, source in FIXTURES.items():
        dest = workspace / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)
        assert sha(dest) == hashes[name]
    source_hashes = {}
    for directory in [ROOT / "src", ROOT / "stdlib"]:
        for path in sorted(directory.rglob("*")):
            if path.is_file() and path.suffix in {".rs", ".ebnf", ".crb", ".cpp", ".hpp", ".h"}:
                source_hashes[str(path.relative_to(ROOT))] = sha(path)
    for name in ["Cargo.toml", "Cargo.lock"]:
        source_hashes[name] = sha(ROOT / name)
    result = {
        "status": "serial paired measurement; baseline failures remain failures",
        "configuration": {
            "timestamp_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
            "host": platform.platform(), "rustc": command(["rustc", "--version"]),
            "cpp": command(["c++", "--version"]).splitlines()[0],
            "head": command(["git", "rev-parse", "HEAD"]),
            "profile": "debug Rust executables, default CLI native build profile",
            "fixture_sha256": hashes, "source_sha256": source_hashes,
            "workspace": str(workspace),
            "rss_unit": "bytes on macOS, maximum resident set size reported by /usr/bin/time -lp",
            "method": "same commands, byte-identical full client; serial baseline/current; no timeouts or guard changes",
        },
        "compilers": {}, "runs": [],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    def save():
        args.output.write_text(json.dumps(result, indent=2) + "\n")
    compilers = [("baseline", args.baseline.resolve()), ("current", args.current.resolve())]
    for label, executable in compilers:
        result["compilers"][label] = {"path": str(executable), "sha256": sha(executable)}
    for scenario in ["isolated_check", "full_build"]:
        for label, compiler in compilers:
            artifact = workspace / ("hex-" + label)
            if scenario == "isolated_check":
                cmd = [str(compiler), "check", str(workspace / "isolated.crb"), "--stdlib-dir", str(workspace / "stdlib")]
            else:
                cmd = [str(compiler), "build", str(workspace / "client.crb"), "--stdlib-dir", str(workspace / "stdlib"), "-o", str(artifact)]
            print("Starting", label, scenario, flush=True)
            started = time.perf_counter()
            process = subprocess.run(["/usr/bin/time", "-lp", *cmd], cwd=ROOT, capture_output=True, text=True)
            elapsed = time.perf_counter() - started
            memory = re.search(r"^\s*(\d+)\s+maximum resident set size\s*$", process.stderr, re.MULTILINE)
            if memory is None:
                raise SystemExit(
                    "Missing macOS RSS statistics: /usr/bin/time may be sandboxed. "
                    "Its exit status is not a reliable compiler status in that case. "
                    "Repeat the serial measurement with resource-stat access.\n" + process.stderr
                )
            stats_at = re.search(r"^real\s+\d", process.stderr, re.MULTILINE)
            diagnostic = process.stderr[:stats_at.start()] if stats_at else process.stderr
            run = {"compiler": label, "scenario": scenario, "command": cmd,
                   "elapsed_seconds": round(elapsed, 6), "peak_rss_bytes": int(memory.group(1)),
                   "exit_code": process.returncode, "stdout": process.stdout, "diagnostic": diagnostic,
                   "time_statistics": process.stderr[stats_at.start():] if stats_at else "",
                   "artifact_exists": artifact.is_file() if scenario == "full_build" else False}
            if process.returncode == 0 and scenario == "full_build":
                binary = subprocess.run([str(artifact)], cwd=workspace, capture_output=True, text=True)
                run["native"] = {"exit_code": binary.returncode, "stdout": binary.stdout, "stderr": binary.stderr,
                                 "sha256": sha(artifact)}
            result["runs"].append(run)
            save()
            print(label, scenario, "exit", process.returncode, "seconds", round(elapsed, 3), "RSS", run["peak_rss_bytes"], flush=True)
    if {name: sha(path) for name, path in FIXTURES.items()} != hashes:
        raise SystemExit("A fixture changed during measurement")
    print("Saved", args.output, flush=True)

if __name__ == "__main__":
    main()
