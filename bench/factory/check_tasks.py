import argparse
import hashlib
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def set_hash(task_set):
    canonical = json.dumps(task_set, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(canonical.encode("utf-8")).hexdigest()


def main(argv):
    parser = argparse.ArgumentParser(description="Check the factory bench task set and print its hash.")
    parser.add_argument("tasks", nargs="?", default=str(HERE / "tasks.v1.json"), help="the task set file")
    args = parser.parse_args(argv)
    task_set = json.loads(Path(args.tasks).read_text(encoding="utf-8"))
    print(f"check-tasks: ok, {len(task_set['tasks'])} tasks, hash {set_hash(task_set)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
