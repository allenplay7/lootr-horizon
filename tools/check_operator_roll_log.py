"""Check complete host logs from the disposable operator/roll integration fixture."""

import argparse
from pathlib import Path


PREFIX = "Lootr structure probe "
ARMED = PREFIX + "armed chunk=0 0 new="
PENDING = PREFIX + "chunk new=true pending=true pos=9 27 9"
VANILLA = PREFIX + "roll pos=9 27 9 vanilla=true opener=false single_count=1"


def verify_log(text: str, fresh: bool) -> None:
    """Require a live listener before accepting the absence of extra events."""
    lines = text.splitlines()
    expected_arm = ARMED + ("true" if fresh else "false")
    if expected_arm not in lines:
        raise ValueError("No observer arming marker for this fixture phase")
    pending_rows = [line for line in lines if line.startswith(PREFIX + "chunk new=true")]
    if pending_rows != ([PENDING] if fresh else []):
        raise ValueError(f"Unexpected generated pending chest observations: {pending_rows!r}")
    rolls = [line for line in lines if line.startswith(PREFIX + "roll ")]
    if rolls != ([VANILLA] if fresh else []):
        raise ValueError(f"Unexpected loot rolls: {rolls!r}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("first_host", type=Path)
    parser.add_argument("prepared_restart", type=Path)
    parser.add_argument("claimed_restart", type=Path)
    args = parser.parse_args()
    files = [args.first_host, args.prepared_restart, args.claimed_restart]
    if len({file.resolve() for file in files}) != 3:
        parser.error("provide a separate log for each process")
    for index, file in enumerate(files):
        try:
            verify_log(file.read_text(encoding="utf-8", errors="replace"), fresh=index == 0)
        except (OSError, ValueError) as exc:
            parser.error(f"{file}: {exc}")
    print("PASS: validated observer in each process, one genuine vanilla fill, no other fills")


if __name__ == "__main__":
    main()
