"""Verify the movement libraries and both executables in a fresh Linux workspace."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

from controls import EDITS, controls
from reference import check as compare

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "week2"))
from check import BAZEL, check_core, digest, query

TARGETS = ["//tests/movement:movement", "//tests/witness:witness"]
PACKAGES = ["core/timeline", "space2/sweep", "games/room/motion", "tests/movement", "tests/witness"]


def stage(work, rattle):
    files = [Path("tools/movement.sh"), Path("week2/check.py"), Path("toolchain.lock"),
             Path("tools/phase1.sh"), Path("week2/pipe_test.py"), Path("week1/echo/specialize.py")]
    work.mkdir()
    for folder in PACKAGES:
        for path in sorted((ROOT / folder).rglob("*")):
            if not path.is_file() or "__pycache__" in path.parts:
                continue
            relative = path.relative_to(ROOT)
            files.append(relative)
            out = work / relative
            out.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, out)
    shutil.copyfile(rattle / ".bazelversion", work / ".bazelversion")
    (work / "MODULE.bazel").write_text(
        'module(name = "taktvale")\nbazel_dep(name = "rattle")\n'
        f'local_path_override(module_name = "rattle", path = {json.dumps(str(rattle))})\n')
    return {str(f): digest(work / f if (work / f).is_file() else ROOT / f) for f in files}


def audit(work, dest):
    graph = query(work, "deps(//core/...)")
    (dest / "core.txt").write_bytes(graph)
    check_core(graph.decode().splitlines())
    expr = 'kind("^_(library|binary) rule$", deps(set(' + " ".join(TARGETS) + ')))'
    xml = query(work, expr, "--output=xml", "--xml:default_values")
    (dest / "rules.xml").write_bytes(xml)
    rules = {}
    for rule in ET.fromstring(xml).findall("rule"):
        name = rule.attrib["name"]
        attrs = {x.get("name"): x for x in rule}
        entry = {"kind": rule.attrib["class"], "shims": attrs["shims"].get("value")}
        for field in ("deps", "axioms", "unproved"):
            entry[field] = [x.attrib["value"] for x in attrs[field]]
        for field in ("proved", "proves_on_build", "o3", "whole_program", "fallback", "baseline"):
            if field in attrs:
                entry[field] = attrs[field].attrib["value"] == "true"
        if not entry["proved"] or not entry["proves_on_build"] or entry["axioms"] or entry["shims"]:
            raise RuntimeError(f"Unexpected proof settings for {name}")
        if entry["unproved"] and not name.startswith("@rattle//library/"):
            raise RuntimeError(f"Unproved application code in {name}")
        rules[name] = entry
    if {name for name, r in rules.items() if r["kind"] == "_binary"} != set(TARGETS):
        raise RuntimeError("Missing or unexpected executable")
    motion = "//games/room/motion:motion"
    if any(motion not in rules[t]["deps"] for t in TARGETS):
        raise RuntimeError("Both executables must use the paired movement function")
    if "//space2/sweep:sweep" not in rules[motion]["deps"]:
        raise RuntimeError("Room must use the verified sweep")
    (dest / "dependencies.json").write_text(json.dumps(rules, indent=2, sort_keys=True) + "\n")
    return {name: rule for name, rule in rules.items() if not name.endswith(".tests")}


def archive(work, dest):
    hashes = {}
    for label in TARGETS:
        package, name = label[2:].split(":")
        binary = work / "bazel-bin" / package / name
        if binary.with_suffix(".verdict.axioms").exists():
            raise RuntimeError(f"Unexpected axiom list for {name}")
        for suffix in ("", ".theorem", ".verdict"):
            source = binary.with_suffix(suffix)
            if not source.stat().st_size:
                raise RuntimeError(f"Empty artifact: {source}")
            shutil.copy2(source, dest / source.name)
            hashes[source.name] = digest(dest / source.name)
        if hashes[name] != hashes[name + ".verdict"]:
            raise RuntimeError(f"Verdict does not match {name}")
    return hashes


def run(rattle, jobs):
    dest = Path(tempfile.mkdtemp(prefix="movement-", dir=rattle.parent.parent))
    print(f"Evidence: {dest}", flush=True)
    work = dest / "workspace"
    compiler = rattle / "build/rattle"
    report = {"revision": rattle.parent.name, "compiler_sha256": digest(compiler),
              "input_sha256": stage(work, rattle)}
    command = [*BAZEL, "build", f"--jobs={jobs}", "--disk_cache=", "--remote_cache=", *TARGETS]
    try:
        report["rules"] = audit(work, dest)
        start = time.monotonic()
        with (dest / "build.log").open("w") as log:
            print(" ".join(command), file=log, flush=True)
            subprocess.run(command, cwd=work, stdout=log, stderr=subprocess.STDOUT, check=True)
        report["build_seconds"] = round(time.monotonic() - start, 2)
        report["sha256"] = archive(work, dest)
        subprocess.run([dest / "witness"], check=True, timeout=5)
        report["comparison"] = compare(dest / "movement")
        print(report["comparison"], flush=True)
        controls(work, dest, command)
        if digest(compiler) != report["compiler_sha256"]:
            raise RuntimeError("Compiler changed during verification")
        for name, expected in report["input_sha256"].items():
            if digest(ROOT / name) != expected or (
                    (work / name).exists() and digest(work / name) != expected):
                raise RuntimeError(f"Changed input: {name}")
        report["negative_controls"] = list(EDITS)
        (dest / "passed.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
        print("Movement checks passed")
    finally:
        subprocess.run([*BAZEL, "shutdown"], cwd=work, check=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]), int(sys.argv[2]))
