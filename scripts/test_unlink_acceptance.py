"""Independent malformed-evidence regression tests."""
import unittest
from unlink_acceptance import verify
EVENTS = '''USER unlink event stage=basic inode=0 refs=0 descriptions=0 free_blocks=1000 free_inodes=90 visible=28 logical=5000 unlinked=0 opens=0 fds=0 reclaimed=3
USER unlink event stage=held inode=35 refs=2 descriptions=2 free_blocks=999 free_inodes=89 visible=28 logical=5006 unlinked=1 opens=2 fds=3 reclaimed=3
USER unlink event stage=replacement inode=36 refs=2 descriptions=2 free_blocks=998 free_inodes=88 visible=29 logical=5010 unlinked=1 opens=2 fds=3 reclaimed=3
USER unlink event stage=close-one inode=35 refs=1 descriptions=1 free_blocks=998 free_inodes=88 visible=29 logical=5010 unlinked=1 opens=1 fds=1 reclaimed=3
USER unlink event stage=last-close inode=35 refs=0 descriptions=0 free_blocks=999 free_inodes=89 visible=29 logical=5004 unlinked=0 opens=0 fds=0 reclaimed=4
'''
TAIL='''USER unlink event stage=normal-exit inode=35 refs=0 descriptions=0 free_blocks=1000 free_inodes=90 visible=28 logical=5000 unlinked=0 opens=0 fds=0 reclaimed=6
USER unlink event stage=fault-exit inode=35 refs=0 descriptions=0 free_blocks=1000 free_inodes=90 visible=28 logical=5000 unlinked=0 opens=0 fds=0 reclaimed=7
USER unlink event stage=exec-failed inode=35 refs=0 descriptions=0 free_blocks=1000 free_inodes=90 visible=28 logical=5000 unlinked=0 opens=0 fds=0 reclaimed=8
USER unlink event stage=exec-child inode=35 refs=1 descriptions=1 free_blocks=999 free_inodes=89 visible=28 logical=5006 unlinked=1 opens=1 fds=1 reclaimed=8
USER unlink event stage=exec-success inode=35 refs=0 descriptions=0 free_blocks=1000 free_inodes=90 visible=28 logical=5000 unlinked=0 opens=0 fds=0 reclaimed=9
USER unlink event stage=overwrite inode=36 refs=0 descriptions=0 free_blocks=1000 free_inodes=90 visible=28 logical=5000 unlinked=0 opens=0 fds=0 reclaimed=11
USER unlink event stage=orphan-held inode=35 refs=1 descriptions=1 free_blocks=999 free_inodes=89 visible=28 logical=5002 unlinked=1 opens=1 fds=1 reclaimed=11
USER unlink event stage=orphan inode=35 refs=0 descriptions=0 free_blocks=1000 free_inodes=90 visible=28 logical=5000 unlinked=0 opens=0 fds=0 reclaimed=12
USER unlink complete groups=ABC
'''
EVENTS=EVENTS.replace('USER unlink event stage=held ', 'USER unlink event stage=held-independent inode=35 refs=1 descriptions=2 free_blocks=999 free_inodes=89 visible=29 logical=5006 unlinked=0 opens=2 fds=2 reclaimed=3\nUSER unlink event stage=held ')
EVENTS=EVENTS.replace('USER unlink event stage=replacement ', 'USER unlink event stage=held-fork inode=35 refs=4 descriptions=2 free_blocks=998 free_inodes=88 visible=29 logical=5010 unlinked=1 opens=2 fds=6 reclaimed=3\nUSER unlink event stage=replacement ')
for stage,child,status,rec in [('normal-exit',12,62,5),('fault-exit',13,-11,6),('exec-failed',14,63,7),('exec-success',15,64,8)]:
 prefix=f'USER unlink process stage={stage} parent=1 child={child} inode=35 status={status}\nUSER unlink event stage=process-held inode=35 refs=2 descriptions=1 free_blocks=999 free_inodes=89 visible=28 logical=5006 unlinked=1 opens=1 fds=2 reclaimed={rec}\n[wait] parked parent=1 child={child}\n'
 if stage=='fault-exit':prefix+='[fault] unlinkcheck cause=13 pc=0x1234 address=0x0\n'
 program='unlink_exec' if stage=='exec-success' else 'unlinkcheck'
 suffix=f'[task] {program} exit={status}\n[wait] resumed parent=1 result={child}\n'
 anchor='USER unlink event stage='+('exec-child' if stage=='exec-success' else stage)+' '
 if stage=='exec-success':
  TAIL=TAIL.replace(anchor,prefix+anchor).replace('USER unlink event stage=exec-success ',suffix+'USER unlink event stage=exec-success ')
 else:TAIL=TAIL.replace(anchor,prefix+suffix+anchor)
