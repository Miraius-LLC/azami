"""Capture actual Japanese and English CLI help in disposable directories."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("binary", type=Path)
    cli.add_argument("paths", type=Path, help="JSON array of public command paths")
    cli.add_argument("output", type=Path, help="new output directory")
    args = cli.parse_args()
    binary = args.binary.resolve(strict=True)
    paths = json.loads(args.paths.read_bytes())
    if (
        not isinstance(paths, list)
        or not paths
        or paths[0] != []
        or any(
            not isinstance(path, list)
            or len(path) > 2
            or any(not isinstance(word, str) or not re.fullmatch(r"[a-z][a-z0-9-]*", word)
                   for word in path)
            for path in paths
        )
        or len({tuple(path) for path in paths}) != len(paths)
    ):
        cli.error("paths must start with [] and contain unique root/group/leaf paths")
    args.output.mkdir(mode=0o700)
    with binary.open("rb") as stream:
        binary_sha256 = hashlib.file_digest(stream, "sha256").hexdigest()
    metadata = {
        "binary_sha256": binary_sha256,
        "columns": 80,
        "captures": [],
    }
    failed = False
    for locale in ("en", "ja"):
        for index, path in enumerate(paths):
            stem = f"{locale}-{index:02}"
            argv = ["--lang", locale, *path, "--help"]
            with tempfile.TemporaryDirectory(prefix="azami-help-") as scratch:
                root = Path(scratch)
                dirs = {key: str(root / name) for key, name in {
                    "HOME": "home", "XDG_CONFIG_HOME": "config", "XDG_DATA_HOME": "data",
                    "XDG_STATE_HOME": "state", "XDG_CACHE_HOME": "cache",
                    "XDG_RUNTIME_DIR": "runtime", "TMPDIR": "tmp",
                }.items()}
                for directory in dirs.values():
                    Path(directory).mkdir(mode=0o700)
                env = {**dirs, "PATH": os.defpath, "LANG": "C", "LC_ALL": "C",
                       "COLUMNS": "80", "TERM": "dumb", "NO_COLOR": "1"}
                with (args.output / f"{stem}.stdout").open("wb") as stdout, (
                    args.output / f"{stem}.stderr"
                ).open("wb") as stderr:
                    try:
                        result = subprocess.run(
                            [binary, *argv], cwd=root, env=env, stdin=subprocess.DEVNULL,
                            stdout=stdout, stderr=stderr, timeout=10, check=False,
                        )
                        exit_code, error = result.returncode, None
                    except subprocess.TimeoutExpired:
                        exit_code, error = None, "timeout"
                    except OSError as exc:
                        exit_code, error = None, f"spawn errno {exc.errno}"
            metadata["captures"].append({
                "argv": ["azami", *argv], "stdout": f"{stem}.stdout",
                "stderr": f"{stem}.stderr", "exit_code": exit_code, "error": error,
            })
            failed |= exit_code != 0
    (args.output / "capture.json").write_text(json.dumps(metadata, indent=2) + "\n")
    if failed:
        raise SystemExit("one or more captures failed; inspect capture.json and stderr")


if __name__ == "__main__":
    main()
