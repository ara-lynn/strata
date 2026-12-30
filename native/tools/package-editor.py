"""Package two hosts without making per-application copies of game resources."""
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys

native = Path(__file__).resolve().parents[1]
profile, portable = sys.argv[1], sys.argv[2] == "true"
output = native / "target" / ("STRATA-Portable" if portable else "STRATA-Workspace")
source = native.parent / "games" / "strata"
output.mkdir(parents=True, exist_ok=True)
if portable:
    shared = output / "Game"
    # Updating the apps must never overwrite the user's edited game package.
    if not shared.exists():
        shutil.copytree(source, shared)
    project_link = "../../../Game"
else:
    shared = source
    project_link = str(shared)

for binary, name, identifier in [
    ("strata-native", "STRATA", "local.strata.workspace.game"),
    ("strata-editor", "STRATA-Editor", "local.strata.workspace.editor"),
]:
    executable = native / "target" / profile / binary
    # Validate actual shared data before producing an apparently usable app.
    environment = {k: v for k, v in os.environ.items() if k != "STRATA_CONFIG_DIR"}
    subprocess.run([str(executable), "--project", str(shared), "--game-check"],
                   check=True, env=environment)
    bundle = output / f"{name}.app"
    macos = bundle / "Contents" / "MacOS"
    resources = bundle / "Contents" / "Resources"
    macos.mkdir(parents=True, exist_ok=True)
    resources.mkdir(parents=True, exist_ok=True)
    temporary = macos / f".{binary}.{os.getpid()}"
    shutil.copy2(executable, temporary)
    temporary.replace(macos / binary)
    runner = macos / "launch"
    runner.write_text(f'#!/bin/sh\nexec "$(dirname "$0")/{binary}" --gpu-grains "$@"\n')
    runner.chmod(0o755)
    (resources / "strata-project.json").write_text(
        json.dumps({"game_dir": project_link}, ensure_ascii=False) + "\n")
    with (bundle / "Contents" / "Info.plist").open("wb") as stream:
        plistlib.dump({
            "CFBundleExecutable": "launch",
            "CFBundleIdentifier": identifier,
            "CFBundleName": name,
            "CFBundleDisplayName": name,
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": "0.1.0",
            "CFBundleVersion": "1",
            "NSHighResolutionCapable": True,
        }, stream)
    tools = resources / "tools"
    tools.mkdir(exist_ok=True)
    for tool in ("import-atlas.mjs", "import-guide.mjs"):
        shutil.copy2(native / "tools" / tool, tools / tool)
    licenses = resources / "Licenses"
    licenses.mkdir(exist_ok=True)
    shutil.copy2(native.parent / "engine-data/ui/Cantarell-LICENSE.txt",
                 licenses / "Cantarell.txt")
    subprocess.run(["codesign", "--force", "--sign", "-", str(bundle)], check=True)
    subprocess.run(["codesign", "--verify", "--deep", "--strict", str(bundle)], check=True)
    print(bundle)
print(f"Shared game package: {shared}")
