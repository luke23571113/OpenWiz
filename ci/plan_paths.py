#!/usr/bin/env python3
import argparse
import json


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("event")
    parser.add_argument("branch")
    parser.add_argument("paths", nargs="*")
    parser.parse_args()
    print(json.dumps({
        "lint": True, "rust": True, "parts": [1, 2, 3, 4],
        "suites": ["driver-tests"], "cache_only": False,
    }))


if __name__ == "__main__":
    main()
