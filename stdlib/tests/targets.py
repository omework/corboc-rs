# SPDX-License-Identifier: MIT OR Apache-2.0
"""Exercise the platform clients through the last supported cross-target stage."""
from pathlib import Path
import subprocess
import tempfile

STD = Path(__file__).resolve().parents[1]
COMPILER = STD.parent / "target/debug/corboc-rs"


def main():
    with tempfile.TemporaryDirectory(prefix="corbo-targets-") as directory:
        for arch in ("aarch64", "x86_64"):
            for os, stage, names in [
                ("windows", "check", ("files", "public_file", "public_file_errors", "random", "clock", "sockets", "gcm", "sha256")),
                ("linux", "emit-cpp", ("files", "public_file", "public_file_errors", "random", "clock", "sockets", "gcm", "sha256")),
            ]:
                for name in names:
                    target = f"{os}-{arch}"
                    output = Path(directory) / f"{target}-{name}.cpp"
                    command = [
                        COMPILER, stage, STD / "tests" / f"{name}.crb",
                        "--stdlib-dir", STD / "src", "--target", target,
                    ]
                    if stage == "emit-cpp":
                        command.extend(["-o", output])
                    subprocess.run(command, cwd=directory, check=True, timeout=240)
                    if stage == "emit-cpp" and not output.stat().st_size:
                        raise RuntimeError(f"empty C++ for {name} on {target}")
                    print(f"PASS {target} {stage} {name}", flush=True)


if __name__ == "__main__":
    main()
