"""Create a one-byte pipe probe from the pinned stream-copy contract and proof."""
from pathlib import Path
import shutil


def specialize(rattle: Path, target: Path) -> None:
    template = rattle / "tests/programs/cat"
    for folder in ("src", "specs", "proofs"):
        (target / folder).mkdir(exist_ok=True)
        for file in sorted((template / folder).iterdir()):
            if file.suffix not in {".rt", ".antt"}:
                raise ValueError(f"Unexpected template input: {file}")
            text = file.read_text()
            prefix = "//" if file.suffix == ".rt" else "--"
            note = f"{prefix} Adapted for a one-byte echo buffer and the echo crate.\n"
            text = text.replace("Rattle.cat.", "Rattle.echo.").replace("4096", "1")
            # Rattle lowers a one-element array to a literal list.
            text = text.replace("length-replicate 1 0", "refl")
            (target / folder / file.name).write_text(note + text)
    for name in ("LICENSE", "NOTICE"):
        shutil.copyfile(rattle / name, target / name)
