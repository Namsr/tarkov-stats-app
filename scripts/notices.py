"""Collect the upstream notices from exactly the locked Windows build tree."""
import json
from pathlib import Path
import subprocess
import sys

target = sys.argv[1]
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--offline", "--format-version", "1",
     "--filter-platform", target]))
entries = []
allow = {"MIT", "MIT/Apache-2.0", "MIT OR Apache-2.0", "Apache-2.0 OR MIT",
         "MIT OR Zlib OR Apache-2.0", "0BSD OR MIT OR Apache-2.0",
         "Unlicense OR MIT", "(MIT OR Apache-2.0) AND Unicode-3.0", "Zlib"}
for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
    if package["id"] == metadata["resolve"]["root"]:
        continue
    license_id = package["license"]
    if license_id not in allow:
        raise SystemExit(f"Review license of {package['name']} {license_id}")
    files = {f.name.lower(): f for f in Path(package["manifest_path"]).parent.iterdir()}
    license_file = next((files[k] for k in ("license-mit", "license-mit.md", "license",
                         "license.md", "license.txt") if k in files), None)
    if not license_file:
        raise SystemExit(f"Missing notice for {package['name']}")
    chosen = [license_file]
    if "Unicode-3.0" in license_id:
        chosen.append(files["license-unicode"])
    text = "\n\n".join(f.read_text(encoding="utf-8-sig").strip() for f in chosen)
    entries.append(f"{package['name']} {package['version']} ({license_id})\n{text}")
output = Path("target/Dependency-Licenses.txt")
output.parent.mkdir(exist_ok=True)
output.write_text("\n\n".join(entries) + "\n", encoding="utf-8", newline="\n")
print(f"{len(entries)} Windows dependencies including build dependencies")
