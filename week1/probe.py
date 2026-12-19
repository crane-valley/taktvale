"""Run the exact binaries whose verdicts were archived."""
import os
from pathlib import Path
import selectors
import subprocess


def check_pipe(binary: Path) -> None:
    with subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          bufsize=0) as child, selectors.DefaultSelector() as poll:
        poll.register(child.stdout, selectors.EVENT_READ)
        try:
            for value in range(256):
                request = bytes([value])
                if child.stdin.write(request) != 1:
                    raise RuntimeError("Short one-byte request")
                if not poll.select(timeout=5):
                    raise TimeoutError(f"No reply with input open for byte {value}")
                if child.stdout.read(1) != request:
                    raise RuntimeError(f"Wrong reply for byte {value}")
            child.stdin.close()
            if child.wait(timeout=5) != 0 or child.stdout.read(1):
                raise RuntimeError("Unexpected exit or trailing output")
        finally:
            if child.poll() is None:
                child.kill()
    print("echo: 256 in-order byte replies before EOF, clean EOF")


def check(binaries: Path) -> None:
    frame = bytes(range(256)) * 33 + b"\0\xff"
    for name in ("cat", "echo"):
        binary = binaries / name
        for data in (b"", frame):
            result = subprocess.run([binary], input=data, capture_output=True,
                                    timeout=10, check=True)
            if result.stdout != data or result.stderr:
                raise RuntimeError(f"{name}: stream mismatch")
        print(f"{name}: empty input and {len(frame)} bytes match")
    subprocess.run([binaries / "motion"], timeout=5, check=True)
    print("motion: all signed boundary and input witnesses passed")
    echo = binaries / "echo"
    check_pipe(echo)
    with open(os.devnull, "wb") as unreadable, open(os.devnull, "rb") as unwritable:
        bad_read = subprocess.run([echo], stdin=unreadable, capture_output=True, timeout=5)
        bad_write = subprocess.run([echo], input=b"x", stdout=unwritable, timeout=5)
    if bad_read.returncode != 1 or bad_read.stdout or bad_write.returncode != 1:
        raise RuntimeError("Expected status 1 on both I/O errors")
    print("echo: read and write errors return status 1")
