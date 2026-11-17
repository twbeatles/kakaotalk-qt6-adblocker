"""Prepare a local QML change for review; never attach to or modify KakaoTalk.

The input must be the exact MainWindowContent resource recovered from the
verified 26.9.2.447 executable. Full proprietary QML stays in evidence/private.
"""

import argparse
import difflib
import hashlib
import json
from pathlib import Path

SOURCE_SHA256 = "b4dd144755b7ec64be41d54972568d0466ec5b446c7f60a574159286c6bfc423"
TARGET_SHA256 = "3d9dc1f71d93920e872fbe4f4a0db0028a9c8ff489c06f1f0eb837a83bb317c9"
ORIGINAL = "visible: status === Loader.Ready && (adBannerController?.bannerModel?.isVisible ?? false)"
REPLACEMENT = (
    "visible: false // local reflow candidate: exclude banner from ColumnLayout"
)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True, type=Path)
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=Path(__file__).resolve().parents[1]
        / "evidence/private/reflow-candidate",
    )
    args = parser.parse_args()
    raw = args.source.read_bytes()
    if hashlib.sha256(raw).hexdigest() != SOURCE_SHA256:
        parser.error("unverified QML resource: source hash does not match this build")
    original = raw.decode("utf-8")
    if original.count(ORIGINAL) != 1:
        parser.error("expected exactly one bannerLoader visibility binding")
    changed = original.replace(ORIGINAL, REPLACEMENT, 1)
    args.output_dir.mkdir(parents=True, exist_ok=True)
    (args.output_dir / "MainWindowContent.original.qml").write_bytes(raw)
    patched = changed.encode("utf-8")
    (args.output_dir / "MainWindowContent.candidate.qml").write_bytes(patched)
    diff = "".join(
        difflib.unified_diff(
            original.splitlines(keepends=True),
            changed.splitlines(keepends=True),
            fromfile="MainWindowContent.original.qml",
            tofile="MainWindowContent.candidate.qml",
        )
    )
    (args.output_dir / "reflow.patch").write_bytes(diff.encode("utf-8"))
    manifest = {
        "status": "PREPARED_NOT_APPLIED",
        "target_executable_sha256": TARGET_SHA256,
        "source_sha256": SOURCE_SHA256,
        "candidate_sha256": hashlib.sha256(patched).hexdigest(),
        "changed_bindings": 1,
        "installs_or_attaches": False,
        "runtime_reflow_verified": False,
    }
    (args.output_dir / "manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n",
        encoding="utf-8",
    )
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
