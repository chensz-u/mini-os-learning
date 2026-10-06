import unittest
import test_directory_shell as shell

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

if __name__=='__main__':unittest.main()
