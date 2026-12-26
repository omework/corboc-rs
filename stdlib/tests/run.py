# SPDX-License-Identifier: MIT OR Apache-2.0
"""Build standalone clients against the installed sources and run in fresh directories."""
from argparse import ArgumentParser
from pathlib import Path
import shutil
import ssl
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
    "zstd_frame": "compression/zstd",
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
    "nonce": "crypto/p256",
    "agreement": "crypto/p256",
    "key_errors": "crypto/p256",
    "scalar": "crypto/p256",
    "multiply_step": "crypto/p256",
    "point": "crypto/p256",
    "blake": "crypto/argon2id",
    "aes": "crypto/aes",
    "ghash": "crypto/aes",
    "http_errors": "net/http",
    "http_input": "net/http",
    "http_body": "net/http",
    "http": "net/http",
    "finished": "net/tls",
    "flight": "net/tls",
    "hello": "net/tls",
    "identity": "crypto/x509",
    "path_rules": "crypto/x509",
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


# See STD-037. Keep the test entry's datastack policy and all the
# declarations it exercises in one source scope. No source rewriting.
SINGLE_SOURCE = {"net/tls", "crypto/p256", "crypto/x509"}


def test_source(work, key):
    if key in {"cert_policy", "cert_trust"}:
        fixtures = STD / "tests/fixtures/x509"
        for path, name in [("leaf.pem", "a"), ("root.pem", "b")]:
            der = ssl.PEM_cert_to_DER_cert((fixtures / path).read_text())
            (work / name).write_bytes(der)
            (work / name).chmod(0o600)
        source = work / "checks.crb"
        source.write_bytes((fixtures / "input.crb").read_bytes() + b"\n" + CLIENTS[key].read_bytes())
        return source
    if key not in INTERNAL:
        return CLIENTS[key]
    module = INTERNAL[key]
    files = sorted((STD / "src" / module).glob("*.crb"))
    if module in SINGLE_SOURCE:
        source = work / "checks.crb"
        source.write_bytes(b"\n".join(f.read_bytes() for f in [CLIENTS[key], *files]))
        return source

    source = work / "checks"
    (source / "src").mkdir(parents=True)
    for path in files:
        shutil.copyfile(path, source / "src" / path.name)
    shutil.copyfile(CLIENTS[key], source / "src/main.crb")
    (source / "package.toml").write_text('[package]\nname = "checks"\n')
    return source


# Each scalar multiplication runs all 256 bit transitions. Keep
# these additional vectors selectable without changing the existing suite.
EXTENDED = {"agreement", "scalar", "sign", "ecdsa", "cert_trust"}


NEGATIVE = {
    "buffered_reader": [
        ("buffered_masked", "Inactive("),
        ("buffered_send", "parameter requires send"),
        ("buffered_escape", "ScopedEscape"),
    ],
    "http_limits": [
        ("http_readonly", "ReadOnly("),
        ("http_header_write", "ReadOnly("),
        ("http_escape", "returns or contains input storage from [req.line]"),
    ],
}


def run(compiler, key, run_timeout=None, cpu=None):
    with tempfile.TemporaryDirectory(prefix="corbo-std-") as directory:
        work = Path(directory)
        binary = work / "test-client"
        source = test_source(work, key)
        library = STD / "src"
        for case, diagnostic in NEGATIVE.get(key, ()):
            invalid = STD / "tests/negative" / f"{case}.crb"
            result = subprocess.run(
                [compiler, "check", invalid, "--stdlib-dir", library],
                cwd=work, capture_output=True, text=True, timeout=60,
            )
            if result.returncode == 0 or diagnostic not in result.stderr:
                raise RuntimeError(f"{invalid.name}: expected {diagnostic}, got {result.stderr}")
        large_build = key in EXTENDED or key in {
            "private_pem", "private_der", "cert_pem", "p256_pem", "key_errors",
            "cert_key", "cert_point", "cert_issuer", "cert_chain", "tls_path",
            "gzip_stream", "zstd_stream", "flight", "cert_policy", "protected_io",
        }
        build_limit = 480 if large_build else 240
        subprocess.run(
            [compiler, "build", source, "--stdlib-dir", library, "-o", binary,
             *(["--cpu", cpu] if cpu else [])],
            cwd=work, check=True, timeout=build_limit,
        )
        # Building the compiler in debug mode and running generated native
        # code are distinct costs. Give long-running vectors a separate limit.
        large = {
            "rsa_public_pem", "rsa_private_pem", "p256_pem", "decode_zstd",
            "encode_zstd", "cert_pem", "nonce", "finished", "zentropy",
            "dynamic_encode", "pkcs8", "pkcs8_pem", "multiply_step",
            "flight", "protected_io", "cert_issuer", "cert_policy", "http_fixed", "http_chunk", "http_outcomes",
            "public_file", "public_file_errors",
        }
        timeout = 300 if key in large else 90
        if key in {"argon2id", "zstd_stream"}:
            # Zstandard round-trips with both complete workspaces. Initializing
            # 131072 bytes and 36864 words dominates the native run.
            timeout = 1200
        if key in EXTENDED:
            timeout = 14400
        result = subprocess.run([binary], cwd=work, timeout=run_timeout or timeout)
        if result.returncode != 42:
            raise RuntimeError(f"expected exit 42, got {result.returncode}")
        if key in {"files", "buffered_file", "public_file", "public_file_errors"} and ((work / "a").exists() or (work / "b").exists()):
            raise RuntimeError("file cleanup failed")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, default=REPO / "target/debug/corboc-rs")
    parser.add_argument("--cpu", help="pass a target CPU to each native build")
    parser.add_argument("--extended", action="store_true",
                        help="include full P-256 point, signing and verification vectors")
    parser.add_argument("--run-timeout", type=int, help="override each native execution limit in seconds")
    parser.add_argument("cases", nargs="*", help="named clients, including extended cases")
    args = parser.parse_args()
    if args.run_timeout is not None and args.run_timeout <= 0:
        parser.error("--run-timeout must be positive")
    defaults = set(CLIENTS)
    if not args.extended:
        defaults -= EXTENDED
    if not args.cases and not args.extended:
        print("Additional vectors available with --extended:", ", ".join(sorted(EXTENDED)), flush=True)
    cases = args.cases or sorted(defaults)
    unknown = set(cases) - CLIENTS.keys()
    if unknown:
        parser.error("unknown clients " + ", ".join(sorted(unknown)))
    failed = []
    for key in cases:
        try:
            run(args.compiler.resolve(), key, args.run_timeout, args.cpu)
            print(f"PASS {key}", flush=True)
        except (OSError, RuntimeError, subprocess.SubprocessError) as error:
            print(f"FAIL {key} {error}", file=sys.stderr, flush=True)
            failed.append(key)
    print(f"{len(cases)-len(failed)} passed, {len(failed)} failed")
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())
