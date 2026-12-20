"""Run fast Linux checks, or prove all Phase 1 fixtures in one Bazel workspace."""
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / "week1"), str(ROOT / "week2")]
import check as room
import verify as motion
from probe import check_pipe


def quick():
    for path in ROOT.rglob("*.py"):
        compile(path.read_bytes(), str(path), "exec")
    for path in (ROOT / "tools").glob("*.sh"):
        subprocess.run(["bash", "-n", path], check=True)

    first = json.loads((ROOT / "docs/week1-results.json").read_text())
    second = json.loads((ROOT / "docs/week2-results.json").read_text())
    for key in ("revision", "compiler_sha256"):
        if first[key] != second[key]:
            raise ValueError(f"Different fixture toolchains for {key}")
    for hashes, target in [(first["matching_sha256"], "motion"), (second["sha256"], "room")]:
        for name in ("cat", "echo", target):
            for suffix in ("", ".theorem", ".verdict"):
                if not re.fullmatch("[0-9a-f]{64}", hashes[name + suffix]):
                    raise ValueError(f"Invalid digest for {name + suffix}")
            if hashes[name] != hashes[name + ".verdict"]:
                raise ValueError(f"Verdict mismatch for {name}")
    room.check_core(second["core_labels"])
    try:
        room.check_core([*second["core_labels"], "//games/room:room"])
    except RuntimeError as error:
        if "//games/room:room" not in str(error):
            raise
    else:
        raise RuntimeError("Core accepted a game dependency")
    print("Historical verdict pairs and dependency controls passed")
    check_pipe(Path("/bin/cat"))
    print("Host pipe control", room.exchange(Path("/bin/cat")))


def prove(rattle):
    compiler = room.digest(rattle / "build/rattle")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        work = root / "workspace"
        motion.stage(work, rattle, ROOT / "week1")
        for folder in ("core", "space2", "games"):
            shutil.copytree(ROOT / folder, work / folder)
        evidence = root / "room"
        evidence.mkdir()
        try:
            motion.dependencies(work, root)
            room.audit(work, evidence)
            targets = sorted(set(motion.TARGETS + room.TARGETS))
            command = [*room.BAZEL, "build", "--jobs=1", "--disk_cache=", "--remote_cache=", *targets]
            subprocess.run(command, cwd=work, check=True)
            motion.archive(work, root / "bin")
            motion.check(root / "bin")
            room.check_binaries(work, evidence)
            for name in ("cat", "echo"):
                print(name, room.exchange(evidence / name))
            motion.negative(work, 1, root)
            room.negative_controls(work, evidence, command)
            if room.digest(rattle / "build/rattle") != compiler:
                raise RuntimeError("Compiler changed during verification")
        finally:
            subprocess.run([*room.BAZEL, "shutdown"], cwd=work, check=True)


if __name__ == "__main__":
    if len(sys.argv) == 1:
        quick()
    else:
        prove(Path(sys.argv[1]).resolve())
