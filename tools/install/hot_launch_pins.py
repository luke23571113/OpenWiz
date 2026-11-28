#!/usr/bin/env python3
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from hot_swap import SCHEMA


class LaunchPins:
    def __init__(self, source):
        self.source = source

    @property
    def record(self):
        return dict(schema=SCHEMA, record='launch-pins', resolution='at-start',
                    components=[dict(kind=c['kind'], id=c['id'], version=c['version']) for c in self.source])

    def path(self, kind, id):
        for c in self.source:
            if (c['kind'], c['id']) == (kind, id):
                return c['path']
        raise KeyError((kind, id))


def snapshot(components):
    return LaunchPins(components)
