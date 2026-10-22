"""Small independent transcripts; run the production verifier with and without -O."""
import pathlib
import subprocess
import sys
import unittest
import test_directory_shell as shell

ROOT = pathlib.Path(__file__).resolve().parents[1]
RESTART = """mini-os> ls /saved
sub/ 0
[task] ls exit=0
[shell] stage=0 child=2 exit=0
mini-os> cd /saved/sub
mini-os> pwd
/saved/sub
[task] pwd exit=0
[shell] stage=0 child=3 exit=0
mini-os> cat ./data
persistent-content[task] cat exit=0
[shell] stage=0 child=4 exit=0
mini-os> cd ..
mini-os> pwd
/saved
[task] pwd exit=0
[shell] stage=0 child=5 exit=0
mini-os> ls .
sub/ 0
[task] ls exit=0
[shell] stage=0 child=6 exit=0
mini-os> cd
mini-os> shutdown
RESULT shell session-complete
"""
VERIFY = """import sys
sys.path.insert(0, 'scripts')
from test_directory_shell import verify
verify(sys.stdin.read(), 'read-after-restart')
"""


class DirectoryShellAcceptanceTests(unittest.TestCase):
    def run_python(self, code, text="", optimized=False):
        return subprocess.run(
            [sys.executable] + (["-O"] if optimized else []) + ["-c", code],
            input=text, text=True, capture_output=True, cwd=ROOT,
        )

    def test_valid_restart_in_both_modes(self):
        for optimized in [False, True]:
            with self.subTest(optimized=optimized):
                result = self.run_python(VERIFY, RESTART, optimized)
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_rejects_forged_or_missing_restart_evidence_in_both_modes(self):
        variants = {
            "wrong-cwd": RESTART.replace("\n/saved/sub\n", "\n/wrong/saved/sub\n"),
            "wrong-data": RESTART.replace("persistent-content[task]", "wrong-persistent-content[task]"),
            "wrong-directory": RESTART.replace("sub/ 0\n", "wrong-sub/ 0\n"),
            "task-code-prefix": RESTART.replace("[task] cat exit=0", "[task] cat exit=01"),
            "mixed-task-exits": RESTART.replace("[task] pwd exit=0", "[task] pwd exit=01\n[task] pwd exit=0", 1),
            "missing-data": RESTART.replace("persistent-content", ""),
            "nonzero-stage": RESTART.replace("child=4 exit=0", "child=4 exit=9"),
            "duplicate-pid": RESTART.replace("child=3 exit=0", "child=2 exit=0"),
            "exit-order": RESTART.replace(
                "[task] pwd exit=0\n[shell] stage=0 child=3 exit=0",
                "[shell] stage=0 child=3 exit=0\n[task] pwd exit=0"),
            "unexpected-prompt": RESTART + "mini-os> unexpected\n",
            "missing-shutdown": RESTART.replace("RESULT shell session-complete", "missing"),
            "duplicate-shutdown": RESTART + "RESULT shell session-complete\n",
            "kernel-panic": RESTART + "KERNEL PANIC: test\n",
        }
        for name, text in variants.items():
            self.assertNotEqual(text, RESTART)
            for optimized in [False, True]:
                with self.subTest(variant=name, optimized=optimized):
                    result = self.run_python(VERIFY, text, optimized)
                    self.assertNotEqual(result.returncode, 0, "accepted " + name)
                    self.assertIn("AssertionError", result.stderr)

    def test_manifest_guard_survives_optimization(self):
        code = """import json, pathlib, sys, tempfile
sys.path.insert(0, 'scripts')
import test_directory_shell as entry
with tempfile.TemporaryDirectory() as tmp:
    entry.ROOT = pathlib.Path(tmp)
    (entry.ROOT / 'build').mkdir()
    (entry.ROOT / 'build/fs-apps.manifest.json').write_text(json.dumps(['shell', 'directorycheck']))
    entry.build = lambda case: None
    def unexpected(*args, **kwargs):
        raise RuntimeError('invalid manifest reached disk creation')
    entry.subprocess.run = unexpected
    try:
        entry.main()
    except AssertionError:
        sys.exit(0)
    sys.exit(1)
"""
        for optimized in [False, True]:
            with self.subTest(optimized=optimized):
                result = self.run_python(code, optimized=optimized)
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_readonly_restart_hash_guard_survives_optimization(self):
        code = """import json, pathlib, sys, tempfile
sys.path.insert(0, 'scripts')
import test_directory_shell as entry
with tempfile.TemporaryDirectory() as tmp:
    entry.ROOT = pathlib.Path(tmp)
    (entry.ROOT / 'build').mkdir()
    (entry.ROOT / 'build/fs-apps.manifest.json').write_text(json.dumps(list(entry.NORMAL_FILE_PROGRAMS)))
    entry.build = lambda case: None
    entry.subprocess.run = lambda *args, **kwargs: None
    entry.runner.boot = lambda *args, **kwargs: ''
    entry.verify = lambda *args: None
    hashes = iter(['after-write', 'different-after-read'])
    entry.runner.sha256_file = lambda image: next(hashes)
    try:
        entry.main()
    except AssertionError:
        sys.exit(0)
    sys.exit(1)
"""
        for optimized in [False, True]:
            with self.subTest(optimized=optimized):
                result = self.run_python(code, optimized=optimized)
                self.assertEqual(result.returncode, 0, result.stderr)


