#!/usr/bin/env python3
import os


def exchange(staged, live):
    os.rename(staged, live)


def store(state, kind, ident, version):
    return state / 'components' / kind / ident / version


def run(action, kind, ident, root, **options):
    return {}
