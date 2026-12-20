"""Compare the checked motion executable with a literal one-unit walk."""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import random
import struct
import subprocess
import time

TILE = 4096
BODY = 2048
WIDTH, HEIGHT = 16 * TILE, 12 * TILE
XMAX, YMAX = WIDTH - BODY, HEIGHT - BODY
OUTPUT = struct.Struct("<4i")


def legal(board, x, y):
    if x < 0 or y < 0 or x + BODY > WIDTH or y + BODY > HEIGHT:
        return False
    for row in range(y // TILE, (y + BODY - 1) // TILE + 1):
        for col in range(x // TILE, (x + BODY - 1) // TILE + 1):
            if board[16 * row + col] == 1:
                return False
    return True


def walk(board, x, y, bits):
    dx = bool(bits & 2) - bool(bits & 1)
    dy = bool(bits & 8) - bool(bits & 4)
    for a, b in ((dx, 0), (0, dy)):
        if a or b:
            for _ in range(512):
                if not legal(board, x + a, y + b):
                    break
                x, y = x + a, y + b
    return x, y


def cases():
    empty = bytes(192)
    fixture = bytearray(empty)
    fixture[68] = fixture[85] = 1
    fixture[35], fixture[38] = 2, 3
    for keys in range(256):
        yield "spawns", fixture, (9216, 9216), (29696, 9216), keys
        yield "edge", empty, (0, 0), (XMAX, YMAX), keys
        yield "overlap", empty, (9216, 9216), (9216, 9216), keys
        yield "corner", fixture, (14080, 14080), (22528, 14080), keys

    # Probe both faces at contact, one unit short and either side of a full step.
    for cell in range(192):
        board = bytearray(empty)
        board[cell] = 1
        x, y = cell % 16 * TILE, cell // 16 * TILE
        for gap in (0, 1, 511, 512, 513):
            for px, py, direction in ((x - BODY - gap, y, 2), (x + TILE + gap, y, 1),
                                      (x, y - BODY - gap, 8), (x, y + TILE + gap, 4)):
                if legal(board, px, py):
                    yield "wall-face", board, (px, py), (px, py), direction * 17

    # Both bodies straddle a tile boundary on the axis orthogonal to travel.
    for offset in range(-BODY - 1, 2):
        a = (4 * TILE - BODY - 128, 4 * TILE + offset)
        b = (4 * TILE + offset, 4 * TILE - BODY - 128)
        yield "orthogonal", fixture, a, b, 0x82

    rng = random.Random(305)
    for _ in range(2048):
        board = bytearray(rng.choices([0, 1], weights=[3, 1], k=192))
        board[35], board[38] = 2, 3
        points = []
        while len(points) < 2:
            x, y = rng.randrange(XMAX + 1), rng.randrange(YMAX + 1)
            if legal(board, x, y):
                points.append((x, y))
        yield "multi-wall", board, *points, rng.randrange(256)


def check(binary: Path):
    expected = []
    requests = bytearray()
    counts = Counter()
    started = time.monotonic()
    for group, board, a, b, keys in cases():
        if not legal(board, *a) or not legal(board, *b):
            raise AssertionError(f"Illegal test input in {group}")
        requests.extend(b"\x01" + board + struct.pack("<4HB", *a, *b, keys))
        expected.append((*walk(board, *a, keys & 15), *walk(board, *b, keys >> 4)))
        counts[group] += 1
    requests.append(0)
    reference_seconds = time.monotonic() - started
    started = time.monotonic()
    proc = subprocess.run([binary], input=requests, capture_output=True, timeout=60, check=True)
    elapsed = time.monotonic() - started
    if proc.stderr or len(proc.stdout) != OUTPUT.size * len(expected):
        raise AssertionError(f"Unexpected stream length or diagnostics: {len(proc.stdout)}, {proc.stderr!r}")
    for i, (want, got) in enumerate(zip(expected, OUTPUT.iter_unpack(proc.stdout), strict=True)):
        if want != got:
            raise AssertionError(f"Case {i}: expected {want}, got {got}")
    return {"cases": dict(counts), "total": len(expected),
            "input_sha256": sha256(requests).hexdigest(), "output_sha256": sha256(proc.stdout).hexdigest(),
            "reference_and_setup_s": round(reference_seconds, 3),
            "adapter_wall_s": round(elapsed, 3)}