class NormalDirectoryShellTests(unittest.TestCase):
    def fixture(self,phase):
        commands=shell.FIRST if phase=='write-and-shutdown' else shell.SECOND
        first={3:'hello',4:'/work\n',5:'note.txt 5\n',8:'world',10:'HELLO',11:'bytes=5 lines=0\n',12:'world',14:'/work/sub\n',16:'/work\n',17:'[shell] built-ins cannot run in pipelines or redirections\n',18:'cat: open failed=-2\n',19:'/work\n',20:'[shell] built-ins cannot run in pipelines or redirections\n',21:'[shell] usage: cd [PATH]\n',22:'/work\n',24:'[shell] exec failed=-21 (EISDIR)\n',36:'/saved/sub\n',38:'/saved\n'}
        second={0:'sub/ 0\n',2:'/saved/sub\n',3:'persistent-content',5:'/saved\n',6:'sub/ 0\n'}
        lines=[];pid=10
        for i,command in enumerate(commands):
            lines.append('mini-os> '+command);lines.append((first if phase=='write-and-shutdown' else second).get(i,''))
            if command.split()[0] in ['cd','shutdown']:continue
            programs=[part.strip().split()[0].lstrip('/') for part in command.split('|')]
            status=(1 if i==18 else 127 if i==24 else 0) if phase=='write-and-shutdown' else 0
            if phase=='write-and-shutdown' and i==24:programs=['shell']
            for stage,program in enumerate(programs):
                code=status if stage==0 else 0
                lines[-1]+=f'[task] {program} exit={code}\n[shell] stage={stage} child={pid} exit={code}\n';pid+=1
        lines.append('RESULT shell session-complete')
        return '\n'.join(lines)
    def test_exact_workload_and_mutation_negatives(self):
        for phase in ['write-and-shutdown','read-after-restart']:
            text=self.fixture(phase);shell.verify(text,phase)
            for old,new in [('[task] pwd exit=0','[task] pwd exit=1'),('/saved/sub\n','/saved\n'),('persistent-content','corrupted'),('[shell] stage=0 child=10 exit=0','[shell] stage=0 child=10 exit=1')]:
                if old not in text:continue
                with self.subTest(phase=phase,old=old),self.assertRaises(AssertionError):shell.verify(text.replace(old,new,1),phase)
        text=self.fixture('write-and-shutdown')
        for old,new in [('cat: open failed=-2','unexpected-created-content'),('[shell] built-ins cannot run in pipelines or redirections',''),('[shell] usage: cd [PATH]',''),('HELLO','hello'),('exec failed=-21','exec succeeded')]:
            with self.subTest(old=old),self.assertRaises(AssertionError):shell.verify(text.replace(old,new,1),'write-and-shutdown')



if __name__ == "__main__":
    unittest.main()
