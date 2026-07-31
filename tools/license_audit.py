from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
from pathlib import Path
from typing import Any


PROHIBITED_LICENSE_TERMS = re.compile(
    r"(?:AGPL|(?<!L)GPL|LGPL|SSPL|BUSL|Commons Clause)", re.IGNORECASE
)


def cargo_packages(repo_root: Path) -> list[dict[str, str]]:
    process = subprocess.run(
        [
            "cargo",
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
        ],
        cwd=repo_root,
        check=True,
        stdout=subprocess.PIPE,
        text=True,
    )
    metadata = json.loads(process.stdout)
    packages = []
    for package in metadata["packages"]:
        if not package.get("source"):
            continue
        packages.append(
            {
                "ecosystem": "cargo",
                "name": package["name"],
                "version": package["version"],
                "license": package.get("license") or "",
                "source": package["source"],
            }
        )
    return sorted(packages, key=lambda item: (item["name"], item["version"]))


def audit(repo_root: Path) -> dict[str, Any]:
    packages = cargo_packages(repo_root)
    packages.append(
        {
            "ecosystem": "python-build-tool",
            "name": "XlsxWriter",
            "version": "3.x (build-time only)",
            "license": "BSD-2-Clause",
            "source": "https://github.com/jmcnamara/XlsxWriter",
        }
    )
    missing = [package for package in packages if not package["license"]]
    prohibited = [
        package
        for package in packages
        if PROHIBITED_LICENSE_TERMS.search(package["license"])
    ]
    lock_hash = hashlib.sha256((repo_root / "Cargo.lock").read_bytes()).hexdigest()
    return {
        "schemaVersion": 1,
        "cargoLockSha256": lock_hash,
        "dependencyCount": len(packages),
        "result": "pass" if not missing and not prohibited else "review-required",
        "policy": (
            "Automated check accepts dependencies with a declared permissive license and "
            "flags missing or strong-copyleft/custom terms. It is not legal advice."
        ),
        "missingLicense": missing,
        "prohibitedOrReviewRequired": prohibited,
        "dependencies": packages,
    }


def markdown(report: dict[str, Any]) -> str:
    lines = [
        "# WireType dependency license inventory",
        "",
        f"Result: **{report['result']}**",
        "",
        report["policy"],
        "",
        f"Cargo.lock SHA-256: `{report['cargoLockSha256']}`",
        "",
        "| Ecosystem | Package | Version | Declared license |",
        "| --- | --- | --- | --- |",
    ]
    for package in report["dependencies"]:
        lines.append(
            "| {ecosystem} | {name} | {version} | {license} |".format(**package)
        )
    lines.extend(
        [
            "",
            "This inventory covers code dependencies only. Dictionary/data licensing is "
            "tracked separately in `data/SOURCES.md` and `specs/license-audit.md`.",
            "",
        ]
    )
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--json", type=Path)
    parser.add_argument("--markdown", type=Path)
    args = parser.parse_args()
    repo_root = Path(__file__).resolve().parents[1]
    report = audit(repo_root)
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(
            json.dumps(report, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
    if args.markdown:
        args.markdown.parent.mkdir(parents=True, exist_ok=True)
        args.markdown.write_text(markdown(report), encoding="utf-8")
    if report["result"] != "pass":
        print(json.dumps(report, ensure_ascii=False, indent=2))
        return 1
    print(f"dependency license inventory passed: {report['dependencyCount']} packages")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
