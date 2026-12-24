# SPDX-License-Identifier: MIT OR Apache-2.0
"""Build standalone clients against the installed sources and run in fresh directories."""
from argparse import ArgumentParser
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

STD = Path(__file__).resolve().parents[1]
REPO = STD.parent
REPRO = REPO / "docs" / "reproducers"
CLIENTS = {p.stem: p for p in (STD / "tests").glob("*.crb")}
INTERNAL = {
    "split": "text",
    "zstd": "compression/zstd",
    "dictionary": "compression/zstd",
    "zentropy": "compression/zstd",
    "sequences": "compression/zstd",
    "fse": "compression/zstd",
    "reactor": "sys/net/reactor",
    "literals": "compression/zstd",
    "huffman": "compression/zstd",
    "extensions": "crypto/x509",
    "signature_der": "crypto/p256",
    "limbs": "crypto/p256",
    "point": "crypto/p256",
    "blake": "crypto/argon2id",
    "aes": "crypto/aes",
    "ghash": "crypto/aes",
    "http": "net/http",
    "hello": "net/tls",
    "identity": "crypto/x509",
    "x509": "crypto/x509",
    "file_path": "io",
    "dynamic_encode": "compression/gzip",
    "deflate": "compression/gzip",
    "entropy": "compression/gzip",
}
CLIENTS.update({k: STD / "tests/internal" / f"{k}.crb" for k in INTERNAL})
CLIENTS.update({
    "hex": REPRO / "std-hex/client.crb",
    "binary": REPRO / "std-binary/client.crb",
    "empty": REPRO / "std-binary/empty.crb",
})


def run(compiler, key):
    with tempfile.TemporaryDirectory(prefix="corbo-std-") as directory:
        work = Path(directory)
        binary = work / "test-client"
        source = CLIENTS[key]
        if key in INTERNAL:
            # Use ordinary package visibility to test private helpers. Each
            # module file is byte-identical to the installed implementation.
            source = work / "checks"
            (source / "src").mkdir(parents=True)
            for module in (STD / "src" / INTERNAL[key]).glob("*.crb"):
                shutil.copyfile(module, source / "src" / module.name)
            shutil.copyfile(CLIENTS[key], source / "src/main.crb")
            (source / "package.toml").write_text('[package]\nname = "checks"\n')
        subprocess.run(
            [compiler, "build", source, "--stdlib-dir", STD / "src", "-o", binary],
            cwd=work, check=True, timeout=240,
        )
        # Building the compiler in debug mode and running generated native
        # code are distinct costs. Give long-running vectors a separate limit.
        large = {
            "rsa_public_pem", "rsa_private_pem", "p256_pem", "decode_zstd",
            "encode_zstd", "zentropy", "dynamic_encode", "pkcs8", "pkcs8_pem",
        }
        timeout = 300 if key in large else 90
        if key == "argon2id":
            timeout = 1200
        result = subprocess.run([binary], cwd=work, timeout=timeout)
        if result.returncode != 42:
            raise RuntimeError(f"expected exit 42, got {result.returncode}")
        if key == "files" and ((work / "a").exists() or (work / "b").exists()):
            raise RuntimeError("file cleanup failed")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, default=REPO / "target/debug/corboc-rs")
    parser.add_argument("cases", nargs="*", help="default: " + ", ".join(sorted(CLIENTS)))
    args = parser.parse_args()
    cases = args.cases or sorted(CLIENTS)
    unknown = set(cases) - CLIENTS.keys()
    if unknown:
        parser.error("unknown clients " + ", ".join(sorted(unknown)))
    failed = []
    for key in cases:
        try:
            run(args.compiler.resolve(), key)
            print(f"PASS {key}", flush=True)
        except (OSError, RuntimeError, subprocess.SubprocessError) as error:
            print(f"FAIL {key} {error}", file=sys.stderr, flush=True)
            failed.append(key)
    print(f"{len(cases)-len(failed)} passed, {len(failed)} failed")
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())
