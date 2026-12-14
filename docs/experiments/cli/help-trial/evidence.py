"""Write or verify a SHA-256 manifest of an evidence directory."""

import argparse
import hashlib
import json
from pathlib import Path


def inventory(root):
    files = []
    for path in sorted(root.rglob("*")):
        relative = path.relative_to(root).as_posix()
        if path.is_symlink():
            raise ValueError(f"symlink: {relative}")
        if path.is_dir():
            continue
        if not path.is_file():
            raise ValueError(f"expected regular file: {relative}")
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
            files.append({"path": relative, "bytes": stream.tell(), "sha256": digest})
    if not files:
        raise ValueError("evidence directory is empty")
    return {"algorithm": "SHA-256", "files": files}


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("mode", choices=("write", "verify"))
    cli.add_argument("root", type=Path)
    cli.add_argument("manifest", type=Path, help="manifest outside the evidence directory")
    args = cli.parse_args()
    try:
        root = args.root.resolve(strict=True)
        manifest = args.manifest.resolve()
        if not root.is_dir() or manifest.is_relative_to(root):
            raise ValueError("manifest must be outside the evidence directory")
        result = inventory(root)
        if args.mode == "write":
            with manifest.open("x", encoding="utf-8") as stream:
                json.dump(result, stream, indent=2, ensure_ascii=True)
                stream.write("\n")
        elif json.loads(manifest.read_bytes()) != result:
            raise ValueError("evidence inventory or SHA-256 changed")
        print(f"{args.mode}: {len(result['files'])} files")
    except (OSError, ValueError) as exc:
        cli.error(str(exc))


if __name__ == "__main__":
    main()
