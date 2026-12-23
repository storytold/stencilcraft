#!/usr/bin/env bash
# App-specific package assertions retained alongside shared packaging lint.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

python3 - <<'PYEOF'
import yaml
manifests = []
for name in ("ai.storyteller.stencilcraft.yml", "ai.storyteller.stencilcraft.bundle.yml"):
    with open("packaging/linux/flatpak/" + name) as source:
        manifest = yaml.safe_load(source)
    assert manifest["id"] == "ai.storyteller.stencilcraft" and manifest["command"] == "stencilcraft", name
    manifests.append(manifest)
for key in ("runtime", "runtime-version", "sdk", "finish-args"):
    assert manifests[0][key] == manifests[1][key], f"Flatpak manifests disagree on {key}"

with open("craft-i18n.rev", encoding="utf-8") as pin_file:
    i18n_rev = pin_file.read().strip()
assert len(i18n_rev) == 40 and all(c in "0123456789abcdef" for c in i18n_rev), i18n_rev
i18n_sources = [
    src
    for mod in manifests[0].get("modules", [])
    for src in mod.get("sources", [])
    if isinstance(src, dict) and src.get("dest") == "craft-i18n"
]
assert len(i18n_sources) == 1, "from-source Flatpak manifest must declare the craft-i18n source"
assert i18n_sources[0].get("commit") == i18n_rev, (
    f"Flatpak craft-i18n commit {i18n_sources[0].get('commit')!r} disagrees with craft-i18n.rev {i18n_rev!r}"
)
print("StencilCraft package identity ok")
PYEOF
