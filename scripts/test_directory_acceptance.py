import unittest
import directory_acceptance as accept

class DirectoryEvidenceTests(unittest.TestCase):
    def space(self):
        fields='free_blocks=9999 free_inodes=88 visible=29 logical=100 unlinked=0 opens=0 fds=0 frames=10 heap=2048 tasks=1 cwd=0'
        lines=['USER directoryspace baseline round=0 '+fields]
        for i in range(1,101):
            n=[1,29*512,157*512,1048576][(i-1)%4];data=(n+511)//512;blocks=data+int(data>28)+(1+(data-156+127)//128 if data>156 else 0)
            lines += [f'USER directoryspace occupied round={i} directory=42 inode=43 cwd=42 bytes={n} free_blocks={9999-blocks-1} free_inodes=86 visible=29 logical={100+n} unlinked=0 opens=1 fds=1',f'USER directoryspace round round={i} '+fields]
        for i in range(3):
            lines += [f'USER directoryspace rollback-before round={i} '+fields,f'USER directoryspace rollback-after round={i} '+fields,f'USER directoryspace rollback point={i} attempts={i+1} fired=1 active=0 result=-28 absent=-2',f'USER directoryspace retry point={i} result=0 restored=1']
        lines += ['USER directoryspace capacity names=64 directories=32 result=-28 free_inodes=56 baseline_inodes=88','USER directoryspace capacity-retry result=0 restored=1','USER directoryspace quota stage=held logical=25165824 quota=25165824 result=-28 unlinked=1','USER directoryspace quota stage=released logical=24117249 quota=25165824 result=1 unlinked=0','USER directoryspace final round=100 '+fields,'USER directoryspace complete rounds=100']
        lines += ['[task] directoryspace exit=0','[resource] all user frames reclaimed','RESULT T40 complete']
        return '\n'.join(lines)
    def paths(self):
        lines=[]
        def event(stage,pid,inode,cwd,users,result):lines.append(f'USER directory event stage={stage} pid={pid} inode={inode} cwd={cwd} users={users} result={result}')
        for stage,result in [('missing/../file',-2),('file/../file',-20),('file/child',-20),('file/',-20)]:event(stage,1,40,40,1,result)
        lines.append('USER directory enumeration names=sub,file kinds=2,1 sizes=0,7 internal=0 tail=unchanged page=1 end=0 malformed=-22 pointer=-14')
        for path in ['/', '///', '/.', '/..']:
            lines.append(f'USER directory root-unlink path={path} result=-21 rmdir=-16 inode=0 cwd_before=40 cwd_after=40 blocks_before=99 blocks_after=99 inodes_before=88 inodes_after=88 logical_before=7 logical_after=7')
        event('busy-self',1,41,41,1,-16);event('released-self',1,41,40,0,0);event('paths-complete',1,0,0,1,0)
        lines.append('USER directory boundaries depth=8 ninth=-36 path=255 component=27 crosspage=0 truncated=-14 partial=-2 enumcross=1 enumfault=-14 enumtail=unchanged enumoutcross=1 cwdoutcross=1')
        for child,(kind,status) in enumerate([('normal',71),('failed',72),('exec',73),('fault',-11)],10):
            lines.append(f'USER directory process stage={kind} parent=1 child={child} inode=42 status={status}')
            event('parent-before-wait',1,42,42,2,0);lines.append(f'[wait] parked parent=1 child={child}');event('inherited',child,42,42,2,0);event('child-chdir',child,43,43,1,0)
            if kind=='failed':event('exec-failed',child,43,43,1,-2)
            if kind=='exec':event('exec-child',child,43,43,1,73)
            if kind=='fault':lines.append('[fault] directorycheck cause=13 pc=0x123 address=0x0')
            program='directory_exec' if kind=='exec' else 'directorycheck';lines.append(f'[task] {program} exit={status}');lines.append(f'[wait] resumed parent=1 result={child}');event('parent-after-wait',1,42,42,1,status);event('process-released',1,42,0,0,0)
        lines+=['USER directory objects old=55 new=56 held_logical=108 baseline_logical=100 held_unlinked=1 other=other replacement=new rmdir_held=0 lastclose=0','USER directory cross-start parent=1 child=25 inode=55 directory=42 busy=-16 logical=103','[wait] parked parent=1 child=25','USER directory cross-child pid=25 inode=55 cwd=43 removed_dir=42 byte=98 write=-9 logical_before=103 logical_after=100 reclaimed_delta=1 status=76','[task] directorycheck exit=76','[wait] resumed parent=1 result=25','USER directory cross-done parent=1 child=25 inode=55 directory=42 status=76 restored=1','USER directory orphan-start supervisor=1 middle=30 inode=45','[wait] parked parent=1 child=30','USER directory orphan-middle pid=30 child=31 inode=45','[task] directorycheck exit=74','[wait] resumed parent=1 result=30','USER directory orphan-child pid=31 parent=0 inode=45 cwd=45','[task] directorycheck exit=75','USER directory orphan-done supervisor=1 middle=30 inode=45 users=0 result=0','USER directory fork-failure pid=1 inode=46 cwd=46 users=1 result=-12 frames_before=10 frames_after=10 heap_before=2048 heap_after=2048','USER directory complete groups=ABC']
        lines += ['[task] directorycheck exit=0','[resource] all user frames reclaimed','RESULT T39 complete']
        return '\n'.join(lines)
    def test_path_cwd_process_identity_negatives(self):
        text=self.paths();accept.verify('T39',text,{})
        variants=[text.replace('enumoutcross=1','enumoutcross=0'),text.replace('cwdoutcross=1','cwdoutcross=0'),'RESULT T39 complete\n'+text.replace('RESULT T39 complete',''),text.replace('kinds=2,1','kinds=1,1'),text.replace('names=sub,file','names=sub'),text.replace('enumtail=unchanged enumoutcross=1 cwdoutcross=1','enumtail=modified'),text.replace('USER directory process stage=normal parent=1 child=10 inode=42 status=71\n','',1)+'\nUSER directory process stage=normal parent=1 child=10 inode=42 status=71',text.replace('stage=file/../file pid=1 inode=40 cwd=40 users=1 result=-20','stage=file/../file pid=1 inode=40 cwd=40 users=1 result=0'),text.replace('stage=parent-after-wait pid=1 inode=42 cwd=42','stage=parent-after-wait pid=1 inode=42 cwd=43',1),text.replace('stage=exec-child pid=12 inode=43 cwd=43','stage=exec-child pid=12 inode=0 cwd=0'),text.replace('stage=busy-self pid=1 inode=41 cwd=41 users=1 result=-16','stage=busy-self pid=1 inode=41 cwd=41 users=1 result=0'),text.replace('[wait] resumed parent=1 result=10','[wait] resumed parent=1 result=99'),text.replace('parent=0 inode=45 cwd=45','parent=0 inode=45 cwd=0'),text.replace('frames_after=10','frames_after=11')]
        for bad in variants:
            with self.assertRaises(AssertionError):accept.verify('T39',bad,{})
    def test_root_unlink_errno_identity_resources_and_stage(self):
        text=self.paths();accept.verify('T39',text,{})
        records=[line for line in text.splitlines() if line.startswith('USER directory root-unlink ')]
        first=records[0]+'\n'
        variants=[
            text.replace('path=/ result=-21','path=/ result=-16'),
            text.replace('path=/ result=-21','path=/ result=-210'),
            text.replace('rmdir=-16 inode=0','rmdir=-21 inode=0',1),
            text.replace('rmdir=-16 inode=0','rmdir=-16 inode=1',1),
            text.replace('cwd_before=40 cwd_after=40','cwd_before=40 cwd_after=41',1),
            text.replace('cwd_before=40 cwd_after=40','cwd_before=41 cwd_after=41',1),
            text.replace('blocks_before=99 blocks_after=99','blocks_before=99 blocks_after=98',1),
            text.replace('inodes_before=88 inodes_after=88','inodes_before=88 inodes_after=87',1),
            text.replace('logical_before=7 logical_after=7','logical_before=7 logical_after=8',1),
            text.replace(first,''), text.replace(first,first+first),
            first+text.replace(first,''),
            text.replace(records[0],records[1],1),
        ]
        for i,bad in enumerate(variants):
            with self.subTest(i=i),self.assertRaises(AssertionError):accept.verify('T39',bad,{})

    def test_exact_resource_full_quota_failure_and_retry(self):
        text=self.space();accept.verify('T40',text,{})
        with self.assertRaises(AssertionError):accept.verify('T40',text+'\n[fault] directoryspace cause=13 pc=0x1 address=0x0',{})
        with self.assertRaises(AssertionError):accept.verify('T40',text.replace('USER directoryspace occupied round=1 directory=42 inode=43 cwd=42 bytes=1 free_blocks=9997 free_inodes=86 visible=29 logical=101 unlinked=0 opens=1 fds=1\n',''),{})
        with self.assertRaises(AssertionError):accept.verify('T40','RESULT T40 complete\n'+text.replace('RESULT T40 complete',''),{})
        for old,new in [('bytes=1 free_blocks=9997','bytes=2 free_blocks=9997'),('round=1 directory=42','round=2 directory=42'),('inode=43 cwd=42','inode=42 cwd=42'),('bytes=1 free_blocks=9997','bytes=1 free_blocks=9999'),('rollback-after round=0 free_blocks=99','rollback-after round=0 free_blocks=98'),('round=100','round=99'),('frames=10','frames=11'),('free_inodes=88','free_inodes=87'),('free_blocks=99','free_blocks=98'),('fired=1','fired=0'),('absent=-2','absent=0'),('logical=25165824 quota','logical=25165823 quota'),('unlinked=1','unlinked=0'),('result=1 unlinked=0','result=-28 unlinked=0')]:
            with self.subTest(old=old),self.assertRaises(AssertionError):accept.verify('T40',text.replace(old,new,1),{})
    def test_reboot_requires_same_parent_inode_and_space(self):
        fields='parent=42 child=43 free_blocks=99 free_inodes=88 visible=29 logical=123 content=persistent-content gone=-2'
        a='USER directorypersist stage=write '+fields;b='USER directorypersist stage=read '+fields
        accept.verify_restart(a,b)
        for old,new in [('parent=42','parent=0'),('child=43','child=44'),('free_blocks=99','free_blocks=100'),('gone=-2','gone=0'),('persistent-content','corrupted')]:
            with self.subTest(old=old),self.assertRaises(AssertionError):accept.verify_restart(a,b.replace(old,new))
    def test_marker_only_does_not_prove_paths_or_cwd(self):
        for case in ['T39','T40','T41']:
            with self.subTest(case=case),self.assertRaises(AssertionError):accept.verify(case,'RESULT '+case+' complete\n',{})

if __name__=='__main__':unittest.main()
