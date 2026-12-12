"""Require that the isolated Tauri test resolves only production-pinned crates."""
from pathlib import Path
import tomllib

def locked(path):
    with path.open("rb") as handle:
        packages = tomllib.load(handle)["package"]
    return {(p["name"], p["version"], p["source"], p["checksum"])
            for p in packages if "source" in p}

root = Path(__file__).resolve().parents[2]
production = locked(root / "src-tauri" / "Cargo.lock")
fixture = locked(Path(__file__).with_name("native-window") / "Cargo.lock")
assert fixture and fixture <= production, "native proof dependencies diverged from production lock"
assert any(p[:2]==("tauri", "2.12.5") for p in fixture)
assert any(p[:2]==("tauri-build", "2.7.4") for p in fixture)
print(f"ANILIB_NATIVE_FIXTURE_LOCK_SUBSET_PASS {len(fixture)}")
