"""Collect upstream notices for this locked Windows build. Run before ISCC."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess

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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", help="Rust Windows target used for the installer EXE (defaults to rustc host)")
    args = parser.parse_args()
    version = output(["rustc", "-vV"])
    host = re.search(r"^host: (\S+)$", version, re.M).group(1)
    target = args.target or host
    if not re.fullmatch(r"x86_64-pc-windows-(gnu|msvc|gnullvm)", target):
        parser.error("Pass --target for the x86-64 Windows binary being packaged.")
    std_dir = Path(output(["rustc", "--print", "sysroot"])) / "share/doc/rust"
    notice = std_dir / "COPYRIGHT-library.html"
    if not notice.is_file() or not (std_dir / "licenses").is_dir():
        parser.error("Install the rust-docs component for the matching release toolchain first.")
    contents, n = collect(target)
    OUT.mkdir(parents=True, exist_ok=True)
    for f in sorted((std_dir / "licenses").glob("*.txt")):
        contents += "\n\nRust toolchain / " + f.name + "\n\n" + f.read_text(encoding="utf-8-sig")
    (OUT / "Rust-Crates.txt").write_text(contents, encoding="utf-8", newline="\n")
    shutil.copyfile(notice, OUT / "COPYRIGHT-library.html")
    lock_hash = hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest()
    manifest_hash = hashlib.sha256((ROOT / "Cargo.toml").read_bytes()).hexdigest()
    (OUT / "lock-sha.iss").write_text(
        f'#define NoticeLockSHA "{lock_hash}"\n#define NoticeManifestSHA "{manifest_hash}"\n',
        encoding="ascii",
    )
    print(f"Prepared upstream notices for {n} dependency versions and the Rust standard library ({target}).")


if __name__ == "__main__":
    main()
