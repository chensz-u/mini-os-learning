import unittest
from kernel_acceptance import verify

class ProtectionTests(unittest.TestCase):
    def log(self):
        flags=[0xcb,0xcb,0xc3,0xc7,0xc7,0xc7,0xc7,0xc7,0xc7]
        return '\n'.join([f'[kmap] range start={hex(0x80200000+i*4096)} end={hex(0x80201000+i*4096)} flags={hex(f)}' for i,f in enumerate(flags)]+[
            '[kmap] audit leaves=9 aliases=0 rwx=0 user=0 guard=unmapped',
            '[kmap] active satp=0x8000000000080300 resident_frames=9 transition=static stack=static',
            '[probe] before case=T24 cause=15 pc=0x80200200 target=0x80200200',
            '[kfault] cause=15 pc=0x80200200 address=0x80200200 privilege=1 mode=8 satp=0x8000000000080300 kernel=0x8000000000080300'])
    def test_valid(self):verify('T24',self.log())
    def test_crlf(self):verify('T24',self.log().replace('\n','\r\n'))
    def test_shell_shutdown(self):
        prefix=self.log().split('[probe] before')[0]
        text=prefix+'[shutdown] kernel=0x8000000000080300 resident=9 frames=22 active=1\n'
        verify('T11',text)
        for a,b in [('resident=9','resident=8'),('active=1','active=0'),('frames=22','frames=8'),('[shutdown] kernel=0x8000000000080300','[shutdown] kernel=0x0')]:
            with self.subTest(a=a),self.assertRaises(AssertionError):verify('T11',text.replace(a,b))
    def test_negative(self):
        for a,b in [('cause=15 pc=','cause=150 pc='),('address=0x80200200','address=0x80200208'),('privilege=1','privilege=0'),('mode=8','mode=0'),('flags=0xcb','flags=0xcf'),('[probe] before','[probe] omitted')]:
            with self.subTest(a=a),self.assertRaises(AssertionError):verify('T24',self.log().replace(a,b))
        with self.assertRaises(AssertionError):verify('T24',self.log()+'\n[probe] AFTER unprotected')
        with self.assertRaises(AssertionError):verify('T24',self.log()+'\n'+self.log().splitlines()[-1])
    def isolation(self):
        prefix=self.log().split('[probe] before')[0]
        targets=[0x80200000,0x80202000,0x80204000,0x80201000,0x80205000]
        events=[]
        for region,target in enumerate(targets,1):
            for op,cause in enumerate([13,15,12]):
                pc=0x10000+op*4 if op<2 else target
                events += [f'USER protection before region={region} op={op} cause={cause} pc={hex(pc)} target={hex(target)}',
                    '[ufault] privilege=0 mode=8 user=0x8000000000080400 kernel=0x8000000000080300',
                    f'[fault] vmprotect cause={cause} pc={hex(pc)} address={hex(target)}',
                    '[task] vmprotect exit=-11',f'USER protection restored region={region} op={op} exit=-11 frames=22 heap=90000']
        return prefix+'\n'.join(events)+ '\nUSER protection complete operations=15\n[resource] resident frames=9 user=0 temporary=0 satp=0x8000000000080300\n'
    def test_isolation_negative(self):
        text=self.isolation();verify('T28',text)
        for a,b in [('[fault] vmprotect cause=13','[fault] vmprotect cause=130'),('privilege=0','privilege=1'),('region=1 op=0 exit=-11 frames=22','region=1 op=0 exit=-11 frames=23'),('[task] vmprotect exit=-11','[task] vmprotect exit=0'),('USER protection before region=1 op=0','USER protection missing region=1 op=0')]:
            with self.subTest(a=a),self.assertRaises(AssertionError):verify('T28',text.replace(a,b,1))
if __name__=='__main__':unittest.main()
