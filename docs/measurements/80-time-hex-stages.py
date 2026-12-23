#!/usr/bin/env python3
"""Time the unchanged full hex build through the normal CLI, with CORBO_TIMINGS=1.

Build the debug compiler and finish tests first. Run serially, with macOS resource
statistics available to /usr/bin/time. This script neither builds the compiler
nor implements any compilation stage. The previous measurement is preserved.
"""
import argparse
import datetime
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def parse_timings(text):
    spans = {}
    active = set()
    for line in text.splitlines():
        if not line.startswith("corboc-timing\t"):
            continue
        fields = line.split("\t")
        if fields[1] == "begin":
            assert len(fields) == 6
            _, _, identity, parent, stage, start = fields
            identity, parent = int(identity), int(parent)
            assert identity not in spans
            assert parent == 0 or parent in active, "Parent must remain active"
            spans[identity] = {"id": identity, "parent": parent, "stage": stage,
                               "start_ns": int(start)}
            active.add(identity)
        else:
            assert fields[1] == "end" and len(fields) == 4
            identity = int(fields[2])
            assert identity in active
            assert not any(spans[child]["parent"] == identity for child in active if child != identity), "Parent ended before worker join"
            active.remove(identity)
            spans[identity]["inclusive_ns"] = int(fields[3])
    assert not active, "Incomplete stage observations"
    grouped = {}
    for span in spans.values():
        children = [child for child in spans.values() if child["parent"] == span["id"]]
        end = span["start_ns"] + span["inclusive_ns"]
        for child in children:
            assert span["start_ns"] <= child["start_ns"]
            assert child["start_ns"] + child["inclusive_ns"] <= end
        # Sibling worker spans overlap. Parent wall self time excludes the
        # union of child intervals, not their summed worker elapsed durations.
        covered, last = 0, span["start_ns"]
        for child in sorted(children, key=lambda value: value["start_ns"]):
            child_end = child["start_ns"] + child["inclusive_ns"]
            covered += max(0, child_end - max(last, child["start_ns"]))
            last = max(last, child_end)
        span["self_ns"] = span["inclusive_ns"] - covered
        span["overlap_ns"] = sum(c["inclusive_ns"] for c in children) - covered
        assert span["self_ns"] >= 0 and span["overlap_ns"] >= 0
        row = grouped.setdefault(span["stage"], {"calls": 0, "inclusive_ns": 0, "self_ns": 0})
        row["calls"] += 1
        row["inclusive_ns"] += span["inclusive_ns"]
        row["self_ns"] += span["self_ns"]
    assert grouped["compilation"]["calls"] == 1
    assert all(span["parent"] != 0 or span["stage"] == "compilation" for span in spans.values()), "Detached worker timing span"
    if not any(span["overlap_ns"] for span in spans.values()):
        assert sum(s["self_ns"] for s in spans.values()) == grouped["compilation"]["inclusive_ns"]
    return list(spans.values()), grouped

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, default=ROOT / "target/debug/corboc-rs")
    parser.add_argument("--output", type=Path, default=ROOT / "docs/measurements/80-hex-stage-times.json")
    parser.add_argument("--dump-stages", type=Path, help="Persist inspection outputs; reloading is deferred")
    parser.add_argument("--description", help="Describe the compiler change measured by this run")
    args = parser.parse_args()
    compiler, output = args.compiler.resolve(), args.output.resolve()
    previous = json.loads((ROOT / "docs/measurements/80-evolving-flow-hex.json").read_text())
    fixtures = {
        "client.crb": ROOT / "docs/reproducers/std-hex/client.crb",
        "isolated.crb": ROOT / "docs/reproducers/std-hex/isolated.crb",
        "stdlib/encoding/hex/hex.crb": ROOT / "docs/reproducers/std-hex/hex.crb",
        "stdlib/result.crb": ROOT / "stdlib/src/result.crb",
    }
    hashes = {name: sha(path) for name, path in fixtures.items()}
    assert hashes == previous["configuration"]["fixture_sha256"], "Original fixtures changed"
    workspace = Path(tempfile.mkdtemp(prefix="corbo-hex-stage-times-"))
    for name, path in fixtures.items():
        dest = workspace / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, dest)
        assert sha(dest) == hashes[name]
    sources = {}
    for directory in [ROOT / "src", ROOT / "stdlib"]:
        for path in sorted(directory.rglob("*")):
            if path.is_file() and path.suffix in {".rs", ".ebnf", ".crb", ".cpp", ".hpp", ".h"}:
                sources[str(path.relative_to(ROOT))] = sha(path)
    for name in ["Cargo.toml", "Cargo.lock"]:
        sources[name] = sha(ROOT / name)
    prior_sources = previous["configuration"]["source_sha256"]
    changed = [name for name, digest in sources.items() if prior_sources.get(name) != digest]
    artifact = workspace / "hex-client"
    command = [str(compiler), "build", str(workspace / "client.crb"), "--stdlib-dir",
               str(workspace / "stdlib"), "-o", str(artifact)]
    if args.dump_stages is not None:
        command.extend(["--dump-stages", str(args.dump_stages.resolve())])
    output.parent.mkdir(parents=True, exist_ok=True)
    stderr_path = output.with_suffix(".stderr.log")
    stdout_path = output.with_suffix(".stdout.log")
    result = {
        "status": "running",
        "timestamp_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "host": platform.platform(),
        "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
        "cpp": subprocess.check_output(["c++", "--version"], text=True).splitlines()[0],
        "compiler": {"path": str(compiler), "sha256": sha(compiler)},
        "collector": {"path": str(Path(__file__).resolve()), "sha256": sha(Path(__file__))},
        "profile": "debug Rust compiler, default release native profile",
        "fixture_sha256": hashes, "source_sha256": sources,
        "source_files_changed_since_previous_measurement": changed,
        "command": command, "environment": {"CORBO_TIMINGS": "1"},
        "stderr_log": str(stderr_path), "stdout_log": str(stdout_path),
        "method": args.description or "one serial compiler invocation; RAII wall-clock spans on existing stage boundaries; parent wall self time subtracts the union of direct-child intervals; worker elapsed spans may overlap",
        "previous_uninstrumented_measurement": "80-evolving-flow-hex.json",
    }
    output.write_text(json.dumps(result, indent=2) + "\n")
    env = os.environ.copy()
    env["CORBO_TIMINGS"] = "1"
    if "CORBO_OWNERSHIP_WORKERS" in env:
        result["environment"]["CORBO_OWNERSHIP_WORKERS"] = env["CORBO_OWNERSHIP_WORKERS"]
        output.write_text(json.dumps(result, indent=2) + "\n")
    print("Starting full hex stage timings; live records:", stderr_path, flush=True)
    start = time.perf_counter()
    with stdout_path.open("w") as stdout, stderr_path.open("w") as stderr:
        process = subprocess.run(["/usr/bin/time", "-lp", *command], cwd=ROOT, env=env,
                                 stdout=stdout, stderr=stderr)
    result["elapsed_seconds"] = time.perf_counter() - start
    text = stderr_path.read_text()
    rss = re.search(r"^\s*(\d+)\s+maximum resident set size\s*$", text, re.MULTILINE)
    if rss is None:
        raise SystemExit("Missing RSS: macOS time needs resource-stat access; sample is incomplete")
    result["peak_rss_bytes"] = int(rss.group(1))
    result["exit_code"] = process.returncode
    result["artifact_exists"] = artifact.is_file()
    result["spans"], result["stages"] = parse_timings(text)
    result["outside_compilation_seconds"] = result["elapsed_seconds"] - result["stages"]["compilation"]["inclusive_ns"] / 1e9
    if process.returncode == 0:
        binary = subprocess.run([str(artifact)], capture_output=True, text=True, cwd=workspace)
        result["native"] = {"exit_code": binary.returncode, "stdout": binary.stdout,
                            "stderr": binary.stderr, "sha256": sha(artifact)}
    assert {name: sha(path) for name, path in fixtures.items()} == hashes
    assert sha(compiler) == result["compiler"]["sha256"]
    assert all(sha(ROOT / name) == digest for name, digest in sources.items())
    result["status"] = "complete"
    output.write_text(json.dumps(result, indent=2) + "\n")
    print("Total seconds:", result["elapsed_seconds"], flush=True)
    for name, row in result["stages"].items():
        print(name, "calls", row["calls"], "inclusive", row["inclusive_ns"] / 1e9,
              "self", row["self_ns"] / 1e9, flush=True)
    assert process.returncode == 0 and result["native"]["exit_code"] == 42
    print("Actual native exit: 42; saved", output, flush=True)

if __name__ == "__main__":
    main()
