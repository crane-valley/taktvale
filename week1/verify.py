"""Build Week 1 probes twice, test them, and retain evidence in Linux storage."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

from echo.specialize import specialize
from probe import check

SOURCE = Path(__file__).resolve().parent
TARGETS = ["@rattle//tests/programs/cat:cat", "//motion:motion", "//echo:echo"]


def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def stage(work, rattle, inputs):
    work.mkdir()
    shutil.copyfile(rattle / ".bazelversion", work / ".bazelversion")
    (work / "MODULE.bazel").write_text(
        'module(name = "taktvale")\nbazel_dep(name = "rattle")\n'
        f'local_path_override(module_name = "rattle", path = {json.dumps(str(rattle))})\n')
    shutil.copytree(inputs / "motion", work / "motion")
    (work / "echo").mkdir()
    shutil.copyfile(inputs / "echo/BUILD.bazel", work / "echo/BUILD.bazel")
    specialize(rattle, work / "echo")


def build(work, jobs, log, targets=TARGETS):
    command = ["bazel", "--ignore_all_rc_files", "build", f"--jobs={jobs}",
               "--disk_cache=", "--remote_cache=", *targets]
    print(f"{log}: checking {', '.join(targets)}", flush=True)
    with log.open("w") as out:
        out.write(" ".join(command) + "\n")
        out.flush()
        result = subprocess.run(command, cwd=work, stdout=out, stderr=subprocess.STDOUT)
    return result.returncode


def archive(work, dest):
    dest.mkdir()
    files = {}
    for target in TARGETS:
        name = target.split(":")[-1]
        root = work / "bazel-bin"
        if name == "cat":
            binary, = root.glob("external/*/tests/programs/cat/cat")
        else:
            binary = root / name / name
        for suffix in ("", ".theorem", ".verdict"):
            src = binary.with_suffix(suffix)
            if not src.stat().st_size:
                raise RuntimeError(f"Empty artifact: {src}")
            shutil.copy2(src, dest / src.name)
            files[src.name] = digest(dest / src.name)
        if files[name] != files[name + ".verdict"]:
            raise RuntimeError(f"Verdict differs from executable: {name}")
        axioms = binary.with_suffix(".verdict.axioms")
        if axioms.exists():
            shutil.copy2(axioms, dest / axioms.name)
            raise RuntimeError(f"Unexpected axiom list: {axioms}")
    return files


def dependencies(work, dest):
    query = 'kind("^_(library|binary) rule$", deps(set(' + " ".join(TARGETS) + ')))'
    xml = subprocess.check_output(
        ["bazel", "--ignore_all_rc_files", "query", "--noimplicit_deps", "--notool_deps",
         query, "--output=xml", "--xml:default_values"], cwd=work)
    (dest / "rules.xml").write_bytes(xml)
    rules = {}
    for rule in ET.fromstring(xml).findall("rule"):
        name = rule.attrib["name"]
        attrs = {x.get("name"): x for x in rule}
        entry = {"kind": rule.attrib["class"]}
        for field in ("deps", "axioms", "unproved"):
            entry[field] = [x.attrib["value"] for x in attrs[field]]
        entry["shims"] = attrs["shims"].get("value")
        for field in ("proved", "proves_on_build", "o3", "whole_program", "fallback", "baseline"):
            if field in attrs:
                entry[field] = attrs[field].attrib["value"] == "true"
        rules[name] = entry
    (dest / "dependencies.json").write_text(json.dumps(rules, indent=2, sort_keys=True) + "\n")
    if {k for k, v in rules.items() if v["kind"] == "_binary"} != set(TARGETS):
        raise RuntimeError("Incomplete executable dependency report")
    for name, rule in rules.items():
        if not rule["proved"] or not rule["proves_on_build"] or rule["axioms"] or rule["shims"]:
            raise RuntimeError(f"Check assumptions for {name}")
        if rule["unproved"] and not name.startswith("@rattle//library/"):
            raise RuntimeError(f"Unexpected unproved modules in {name}")


def negative(work, jobs, dest):
    source = work / "motion/src/main.rt"
    original = source.read_text()
    edits = {
        "false-postcondition": ("ensures legal", "ensures impossible { result ≡ pos 0 }\n    ensures legal"),
        "broken-implementation": ("x + 512", "x + 511"),
    }
    try:
        for case, (before, after) in edits.items():
            if original.count(before) != 1:
                raise RuntimeError(f"Mutation does not apply: {case}")
            source.write_text(original.replace(before, after))
            log = dest / f"{case}.log"
            code = build(work, jobs, log, ["//motion:motion"])
            if code == 0:
                raise RuntimeError(f"Unexpected acceptance: {case}")
            clause = "impossible" if case == "false-postcondition" else "exact"
            diagnostic = log.read_text()
            if (code != 1 or "error: `horizontal` has goals" not in diagnostic
                    or f"goal returns-clause-{clause}," not in diagnostic):
                raise RuntimeError(f"Unexpected failure for {case}. See {log}")
            print(f"{case}: rejected at horizontal/{clause}")
    finally:
        source.write_text(original)


def run(rattle, jobs):
    home = rattle.parent.parent
    root = Path(tempfile.mkdtemp(prefix="week1-", dir=home))
    print(f"Evidence: {root}", flush=True)
    shutil.copyfile(SOURCE.parent / "toolchain.lock", root / "toolchain.lock")
    shutil.copytree(SOURCE, root / "inputs")
    compiler = rattle / "build/rattle"
    record = {"compiler": digest(compiler), "runs": []}
    for n in (1, 2):
        run_dir = root / f"run-{n}"
        run_dir.mkdir()
        work = run_dir / "workspace"
        stage(work, rattle, root / 'inputs')
        started = time.monotonic()
        try:
            if build(work, jobs, run_dir / "build.log"):
                raise RuntimeError(f"Build failed. See {run_dir}/build.log")
            elapsed = round(time.monotonic() - started, 2)
            files = archive(work, run_dir / "bin")
            dependencies(work, run_dir)
            check(run_dir / "bin")
            record["runs"].append({"seconds": elapsed, "sha256": files})
            print(f"Clean build {n} checked in {elapsed}s", flush=True)
            if n == 2:
                negative(work, jobs, run_dir)
        finally:
            subprocess.run(["bazel", "--ignore_all_rc_files", "shutdown"], cwd=work, check=True)
    if digest(compiler) != record["compiler"]:
        raise RuntimeError("Compiler changed during verification")
    if (root / "run-1/dependencies.json").read_bytes() != (root / "run-2/dependencies.json").read_bytes():
        raise RuntimeError("Dependency settings changed across builds")
    for target in TARGETS:
        name = target.split(":")[-1]
        if record["runs"][0]["sha256"][name] != record["runs"][1]["sha256"][name]:
            raise RuntimeError(f"Clean rebuild differs for {name}")
    (root / "passed.json").write_text(json.dumps(record, indent=2) + "\n")
    print(f"Week 1 checks passed. See {root}/passed.json")


if __name__ == "__main__":
    run(Path(sys.argv[1]), int(sys.argv[2]))
