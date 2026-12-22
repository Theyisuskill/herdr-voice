"""Opt-in end-to-end Linux check. Uses only synthetic speech and a private ALSA config."""
import json
import os
from pathlib import Path
import subprocess
import threading
import time
import unittest

from test_v3 import Integration


class VirtualVoice(Integration):
    def stub(self, name, code):
        if name == 'systemctl':
            root = self.root
            models = Path.home() / '.local/share/voxtype/models'
            local = root / '.local/share/voxtype'
            local.mkdir(parents=True)
            (local / 'models').symlink_to(models)
            fifo = root / 'audio'
            os.mkfifo(fifo)
            alsa = root / 'alsa'
            alsa.write_text('pcm.default { type file slave.pcm { type null } '
                            f'file "/dev/null" infile "{fifo}" format "raw" }}')
            self.env['ALSA_CONFIG_PATH'] = str(alsa)
            wav = subprocess.check_output([
                'espeak-ng', '-v', 'es-la', '-s', '145', '--stdout',
                'Buenos días. Revisa la factura de ventas y calcula los impuestos del mes.'])
            pcm = subprocess.check_output([
                'ffmpeg', '-loglevel', 'error', '-i', 'pipe:0', '-ar', '16000',
                '-ac', '1', '-f', 's16le', 'pipe:1'], input=wav)

            def feed():
                while fifo.exists():
                    try:
                        with fifo.open('wb', buffering=0) as out:
                            while True:
                                for i in range(0, len(pcm), 3200):
                                    out.write(pcm[i:i+3200].ljust(3200, b'\0'))
                                    time.sleep(.1)
                    except BrokenPipeError:
                        continue
                    except FileNotFoundError:
                        return
            threading.Thread(target=feed, daemon=True).start()
        super().stub(name, code)

    def test_native(self):
        self.cmd('settings', '--options', '{"engine_choice":"native","gpu":true}')
        self.assertEqual(self.wait('idle')['engine_choice'], 'native')
        self.cmd('start')
        self.wait('recording')
        time.sleep(2)
        self.cmd('pause')
        before = self.wait('paused')['elapsed']
        time.sleep(1.2)
        self.assertEqual(self.wait('paused')['elapsed'], before)
        self.cmd('resume')
        for _ in range(80):
            time.sleep(.5)
            status = json.loads(self.cmd('panel').stdout)
            if status['partial']:
                break
        self.assertTrue(status['partial'])
        self.assertNotIn('partial', json.loads(self.cmd('status').stdout))
        self.cmd('stop')
        for _ in range(180):
            time.sleep(.5)
            if json.loads(self.cmd('status').stdout)['state'] == 'idle':
                break
        self.assertIn('factura', (self.root / 'copy').read_text().lower())
        self.assertEqual(self.wait('idle')['count'], 1)
        self.cmd('start')
        self.wait('recording')
        self.cmd('cancel')
        self.assertEqual(self.wait('idle')['count'], 1)


if __name__ == '__main__':
    suite = unittest.TestSuite([VirtualVoice('test_native')])
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
