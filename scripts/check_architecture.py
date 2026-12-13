"""Check the Rust workspace dependency layers and production source sizes."""

import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
ALLOWED = {
    "assistantctl": {"echo-protocol"},
    "echo-ai-controller": {"echo-protocol"},
    "echo-ai-core": {
        "echo-protocol", "echo-voice", "echo-provider-local-command",
        "echo-provider-mock", "echo-provider-openai",
    },
    "echo-protocol": set(),
    "echo-provider-local-command": {"echo-protocol", "echo-voice"},
    "echo-provider-mock": {"echo-voice"},
    "echo-provider-openai": {"echo-voice", "echo-weather"},
    "echo-voice": {"echo-protocol"},
    "echo-weather": set(),
}
MAX_SOURCE_LINES = 500
# Map paths relative to ROOT to the documented reasons for any exceptions.
SOURCE_EXCEPTIONS = {}


def main():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
        cwd=ROOT,
    ))
    members = set(metadata["workspace_members"])
    packages = [package for package in metadata["packages"] if package["id"] in members]
    names = {package["name"] for package in packages}
    errors = []
    for package in packages:
        name = package["name"]
        if name not in ALLOWED:
            errors.append(f"{name}: declare the crate's allowed workspace dependencies")
        for dependency in package["dependencies"]:
            target = dependency["name"]
            if (dependency["kind"] != "dev" and target in names
                    and target not in ALLOWED.get(name, set())):
                errors.append(f"{name}: dependency on {target} crosses a workspace boundary")

        source = Path(package["manifest_path"]).parent / "src"
        for path in sorted(source.rglob("*.rs")):
            if path.name == "tests.rs" or "tests" in path.relative_to(source).parts:
                continue
            relative = path.relative_to(ROOT).as_posix()
            with path.open(encoding="utf-8") as file:
                lines = sum(1 for _ in file)
            if lines > MAX_SOURCE_LINES and relative not in SOURCE_EXCEPTIONS:
                errors.append(f"{relative}: {lines} lines exceeds {MAX_SOURCE_LINES}")

    if errors:
        raise SystemExit("\n".join(errors))
    print(f"Checked architecture of {len(packages)} Rust crates")


if __name__ == "__main__":
    main()
