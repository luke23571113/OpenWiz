#!/usr/bin/env python3
import io
import json
import os
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import hot_components
import install

SCHEMA = 'openwiz.hot-update.v1'
MARK = b'openwiz.skill-copy.v1\n' + b'1' * 40 + b'\n'
PAYLOADS = {
    'skills': lambda v: {'SKILL.md': (0o600, f'grill {v}\n'), 'scripts/run.sh': (0o700, f'echo {v}\n')},
    'driver': lambda v: {'driver': (0o700, f'#!/bin/sh\necho {v}\n'), 'schema.json': (0o600, '{}\n'),
                         'README.md': (0o600, f'acme {v}\n')},
    'market-item': lambda v: {'listing.json': (0o600, json.dumps({'id': 'demo', 'version': v}) + '\n')},
}
IDS = {'skills': 'grill', 'driver': 'acme', 'market-item': 'demo'}


class HotComponents(unittest.TestCase):
    def setUp(self):
        top = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__('shutil').rmtree(top))
        self.root, self.home = top / 'root', top / 'home'
        for folder in (self.root, self.root / 'state', self.home / '.claude', self.home / '.codex'):
            folder.mkdir(mode=0o700, parents=True)
            folder.chmod(0o700)
        install.write(self.root / 'install.lock', b'')
        self.settings = self.root / 'state/settings.json'
        install.write(self.settings, b'{"updates": "ask"}\n')
        self.places = {
            'skills': [self.home / '.claude/skills/grill', self.home / '.codex/skills/grill',
                       self.root / 'skills/grill'],
            'driver': [self.root / 'drivers/acme'], 'market-item': [self.root / 'market/demo']}
        self.config = {self.root / 'drivers/acme/approval.json': b'{"version": "0.1.0"}\n',
                       self.root / 'drivers/acme/approval-source': b'verified\n'}
        self.config.update({place / '.openwiz-skill': MARK for place in self.places['skills']})
        for kind, places in self.places.items():
            for place in places:
                self.lay(place, PAYLOADS[kind]('0.1.0'))
        for path, data in self.config.items():
            install.write(path, data)

    def lay(self, place, files):
        for rel, (mode, text) in files.items():
            (place / rel).parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            install.write(place / rel, text.encode(), mode)

    def payload(self, kind, version, digest=None):
        stream = io.BytesIO()
        with tarfile.open(fileobj=stream, mode='w:gz', format=tarfile.USTAR_FORMAT) as bundle:
            for rel, (mode, text) in sorted(PAYLOADS[kind](version).items()):
                info = tarfile.TarInfo(rel)
                info.size, info.mode = len(text.encode()), mode
                bundle.addfile(info, io.BytesIO(text.encode()))
        folder = Path(tempfile.mkdtemp(dir=self.root.parent))
        archive, manifest = folder / 'payload.tar.gz', folder / 'component.json'
        archive.write_bytes(stream.getvalue())
        manifest.write_text(json.dumps(dict(schema=SCHEMA, record='component-manifest', kind=kind, id=IDS[kind],
                                            version=version,
                                            sha256=digest or install.sha(stream.getvalue()))))
        return dict(manifest=manifest, archive=archive)

    def run_action(self, action, kind, version=None, **payload):
        if version:
            payload = self.payload(kind, version, **payload)
        return hot_components.run(action, kind, IDS[kind], self.root, home=self.home, **payload)

    def row(self, kind):
        record = json.loads((self.root / 'state/installed-set.json').read_text())
        return next(r for r in record['components'] if (r['kind'], r['id']) == (kind, IDS[kind]))

    def snapshot(self):
        return {path: path.read_bytes() for path in sorted(self.root.rglob('*')) + sorted(self.home.rglob('*'))
                if path.is_file()}

    def assert_on(self, kind, version):
        for place in self.places[kind]:
            for rel, (mode, text) in PAYLOADS[kind](version).items():
                self.assertEqual((place / rel).read_text(), text, place / rel)
                self.assertEqual((place / rel).stat().st_mode & 0o777, mode, place / rel)

    def test_each_kind_swaps_with_one_rename_per_copy_and_records_last_good(self):
        for kind, places in self.places.items():
            with self.subTest(kind=kind):
                self.assertEqual(self.run_action('adopt', kind, '0.1.0').get('outcome'), 'adopted')
                renames = []
                real_rename = os.rename
                with patch.object(hot_components, 'exchange', wraps=hot_components.exchange) as exchange, \
                        patch('os.rename', side_effect=lambda a, b: renames.append(Path(b)) or real_rename(a, b)):
                    result = self.run_action('swap', kind, '0.1.1')
                self.assertEqual(result.get('outcome'), 'swapped')
                self.assertEqual(sorted(result['switched']), sorted(map(str, places)))
                self.assertEqual(sorted(Path(call.args[1]) for call in exchange.call_args_list), sorted(places))
                self.assertFalse(set(renames) & set(places))
                self.assert_on(kind, '0.1.1')
                self.assertEqual(self.row(kind), dict(kind=kind, id=IDS[kind], current='0.1.1',
                                                      last_good='0.1.0', history=[]))
                for version in ('0.1.0', '0.1.1'):
                    self.assertTrue(hot_components.store(self.root / 'state', kind, IDS[kind], version).is_dir())
                self.assertEqual(sorted(p.name for p in places[0].parent.iterdir()), [IDS[kind]])

    def test_a_component_changed_by_hand_is_skipped_and_reported(self):
        for kind, edit in (('skills', lambda: (self.places['skills'][1] / 'SKILL.md').write_text('mine\n')),
                           ('driver', lambda: (self.root / 'drivers/acme/README.md').unlink()),
                           ('market-item', lambda: (self.root / 'market/demo/listing.json').chmod(0o700))):
            with self.subTest(kind=kind):
                self.run_action('adopt', kind, '0.1.0')
                edit()
                before = self.snapshot()
                result = self.run_action('swap', kind, '0.1.1')
                self.assertEqual(result.get('outcome'), 'skipped')
                self.assertTrue(result['skipped'] and all('changed by hand' in s['reason'] for s in result['skipped']))
                self.assertEqual(self.snapshot(), before)
                self.assertEqual(self.row(kind)['current'], '0.1.0')

    def test_settings_and_driver_configuration_stay_byte_for_byte(self):
        settings = self.settings.read_bytes()
        for kind in self.places:
            self.run_action('adopt', kind, '0.1.0')
            self.run_action('swap', kind, '0.1.1')
        self.assertEqual(self.settings.read_bytes(), settings)
        for path, data in self.config.items():
            self.assertEqual(path.read_bytes(), data, path)

    def test_a_bad_checksum_changes_nothing(self):
        self.run_action('adopt', 'driver', '0.1.0')
        before = self.snapshot()
        with self.assertRaises(install.Refused):
            self.run_action('swap', 'driver', '0.1.1', digest='0' * 64)
        self.assertEqual(self.snapshot(), before)

    def test_back_restores_last_good_and_an_unconfirmed_version_blocks_the_next_swap(self):
        self.run_action('adopt', 'skills', '0.1.0')
        self.run_action('swap', 'skills', '0.1.1')
        with self.assertRaisesRegex(install.Refused, 'health confirmation'):
            self.run_action('swap', 'skills', '0.1.2')
        self.assertEqual(self.run_action('back', 'skills').get('outcome'), 'swapped')
        self.assert_on('skills', '0.1.0')
        self.assertEqual((self.row('skills')['current'], self.row('skills')['last_good']), ('0.1.0', '0.1.0'))
        for path, data in self.config.items():
            self.assertEqual(path.read_bytes(), data, path)

    def test_a_folder_in_the_way_or_a_link_inside_is_refused(self):
        self.run_action('adopt', 'driver', '0.1.0')
        (self.root / 'drivers/.openwiz-stage-acme').mkdir(mode=0o700)
        with self.assertRaisesRegex(install.Refused, 'in the way'):
            self.run_action('swap', 'driver', '0.1.1')
        (self.root / 'drivers/.openwiz-stage-acme').rmdir()
        (self.root / 'drivers/acme/notes').symlink_to(self.settings)
        before = self.snapshot()
        with self.assertRaisesRegex(install.Refused, 'holds a link'):
            self.run_action('swap', 'driver', '0.1.1')
        self.assertEqual(self.snapshot(), before)

    def test_an_unrecorded_component_or_a_clashing_file_is_refused(self):
        before = self.snapshot()
        with self.assertRaisesRegex(install.Refused, 'not recorded'):
            self.run_action('swap', 'market-item', '0.1.1')
        install.write(self.root / 'market/demo/README.md', b'mine\n')
        self.run_action('adopt', 'market-item', '0.1.0')
        item = PAYLOADS['market-item']
        with patch.dict(PAYLOADS, {'market-item': lambda v: dict(item(v), **{'README.md': (0o600, 'shipped\n')})}):
            with self.assertRaisesRegex(install.Refused, 'your own file'):
                self.run_action('swap', 'market-item', '0.1.1')
        self.assertEqual((self.root / 'market/demo/README.md').read_bytes(), b'mine\n')
        self.assertEqual({p: d for p, d in self.snapshot().items() if 'state' not in p.parts and 'README' not in p.name},
                         {p: d for p, d in before.items() if 'state' not in p.parts and 'README' not in p.name})


if __name__ == '__main__':
    unittest.main()
