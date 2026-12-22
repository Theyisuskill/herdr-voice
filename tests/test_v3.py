"""End-to-end Rust lifecycle in a private HOME. Never use the desktop or microphone."""
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time
import unittest

BINARY = Path(__file__).resolve().parents[1] / 'target/release/dictado-control'


@unittest.skipUnless(BINARY.is_file(), 'build the release binary first')
class Integration(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = root = Path(temp.name)
        self.bin = root / '.local/bin'
        self.bin.mkdir(parents=True)
        self.cfg = root / '.config'
        layout = self.cfg / 'herdr-app/layouts'
        layout.mkdir(parents=True)
        (layout / 'main.json').write_text('{"children":[{"id":"status"}]}')
        (self.cfg / 'voxtype').mkdir()
        (self.cfg / 'voxtype/config.toml').write_text('[whisper]\nlanguage="es"\n')
        self.env = dict(os.environ, HOME=str(root), XDG_CONFIG_HOME=str(self.cfg),
                        XDG_RUNTIME_DIR=str(root), HERDR_APP_HOME=str(layout.parent),
                        PATH=str(self.bin) + ':/usr/bin')
        self.stub('herdr-app', '''
case "$1" in
 status) echo '{"layout":"main","errors":[],"space":"s","tab":"t","focused_pane":"p"}';;
 ls) echo '{"spaces":[{"id":"s","machine":"remote","tabs":[{"id":"t","terminals":[{"pane":"p","terminal":"t1"}]}]}]}';;
 check) test ! -f "$HOME/fail";;
esac''')
        self.stub('voxtype', '''
case "$1 $2" in
 "status ") cat "$HOME/state" 2>/dev/null || echo idle;;
 "record start") echo "${3#--file=}" > "$HOME/file"; echo recording > "$HOME/state";;
 "record stop") echo 'prueba de odoo' > "$(cat "$HOME/file")"; echo idle > "$HOME/state";;
 "record cancel") echo idle > "$HOME/state";;
esac''')
        self.stub('systemctl', '''
case "$2" in
 enable) dictado-control daemon </dev/null >/dev/null 2>&1 & echo $! > "$HOME/pid";;
 stop|disable) if test -f "$HOME/pid"; then kill "$(cat "$HOME/pid")" 2>/dev/null || true; rm "$HOME/pid"; fi;;
esac''')
        self.stub('wl-copy', 'cat > "$HOME/copy"')
        self.stub('notify-send', 'exit 0')
        self.stub('hc', 'touch "$HOME/unsafe"; exit 1')
        self.stub('curl', '''
cat > /dev/null
case "$*" in
 *api/show) echo '{"model_info":{}}';;
 *) echo '{"response":"sugerencia"}';;
esac''')
        self.addCleanup(self.stop)
        self.cmd('install')

    def stop(self):
        pid = self.root / 'pid'
        if pid.exists():
            try:
                os.kill(int(pid.read_text()), signal.SIGTERM)
            except ProcessLookupError:
                pass

    def stub(self, name, code):
        path = self.bin / name
        path.write_text('#!/bin/sh\n' + code)
        path.chmod(0o700)

    def cmd(self, *args, check=True):
        return subprocess.run([BINARY, *args], env=self.env, capture_output=True,
                              timeout=20, check=check, text=True)

    def wait(self, phase):
        for _ in range(150):
            data = json.loads(self.cmd('status').stdout)
            if data['state'] == phase:
                return data
            time.sleep(.05)
        self.fail(data['message'])

    def test_delivery_and_cancel(self):
        self.cmd('start')
        self.cmd('stop')
        self.wait('idle')
        self.assertEqual((self.root / 'copy').read_text(), 'prueba de Odoo')
        self.assertFalse((self.root / 'unsafe').exists())
        self.cmd('start')
        self.wait('recording')
        self.cmd('cancel')
        self.assertEqual(self.wait('idle')['count'], 1)
        self.cmd('copy-raw')
        self.assertEqual((self.root / 'copy').read_text(), 'prueba de odoo')
        self.cmd('settings', '--options', '{"ollama":"local","profile":"Odoo","bind":true}')
        self.assertEqual(self.wait('idle')['spaces']['s'], 'Odoo')
        entry = json.loads(self.cmd('history').stdout)['items'][0]
        preview = self.cmd('preview-rule', entry['id'], '{"from":"prueba","to":"Test"}')
        self.assertEqual(json.loads(preview.stdout)['preview_text'], 'Test de Odoo')
        self.cmd('suggest', entry['id'])
        self.assertEqual((self.root / 'copy').read_text(), 'prueba de odoo')
        self.cmd('accept', entry['id'])
        self.assertEqual((self.root / 'copy').read_text(), 'sugerencia')

    def test_lifecycle(self):
        self.cmd('upgrade')
        self.cmd('rollback')
        self.cmd('check')
        self.cmd('uninstall')
        self.assertFalse((self.bin / 'dictado-control').exists())
        self.assertTrue((self.cfg / 'herdr-voice/preferences.json').exists())

    def test_bad_mod_rolls_back(self):
        (self.root / 'fail').touch()
        before = (self.cfg / 'herdr-voice/installation.json').read_bytes()
        self.assertNotEqual(self.cmd('upgrade', check=False).returncode, 0)
        self.assertEqual(before, (self.cfg / 'herdr-voice/installation.json').read_bytes())
        self.wait('idle')

    def test_conflicting_file(self):
        path = self.bin / 'dictado-alternar'
        path.write_text('custom')
        self.assertNotEqual(self.cmd('upgrade', check=False).returncode, 0)
        self.assertEqual(path.read_text(), 'custom')

