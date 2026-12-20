"""Exercise short host transfers over Linux pipes with one outstanding exchange."""
import fcntl
import os
from pathlib import Path
import select
import subprocess
import time


def exchange(binary: Path, count=1000):
    page = os.sysconf("SC_PAGESIZE")
    durations = []
    partial_reads = partial_writes = 0
    with subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          bufsize=0) as child:
        try:
            tx, rx = child.stdin.fileno(), child.stdout.fileno()
            capacity = fcntl.fcntl(tx, fcntl.F_SETPIPE_SZ, page)
            os.set_blocking(tx, False)
            os.set_blocking(rx, False)
            body = bytes(range(256)) * (capacity // 256 + 1)
            for seq in range(count):
                # Wait for a one-byte reply before sending the rest. The host's
                # next nonblocking write exceeds the capacity of the input pipe.
                frame = bytes([seq % 256]) + seq.to_bytes(4, "little") + body
                sent = received = 0
                short_read = short_write = False
                start = time.monotonic()
                deadline = start + (5 if seq == 0 else 0.250)
                while received < len(frame):
                    left = deadline - time.monotonic()
                    if left <= 0:
                        raise TimeoutError(f"{binary.name} exchange {seq}: {sent} sent, {received} received")
                    limit = 1 if received == 0 else len(frame)
                    readable, writable, _ = select.select(
                        [rx], [tx] if sent < limit else [], [], left)
                    if writable:
                        requested = limit - sent
                        n = os.write(tx, frame[sent:limit])
                        if n <= 0:
                            raise IOError("Pipe write made no progress")
                        if n < requested:
                            short_write = True
                            partial_writes += 1
                        sent += n
                    if readable:
                        requested = len(frame) - received
                        data = os.read(rx, requested)
                        end = received + len(data)
                        if not data or end > sent or data != frame[received:end]:
                            raise IOError(f"{binary.name} exchange {seq}: invalid reply at {received}")
                        if len(data) < requested:
                            short_read = True
                            partial_reads += 1
                        received = end
                finish = time.monotonic()
                if finish > deadline:
                    raise TimeoutError(f"{binary.name} exchange {seq}: late reply")
                if not (short_read and short_write):
                    raise AssertionError(f"Exchange {seq} missed a short transfer")
                durations.append(round((finish - start) * 1000, 3))
            child.stdin.close()
            if child.wait(timeout=5) != 0 or os.read(rx, 1):
                raise IOError("Unexpected exit or trailing output")
        finally:
            if child.poll() is None:
                child.kill()
    return {"exchanges": count, "bytes_each": len(frame), "pipe_capacity": capacity,
            "short_host_reads": partial_reads, "short_host_writes": partial_writes,
            "first_ms": durations[0], "max_warm_ms": max(durations[1:])}
