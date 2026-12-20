"""Check the one-wall fixture, dependency direction and live pipe behavior."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

from pipe_test import exchange

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "week1"))
from echo.specialize import specialize

TARGETS = ["//games/room:room", "//echo:echo", "@rattle//tests/programs/cat:cat"]
BAZEL = ["bazel", "--ignore_all_rc_files"]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def query(work, expression, *options):
    return subprocess.check_output(
        [*BAZEL, "query", "--noimplicit_deps", "--notool_deps", expression, *options],
        cwd=work)


def check_core(labels):
    if "//core/timeline:timeline" not in labels:
        raise RuntimeError("Missing timeline target")
    unexpected = [label for label in labels if not label.startswith(("//core/", "@rattle//library/core:"))]
    if unexpected:
        raise RuntimeError(f"Non-core dependencies: {unexpected}")


def audit(work, dest):
    graph = query(work, "deps(//core/...)")
    (dest / "core.txt").write_bytes(graph)
    check_core(graph.decode().splitlines())
    expression = 'kind("^_(library|binary) rule$", deps(set(' + " ".join(TARGETS) + ')))'
    xml = query(work, expression, "--output=xml", "--xml:default_values")
    (dest / "rules.xml").write_bytes(xml)
    rules = {}
    for rule in ET.fromstring(xml).findall("rule"):
        name = rule.attrib["name"]
        attrs = {x.get("name"): x for x in rule}
        entry = {"kind": rule.attrib["class"]}
        for field in ("deps", "axioms", "unproved"):
            entry[field] = [x.attrib["value"] for x in attrs[field]]
        entry["shims"] = attrs["shims"].get("value")
        for field in ("proved", "proves_on_build", "o3", "whole_program", "fallback"):
            if field in attrs:
                entry[field] = attrs[field].attrib["value"] == "true"
        rules[name] = entry
        if not entry["proved"] or not entry["proves_on_build"] or entry["axioms"] or entry["shims"]:
            raise RuntimeError(f"Unexpected proof settings for {name}")
        if entry["unproved"] and not name.startswith("@rattle//library/"):
            raise RuntimeError(f"Unexpected proof exclusion in {name}")
    if {k for k, v in rules.items() if v["kind"] == "_binary"} != set(TARGETS):
        raise RuntimeError("Missing executable rules")
    if not {"//core/timeline:timeline", "//space2/tiles:tiles"} <= set(rules[TARGETS[0]]["deps"]):
        raise RuntimeError("Room no longer exercises both libraries")
    (dest / "dependencies.json").write_text(json.dumps(rules, sort_keys=True, indent=2) + "\n")


def check_binaries(work, dest):
    out = work / "bazel-bin"
    cat, = out.glob("external/*/tests/programs/cat/cat")
    hashes = {}
    for binary in (cat, out / "echo/echo", out / "games/room/room"):
        if binary.with_suffix(".verdict.axioms").exists():
            raise RuntimeError(f"Unexpected axiom list for {binary.name}")
        for suffix in ("", ".theorem", ".verdict"):
            src = binary.with_suffix(suffix)
            if not src.stat().st_size:
                raise RuntimeError(f"Empty artifact: {src}")
            shutil.copy2(src, dest / src.name)
            hashes[src.name] = digest(dest / src.name)
        if hashes[binary.name] != hashes[binary.name + ".verdict"]:
            raise RuntimeError(f"Verdict mismatch for {binary.name}")
    subprocess.run([dest / "room"], timeout=5, check=True)
    return hashes


def negative_controls(work, dest, command):
    # Inject a real build edge in the disposable workspace, outside the verified sources.
    with tempfile.TemporaryDirectory(dir=work / "core", prefix="boundary_") as tmp:
        (Path(tmp) / "BUILD.bazel").write_text(
            'filegroup(name = "leak", srcs = ["//games/room:room_files"])\n')
        graph = query(work, "deps(//core/...)").decode().splitlines()
        if "//games/room:room_files" not in graph:
            raise RuntimeError("Dependency control did not reach Room")
        try:
            check_core(graph)
        except RuntimeError as error:
            if "//games/room:room_files" not in str(error):
                raise
        else:
            raise RuntimeError("Core accepted a Room dependency")

    source = work / "games/room/src/main.rt"
    original = source.read_text()
    if original.count("y <= 6144") != 1:
        raise RuntimeError("Missing contact threshold")
    try:
        source.write_text(original.replace("y <= 6144", "y <= 6145"))
        result = subprocess.run(command, cwd=work, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        (dest / "overlap.log").write_bytes(result.stdout)
        if result.returncode != 1 or not all(line in result.stdout for line in (
                b"error: `horizontal` has goals", b"clause-legal,", b"clause-path,")):
            raise RuntimeError("Expected rejection of a one-unit overlap")
    finally:
        source.write_text(original)
    print("Rejected the injected Room dependency and the one-unit overlap.")


def run(rattle, jobs):
    dest = Path(tempfile.mkdtemp(prefix="week2-", dir=rattle.parent.parent))
    print(f"Evidence: {dest}", flush=True)
    work = dest / "workspace"
    work.mkdir()
    inputs = {}
    for folder in ("core", "space2", "games"):
        shutil.copytree(ROOT / folder, work / folder, ignore=shutil.ignore_patterns("__pycache__"))
        for file in (work / folder).rglob("*"):
            if file.is_file():
                inputs[str(file.relative_to(work))] = digest(file)
    for path in ("week1/echo/BUILD.bazel", "week1/echo/specialize.py", "week2/check.py",
                 "week2/pipe_test.py", "tools/week2.sh", "toolchain.lock"):
        inputs[path] = digest(ROOT / path)
    (work / "echo").mkdir()
    shutil.copyfile(ROOT / "week1/echo/BUILD.bazel", work / "echo/BUILD.bazel")
    specialize(rattle, work / "echo")
    shutil.copyfile(rattle / ".bazelversion", work / ".bazelversion")
    (work / "MODULE.bazel").write_text(
        'module(name = "taktvale")\nbazel_dep(name = "rattle")\n'
        f'local_path_override(module_name = "rattle", path = {json.dumps(str(rattle))})\n')
    compiler = digest(rattle / "build/rattle")
    try:
        audit(work, dest)
        start = time.monotonic()
        command = [*BAZEL, "build", f"--jobs={jobs}", "--disk_cache=", "--remote_cache=", *TARGETS]
        with (dest / "build.log").open("w") as log:
            print(" ".join(command), file=log, flush=True)
            subprocess.run(command, cwd=work, stdout=log, stderr=subprocess.STDOUT, check=True)
        seconds = round(time.monotonic() - start, 2)
        hashes = check_binaries(work, dest)
        pipes = {name: exchange(dest / name) for name in ("cat", "echo")}
        negative_controls(work, dest, command)
        if digest(rattle / "build/rattle") != compiler:
            raise RuntimeError("Compiler changed")
        if any(digest(ROOT / f) != h for f, h in inputs.items()):
            raise RuntimeError("Inputs changed")
        results = {"compiler_sha256": compiler, "input_sha256": inputs,
                   "build_seconds": seconds, "sha256": hashes, "pipes": pipes}
        (dest / "passed.json").write_text(json.dumps(results, indent=2, sort_keys=True) + "\n")
        print("Week 2 checks passed", pipes)
    finally:
        subprocess.run([*BAZEL, "shutdown"], cwd=work, check=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]), int(sys.argv[2]))
