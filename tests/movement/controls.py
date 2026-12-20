"""Proof sensitivity checks. Only run inside the isolated build workspace."""
from pathlib import Path
import subprocess

EDITS = {
    "wall": ("space2/sweep/src/lib.rt", "cell * 4096 - 2048", "cell * 4096 - 2047", "axis"),
    "axis-order": ("space2/sweep/src/lib.rt", "true, y, u, keys", "true, y, x, keys", "jump"),
    "player-input": ("games/room/motion/src/lib.rt", "by, input / 16", "by, input % 16", "pair"),
}


def controls(work: Path, report: Path, command):
    for case, (path, before, after, function) in EDITS.items():
        source = work / path
        original = source.read_text()
        if original.count(before) != 1:
            raise RuntimeError(f"Mutation failed to apply: {case}")
        try:
            source.write_text(original.replace(before, after))
            result = subprocess.run(command, cwd=work, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        finally:
            source.write_text(original)
        (report / (case + ".log")).write_bytes(result.stdout)
        diagnostic = result.stdout.decode()
        clause = "second" if case == "player-input" else "exact"
        if (result.returncode != 1 or f"error: `{function}` has goals" not in diagnostic
                or f"goal returns-clause-{clause}," not in diagnostic):
            raise RuntimeError(f"Expected {function} proof failure for {case}")
        print(f"Rejected {case} in {function}", flush=True)
