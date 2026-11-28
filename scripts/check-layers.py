#!/usr/bin/env python3
"""Fail fast when workspace dependencies violate the architecture's layer direction."""
from pathlib import Path
import tomllib

root = Path(__file__).resolve().parents[1]
layers = {"lcd-profile": 0, "lcd-store": 0, "lcd-plan": 1, "lcd-engine": 1, "lcd-app": 2, "lcd": 4}
for manifest in sorted((root / "crates").glob("*/Cargo.toml")):
    data = tomllib.loads(manifest.read_text())
    name = data["package"]["name"]
    for section in ("dependencies", "build-dependencies"):
        for dependency in data.get(section, {}):
            if dependency in layers:
                assert layers[dependency] <= layers[name], f"{name} imports higher-layer {dependency}"
                if name == "lcd-plan":
                    assert dependency == "lcd-profile", "Pure planning may depend only on the model"
print("Workspace dependency layers verified")
