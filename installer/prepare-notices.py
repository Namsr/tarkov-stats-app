"""Build the release EXE and collect its upstream notices. Run before ISCC."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target" / "notices"


def output(args):
    return subprocess.check_output(args, cwd=ROOT, text=True, encoding="utf-8").strip()


def collect(target):
    metadata = json.loads(output(["cargo", "metadata", "--locked", "--format-version", "1",
                                  "--filter-platform", target]))
    by_id = {p["id"]: p for p in metadata["packages"]}
    graph = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    root = metadata["resolve"]["root"]
    if not root or by_id[root]["name"] != "tarkov-stats-app":
        raise ValueError("Unexpected Cargo workspace; cannot identify the app package.")
    needed, pending = {root}, [root]
    while pending:
        for dep in graph[pending.pop()]["deps"]:
            if dep["pkg"] not in needed:
                needed.add(dep["pkg"])
                pending.append(dep["pkg"])
    packages = sorted((by_id[k] for k in needed - {root}), key=lambda p: (p["name"], p["version"]))
    blocks, index = {}, []
    for p in packages:
        name = f"{p['name']} {p['version']}"
        if not (p["source"] or "").startswith("registry+"):
            raise ValueError(f"{name}: audit this non-registry dependency")
        base = Path(p["manifest_path"]).parent
        files = sorted((f for f in base.iterdir() if f.is_file() and
                       re.match(r"^(licen[cs]e|copying|unlicense|notice|copyright)([-_.].*)?$", f.name, re.I)),
                       key=lambda f: f.name.lower())
        if p.get("license_file"):
            f = (base / p["license_file"]).resolve()
            if base.resolve() not in f.parents or not f.is_file():
                raise ValueError(f"{name}: invalid license_file")
            if f not in files:
                files.append(f)
        if not files:
            raise ValueError(f"{name}: no upstream license text; inspect before packaging")
        index.append(f"{name} | {p.get('license') or 'see license file'} | https://crates.io/crates/{p['name']}/{p['version']}")
        for f in files:
            # Preserve the upstream wording, including its attribution; only normalize line endings.
            body = f.read_text(encoding="utf-8-sig").replace("\r\n", "\n")
            if not body.strip():
                raise ValueError(f"{name}: empty upstream notice {f.name}")
            key = hashlib.sha256(body.encode()).hexdigest()
            if key not in blocks:
                blocks[key] = [body, []]
            blocks[key][1].append(f"{name} / {f.relative_to(base).as_posix()}")
    sections = ["Rust crate notices", "Target: " + target,
                "This inventory includes build-time dependencies and is not a claim that every tool is embedded.",
                "\n".join(index), "SQLite's bundled engine: https://sqlite.org/copyright.html (public domain)."]
    for body, refs in blocks.values():
        sections.extend(["\n".join(refs), body])
    return "\n\n".join(sections) + "\n", len(packages)


def write_atomic(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        temp = Path(f.name)
    try:
        temp.write_bytes(data)
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build(target, rustc):
    # Cargo reports the executable it actually produced, even with a custom target directory.
    args = ["cargo", "build", "--release", "--locked", "--target", target, "--message-format=json-render-diagnostics"]
    env = dict(os.environ, RUSTC=rustc)
    result = subprocess.run(args, cwd=ROOT, env=env, text=True, encoding="utf-8",
                            stdout=subprocess.PIPE, check=True)
    records = [json.loads(line) for line in result.stdout.splitlines() if line.strip()]
    paths = [Path(m["executable"]) for m in records
             if m["reason"] == "compiler-artifact" and m["target"]["name"] == "tarkov-stats-app"
             and m["target"]["kind"] == ["bin"] and m.get("executable")]
    if len(paths) != 1 or not paths[0].is_file():
        raise ValueError("Cargo did not identify precisely one application EXE")
    return paths[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", help="x86-64 Windows target (defaults to the rustc host)")
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    marker = OUT / "lock-sha.iss"
    marker.unlink(missing_ok=True)  # Failure or interruption must leave no valid prior stamp.
    rustc = shutil.which(os.environ.get("RUSTC") or "rustc")
    if not rustc:
        parser.error("Cannot find the release rustc compiler.")
    version = output([rustc, "-vV"])
    host = re.search(r"^host: (\S+)$", version, re.M).group(1)
    target = args.target or host
    if not re.fullmatch(r"x86_64-pc-windows-(gnu|msvc|gnullvm)", target):
        parser.error("Pass --target for the x86-64 Windows binary being packaged.")
    std_dir = Path(output([rustc, "--print", "sysroot"])) / "share/doc/rust"
    notice = std_dir / "COPYRIGHT-library.html"
    texts = sorted((std_dir / "licenses").glob("*.txt"))
    if not notice.is_file() or not notice.stat().st_size or not texts or not all(f.stat().st_size for f in texts):
        parser.error("Install complete rust-docs for the matching release toolchain first.")
    lock, manifest = ROOT / "Cargo.lock", ROOT / "Cargo.toml"
    initial = (digest(lock), digest(manifest))
    exe = build(target, rustc)
    contents, n = collect(target)
    contents = "Rust release toolchain:\n" + version + "\n\n" + contents
    for f in texts:
        contents += "\n\nRust toolchain / " + f.name + "\n\n" + f.read_text(encoding="utf-8-sig")
    crate_out, std_out = OUT / "Rust-Crates.txt", OUT / "COPYRIGHT-library.html"
    staged = ROOT / "target/release/tarkov-stats-app.exe"
    staged.parent.mkdir(parents=True, exist_ok=True)
    exe_bytes, crate_bytes, std_bytes = exe.read_bytes(), contents.encode("utf-8"), notice.read_bytes()
    if exe.resolve() != staged.resolve():
        write_atomic(staged, exe_bytes)
    write_atomic(crate_out, crate_bytes)
    write_atomic(std_out, std_bytes)
    if initial != (digest(lock), digest(manifest)):
        raise ValueError("Cargo inputs changed during packaging; run again.")
    expected = {"NoticeLockSHA": initial[0], "NoticeManifestSHA": initial[1],
                "NoticeExeSHA": hashlib.sha256(exe_bytes).hexdigest(),
                "NoticeCratesSHA": hashlib.sha256(crate_bytes).hexdigest(),
                "NoticeStdSHA": hashlib.sha256(std_bytes).hexdigest()}
    stamp = "".join(f'#define {name} "{value}"\n' for name, value in expected.items())
    write_atomic(marker, stamp.encode("ascii"))  # Must be the last write.
    print(f"Prepared a Windows release binary and notices for {n} dependency versions ({target}).")


if __name__ == "__main__":
    main()