EVENTS=EVENTS.replace('USER unlink event stage=replacement ','[task] unlinkcheck exit=61\nUSER unlink event stage=replacement ')
TAIL=TAIL.replace('USER unlink event stage=orphan-held ','[task] unlinkcheck exit=65\nUSER unlink event stage=orphan-held ').replace('USER unlink event stage=orphan ','[task] unlinkcheck exit=66\nUSER unlink event stage=orphan ')
COMMANDS=''
for i,stage in enumerate(['rm-multiple','rm-stdout','rm-stderr','df-stdout','df-readonly'],20):
 program='rm' if stage.startswith('rm') else 'df'
 COMMANDS+=f'USER unlink command stage={stage} parent=1 child={i} status=1\n'
 if stage=='rm-multiple':COMMANDS+='rm: removed uc-a\nrm: uc-missing: -2 (ENOENT)\nrm: removed uc-b\n'
 COMMANDS+=f'[task] {program} exit=1\nUSER unlink command-done stage={stage} child={i} status=1\n'
TAIL=TAIL.replace('USER unlink complete groups=ABC',COMMANDS+'USER unlink complete groups=ABC')
class EvidenceTests(unittest.TestCase):
 def test_valid_literal_lifecycle(self):verify('T36',EVENTS+TAIL,{})
 def test_rejects_early_free_missing_release_and_identity_confusion(self):
  for a,b in [('free_blocks=999 free_inodes=89 visible=28','free_blocks=1000 free_inodes=90 visible=28'),('stage=last-close inode=35','stage=last-close inode=36'),('stage=replacement inode=36','stage=replacement inode=35'),('stage=held inode=35 refs=2 descriptions=2','stage=held inode=35 refs=2 descriptions=1'),('logical=5006 unlinked=1','logical=5000 unlinked=1')]:
   with self.subTest(a=a),self.assertRaises(AssertionError):verify('T36',(EVENTS+TAIL).replace(a,b),{})
 def test_rejects_process_pid_status_stage_order_and_duplicates(self):
  text=EVENTS+TAIL
  variants=[text.replace('parent=1 child=12','parent=9 child=12'),text.replace('[task] unlinkcheck exit=-11','[task] unlinkcheck exit=0'),text.replace('cause=13','cause=130'),text.replace('[task] unlinkcheck exit=66','[task] unlinkcheck exit=65'),text.replace('[wait] resumed parent=1 result=13','[wait] resumed parent=1 result=99'),text.replace('stage=fault-exit inode=35','stage=normal-exit inode=35'),text.replace('reclaimed=7','reclaimed=70'),text.replace('USER unlink event stage=orphan-held inode=35','USER unlink event stage=orphan-held inode=36'),text.replace('logical=5002 unlinked=1','logical=5000 unlinked=1'),text.replace('stage=df-readonly child=24 status=1','stage=df-readonly child=24 status=0')]
  for bad in variants:
   with self.subTest(bad=bad[-70:]),self.assertRaises(AssertionError):verify('T36',bad,{})
 def test_missing_and_duplicate_stages(self):
  with self.assertRaises(AssertionError):verify('T36',EVENTS,{})
  with self.assertRaises(AssertionError):verify('T36',EVENTS+EVENTS,{})
 def test_rejects_process_held_identity_and_reference_forgery(self):
  lines=(EVENTS+TAIL).splitlines()
  invalid='\n'.join(line.replace('inode=35','inode=36').replace('refs=2','refs=0').replace('descriptions=1','descriptions=0').replace('opens=1','opens=0').replace('fds=2','fds=0') if line.startswith('USER unlink event stage=process-held ') else line for line in lines)
  with self.assertRaises(AssertionError):verify('T36',invalid,{})
