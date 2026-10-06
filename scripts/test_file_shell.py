"""Ordinary Shell file command evidence, reusable by T38."""
import re
from collections import Counter
from build import NORMAL_FILE_PROGRAMS
COMMANDS=['df','writefile ul-shell alpha','cat ul-shell','ls','rm ul-missing ul-shell','cat ul-shell','df','df | wc','df | cat','df > ul-df','cat ul-df','rm ul-df','df']

def verify(text):
 lines=text.replace('\r\n','\n').splitlines();blocks=[];pids=set();cursor=0
 assert not any(marker in text for marker in ['USER PANIC','KERNEL PANIC','[kfault]','[fault]','[timer]','[pipe]']), 'ordinary Shell diagnostics/fault'
 for command_index,command in enumerate(COMMANDS):
  matches=[i for i,l in enumerate(lines) if l=='mini-os> '+command and i>=cursor]
  assert matches, 'missing Shell command '+command
  begin=matches[0];end=next((i for i in range(begin+1,len(lines)) if lines[i].startswith('mini-os> ')),len(lines));cursor=end
  block='\n'.join(lines[begin+1:end]);stages=re.findall(r'^\[shell\] stage=(\d+) child=([1-9][0-9]*) exit=(-?\d+)$',block,re.M)
  expected=[(0,0),(1,0)] if command in ['df | wc','df | cat'] else [(0,1 if command_index in [4,5] else 0)]
  assert [(int(s),int(code)) for s,_,code in stages]==expected,'Shell stage/status '+command
  programs=[segment.strip().split()[0] for segment in command.split('|')]
  exits=re.findall(r'\[task\] ([a-z_]+) exit=(-?\d+)$',block,re.M)
  assert Counter(exits)==Counter((program,str(status)) for program,(_,status) in zip(programs,expected)), 'task exit/status '+command
  for program,(_,status),(stage,pid,code) in zip(programs,expected,stages):
   assert block.index(f'[task] {program} exit={status}')<block.index(f'[shell] stage={stage} child={pid} exit={code}'), 'task/stage exit order '+command
  assert not any(pid in pids for _,pid,_ in stages),'reused command PID';pids.update(pid for _,pid,_ in stages)
  blocks.append(block)
 assert 'alpha[task] cat exit=0' in blocks[2],'cat exact content'
 assert re.search(r'^ul-shell\s',blocks[3],re.M),'ls new name'
 assert 'rm: ul-missing: -2 (ENOENT)' in blocks[4] and 'rm: removed ul-shell' in blocks[4],'rm multiple continues after failure'
 assert 'cat: open failed=-2' in blocks[5],'unlink namespace absence'
 assert re.search(r'^bytes=[1-9][0-9]* lines=5$',blocks[7],re.M),'df pipe output'
 snapshots=[]
 for i in [0,6,10,12]:
  b=blocks[i];m=re.search(r'physical bitmap: block_size=512 total_blocks=(\d+) free_blocks=(\d+) used_blocks=(\d+)\ninodes: total=(\d+) free=(\d+) visible_files=(\d+)\nlogical quota: used_bytes=(\d+) quota_bytes=25165824 file_limit_bytes=1048576\nopen deleted: files=0 descriptions=(\d+) file_fds=(\d+)',b)
  assert m,'df actual snapshot';r=tuple(map(int,m.groups()));assert r[0]==r[1]+r[2],'bitmap totals';snapshots.append(r)
 assert snapshots[0][7:]==snapshots[1][7:]==snapshots[3][7:]==(0,0),'df ordinary descriptors'
 assert snapshots[2][7:]==(1,1),'df redirected description/fd'
 assert 'df snapshot version=1' in blocks[8] and 'logical quota:' in blocks[8],'df pipe cat contents'
 assert snapshots[0][:7]==snapshots[1][:7]==snapshots[3][:7],'rm cleanup df snapshot drift'
 assert snapshots[2][4]==snapshots[0][4]-1 and snapshots[2][5]==snapshots[0][5]+1 and snapshots[2][6]==snapshots[0][6],'df redirection snapshot timing'

if __name__=='__main__':
 import json,pathlib,subprocess,sys
 import test as runner
 from build import build
 root=runner.ROOT;build('shell');image=root/'build/test-file-shell.img'
 subprocess.run([sys.executable,str(root/'scripts/fs_image.py'),'--image',str(image),'--apps','build/fs-apps','--force'],check=True)
 manifest=json.loads((root/'build/fs-apps.manifest.json').read_text());assert manifest==list(NORMAL_FILE_PROGRAMS)
 rules={'required':['RESULT shell session-complete'],'forbidden':['USER PANIC','KERNEL PANIC','[kfault]'],'timeout':120}
 text=runner.boot('shell',rules,image,'\n'.join(COMMANDS+['shutdown'])+'\n','-file-unlink');verify(text);print('ordinary Shell file commands verified')