class SpaceTests(unittest.TestCase):
 def fixture(self):
  fields="free_blocks=10000 free_inodes=90 visible=27 logical=5000 unlinked=0 opens=0 fds=0 frames=9 heap=12345 tasks=1"
  text="USER unlinkspace cycle round=0 stage=held inode=35 free_blocks=1 free_inodes=89 visible=27 logical=1053576 unlinked=1 opens=1 fds=1 reclaimed=0\nUSER unlinkspace cycle round=0 stage=released inode=35 free_blocks=10000 free_inodes=90 visible=27 logical=5000 unlinked=0 opens=0 fds=0 reclaimed=2\n"
  text+=text.replace("reclaimed=2\n","reclaimed=4\n").replace("reclaimed=0","reclaimed=2")
  text+="USER unlinkspace baseline "+fields+"\n"
  for i in range(1,101):
   n,physical=[(1,1),(14336,28),(14848,30),(79872,157),(80384,160),(1048576,2065)][(i-1)%6]
   text+=f"USER unlinkspace cycle round={i} stage=held inode=35 free_blocks={10000-physical} free_inodes=89 visible=27 logical={5000+n} unlinked=1 opens=1 fds=1 reclaimed={i*2+2}\n"
   text+=f"USER unlinkspace cycle round={i} stage=released inode=35 free_blocks=10000 free_inodes=90 visible=27 logical=5000 unlinked=0 opens=0 fds=0 reclaimed={i*2+4}\n"
   text+=f"USER unlinkspace round={i} bytes={n} "+fields+"\n"
  text+="USER unlinkspace quota stage=held inode=35 logical=25165824 quota=25165824 free_blocks=50 free_inodes=60 unlinked=1 result=-28 retry_size=0\nUSER unlinkspace quota stage=released inode=35 logical=24117249 quota=25165824 free_blocks=2114 free_inodes=61 unlinked=0 result=1 retry_size=1\n"
  text+="USER unlinkspace buffer stage=read inode=35 result=-12 attempts=1 fired=1 active=0 bad_write=-14 recovery=abc offset=3\nUSER unlinkspace buffer stage=statfs inode=35 result=-12 attempts=1 fired=1 active=0 recovery=0\n"
  return text+"USER unlinkspace final "+fields+"\nUSER unlinkspace complete rounds=100\n"
 def test_valid_actual_space_contract(self):verify('T37',self.fixture(),{})
 def test_rejects_drift_early_free_quota_and_bad_order(self):
  for a,b in [('round=100 bytes=79872','round=99 bytes=79872'),('logical=25165824 quota=25165824','logical=24117248 quota=25165824'),('free_blocks=9999 free_inodes=89','free_blocks=10000 free_inodes=90'),('stage=released inode=35','stage=released inode=36'),('result=-28 retry_size=0','result=-28 retry_size=1'),('frames=9 heap=12345','frames=9 heap=12346'),('reclaimed=4','reclaimed=3')]:
   text=self.fixture();assert a in text
   with self.subTest(a=a),self.assertRaises(AssertionError):verify('T37',text.replace(a,b,1),{})
 def test_rejects_cross_round_relocation_and_missing_trigger(self):
  original=self.fixture();lines=original.splitlines()
  held=next(line for line in lines if line.startswith('USER unlinkspace cycle round=1 stage=held '))
  moved=lines.copy();moved.remove(held);moved.insert(next(i for i,l in enumerate(moved) if l.startswith('USER unlinkspace cycle round=2 stage=released ')),held)
  variants=['\n'.join(moved),original.replace('attempts=1 fired=1','attempts=1 fired=0',1),original.replace('stage=read inode=35','stage=statfs inode=35',1),original.replace(' frames=9 heap=12345','')]
  for invalid in variants:
   with self.subTest(invalid=invalid[-90:]),self.assertRaises(AssertionError):verify('T37',invalid,{})
class PersistenceTests(unittest.TestCase):
 first=COMMANDS+"USER unlinkshutdown expected free_blocks=1000 free_inodes=90 visible=30 logical=7000 ghost_inode=35\nUSER unlinkshutdown held free_blocks=999 free_inodes=89 visible=30 logical=7021 unlinked=1 opens=1 fds=1\n"
 second="USER unlinkverify actual free_blocks=1000 free_inodes=90 visible=30 logical=7000 unlinked=0 opens=0 fds=0 ghost=-2 keep=keep-content reborn=new-content\n"
 def test_valid_restart(self):
  from unlink_acceptance import verify_restart
  verify('T38',self.first,{'phase':'write-and-shutdown'});verify('T38',self.second,{'phase':'read-after-restart'});verify_restart(self.first,self.second)
 def test_rejects_free_before_shutdown_content_confusion_and_restart_leak(self):
  from unlink_acceptance import verify_restart
  with self.assertRaises(AssertionError):verify('T38',self.first.replace('free_blocks=999','free_blocks=1000'),{'phase':'write-and-shutdown'})
  with self.assertRaises(AssertionError):verify('T38',self.second.replace('reborn=new-content','reborn=old-content'),{'phase':'read-after-restart'})
  with self.assertRaises(AssertionError):verify_restart(self.first,self.second.replace('free_inodes=90','free_inodes=89'))
if __name__=='__main__':unittest.main()
