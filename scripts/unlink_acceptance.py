"""Strict stage-bounded unlink lifecycle and space evidence validation."""
import re

def require(ok, message):
 if not ok:raise AssertionError(message)
def record(line, prefix):
 require(line.startswith(prefix+' '),'record prefix')
 fields={}
 for token in line[len(prefix)+1:].split():
  parts=token.split('=')
  require(len(parts)==2 and parts[0] not in fields,'duplicate or malformed evidence field')
  key,value=parts;fields[key]=int(value) if re.fullmatch(r'-?\d+',value) else value
 return fields

def verify(case,text,rules):
 lines=text.replace('\r\n','\n').splitlines()
 require(not any(x in text for x in ['USER PANIC','KERNEL PANIC','[kfault]']),case+': panic')
 if case=='T36':
  lifecycle(lines);commands(lines)
 elif case=='T37':
  require(not any(l.startswith('[fault]') for l in lines),'T37 unexpected fault')
  space(lines)
 elif case=='T38':
  require(not any(l.startswith('[fault]') for l in lines),'T38 unexpected fault')
  persistence(lines,rules)

def lifecycle(lines):
 events=[record(l,'USER unlink event') for l in lines if l.startswith('USER unlink event')]
 expected=['basic','held-independent','held','held-fork','replacement','close-one','last-close','process-held','normal-exit','process-held','fault-exit','process-held','exec-failed','process-held','exec-child','exec-success','overwrite','orphan-held','orphan']
 require([e['stage'] for e in events]==expected,'T36 missing/duplicate/wrong-order stage')
 keys={'stage','inode','refs','descriptions','free_blocks','free_inodes','visible','logical','unlinked','opens','fds','reclaimed'}
 require(all(set(e)==keys for e in events),'T36 unexpected fields')
 b,ind,h,f,n,c,z=events[:7]
 require(ind['inode']==h['inode'] and (ind['refs'],ind['descriptions'],ind['opens'],ind['fds'])==(1,2,2,2),'T36 independent descriptors')
 require(f['inode']==h['inode'] and (f['refs'],f['descriptions'],f['opens'],f['fds'])==(4,2,2,6),'T36 fork refs')
 require(h['inode']>0 and n['inode']!=h['inode'] and c['inode']==z['inode']==h['inode'],'T36 inode identity')
 require((h['refs'],h['descriptions'],h['opens'],h['fds'],h['unlinked'])==(2,2,2,3,1),'T36 independent open/dup references')
 require(h['free_blocks']==b['free_blocks']-1 and h['free_inodes']==b['free_inodes']-1 and h['logical']==b['logical']+6 and h['visible']==b['visible'] and h['reclaimed']==b['reclaimed'],'T36 premature free/orphan accounting')
 require(n['free_blocks']==h['free_blocks']-1 and n['free_inodes']==h['free_inodes']-1 and n['visible']==b['visible']+1 and n['logical']==b['logical']+10,'T36 replacement allocation')
 require((c['refs'],c['descriptions'],c['opens'],c['fds'],c['unlinked'])==(1,1,1,1,1),'T36 close-one reference')
 require(all(c[k]==n[k] for k in ['free_blocks','free_inodes','logical','visible','reclaimed']),'T36 early release')
 require(z['free_blocks']==c['free_blocks']+1 and z['free_inodes']==c['free_inodes']+1 and z['logical']==b['logical']+4 and z['reclaimed']==b['reclaimed']+1 and z['unlinked']==z['opens']==z['fds']==0,'T36 missing last-close reclamation')
 for e in events:
  if e['stage'] in ['normal-exit','fault-exit','exec-failed','exec-success','overwrite','orphan']:
   require(all(e[k]==b[k] for k in ['free_blocks','free_inodes','visible','logical','unlinked','opens','fds']),'T36 process cleanup '+e['stage'])
 processes=[record(l,'USER unlink process') for l in lines if l.startswith('USER unlink process')]
 require([r['stage'] for r in processes]==['normal-exit','fault-exit','exec-failed','exec-success'],'T36 process stages')
 children=set()
 for phase_index,(r,status) in enumerate(zip(processes,[62,-11,63,64])):
  require(set(r)=={'stage','parent','child','inode','status'} and r['status']==status and r['parent']>0 and r['child']>0 and r['parent']!=r['child'] and r['child'] not in children,'T36 process PID/status')
  children.add(r['child'])
  held=events[[7,9,11,13][phase_index]];done=events[[8,10,12,15][phase_index]]
  require(held['inode']==r['inode']==done['inode'] and (held['refs'],held['descriptions'],held['opens'],held['fds'],held['unlinked'])==(2,1,1,2,1),'T36 process-held inode/reference link')
  require(held['free_blocks']==b['free_blocks']-1 and held['free_inodes']==b['free_inodes']-1 and held['visible']==b['visible'] and held['logical']==b['logical']+6 and held['reclaimed']==b['reclaimed']+2+phase_index,'T36 process-held disk/resource link')
  if r['stage']=='exec-success':require(events[14]['inode']==r['inode'],'T36 exec inherited inode identity')

  start=next(i for i,l in enumerate(lines) if l.startswith('USER unlink process stage='+r['stage']+' '))
  finish=next(i for i,l in enumerate(lines) if l.startswith('USER unlink event stage='+r['stage']+' '))
  block=lines[start+1:finish]
  parked=f"[wait] parked parent={r['parent']} child={r['child']}"
  resumed=f"[wait] resumed parent={r['parent']} result={r['child']}"
  require(block.count(parked)==block.count(resumed)==1 and block.index(parked)<block.index(resumed),'T36 phase wait linkage')
  program='unlink_exec' if r['stage']=='exec-success' else 'unlinkcheck'
  exited=f'[task] {program} exit={status}'
  require(block.count(exited)==1 and block.index(parked)<block.index(exited)<block.index(resumed),'T36 phase exit status/order')
  if r['stage']=='exec-success':
   child_event=next(l for l in block if l.startswith('USER unlink event stage=exec-child '))
   require(block.index(parked)<block.index(child_event)<block.index(exited),'T36 exec-child result before exit')
  if r['stage']=='fault-exit':require(sum(bool(re.fullmatch(r'\[fault\] unlinkcheck cause=13 pc=0x[0-9a-fA-F]+ address=0x0',l)) for l in block)==1,'T36 fault phase')
 for e,delta in zip([events[i] for i in [8,10,12,15,16,18]],[3,4,5,6,8,9]):
  require(e['reclaimed']==b['reclaimed']+delta,'T36 missed/double reclamation')
 child=events[14];orphan=events[17]
 require((child['refs'],child['descriptions'],child['unlinked'],child['opens'],child['fds'])==(1,1,1,1,1) and child['logical']==b['logical']+6,'T36 exec-held resources')
 require((orphan['refs'],orphan['descriptions'],orphan['unlinked'],orphan['opens'],orphan['fds'])==(1,1,1,1,1) and orphan['logical']==b['logical']+2 and orphan['inode']==events[18]['inode'],'T36 orphan ownership/accounting')
 held_begin=next(i for i,l in enumerate(lines) if l.startswith('USER unlink event stage=held-fork '))
 held_end=next(i for i,l in enumerate(lines) if l.startswith('USER unlink event stage=replacement '))
 require(lines[held_begin+1:held_end].count('[task] unlinkcheck exit=61')==1,'T36 inherited child exit phase')
 orphan_begin=next(i for i,l in enumerate(lines) if l.startswith('USER unlink event stage=overwrite '))
 orphan_held=next(i for i,l in enumerate(lines) if l.startswith('USER unlink event stage=orphan-held '))
 orphan_end=next(i for i,l in enumerate(lines) if l.startswith('USER unlink event stage=orphan '))
 require(lines[orphan_begin+1:orphan_held].count('[task] unlinkcheck exit=65')==1 and lines[orphan_held+1:orphan_end].count('[task] unlinkcheck exit=66')==1,'T36 parent-first orphan exit order')
 require(lines.count('USER unlink complete groups=ABC')==1,'T36 completion')
 require(lines.index('USER unlink complete groups=ABC')>max(i for i,l in enumerate(lines) if l.startswith('USER unlink event')),'T36 early completion')

def space(lines):
 protocol=[l for l in lines if l.startswith('USER unlinkspace ')]
 expected=['cycle round=0 stage=held','cycle round=0 stage=released']*2+['baseline']
 for n in range(1,101):expected.extend([f'cycle round={n} stage=held',f'cycle round={n} stage=released',f'round={n} bytes='])
 expected+=['quota stage=held','quota stage=released','buffer stage=read','buffer stage=statfs','final','complete rounds=100']
 require(len(protocol)==len(expected),'T37 evidence sequence length')
 for actual,label in zip(protocol,expected):
  prefix='USER unlinkspace '+label
  require(actual.startswith(prefix) and (label.endswith('=') or actual==prefix or actual[len(prefix):].startswith(' ')),'T37 phase/round association '+label)

 bases=[record(l,'USER unlinkspace baseline') for l in lines if l.startswith('USER unlinkspace baseline')]
 rounds=[record(l,'USER unlinkspace') for l in lines if l.startswith('USER unlinkspace round=')]
 require(len(bases)==1 and len(rounds)==100,'T37 baseline/100 rounds')
 base=bases[0];sizes=[1,14336,14848,79872,80384,1048576]
 require(set(base)=={'free_blocks','free_inodes','visible','logical','unlinked','opens','fds','frames','heap','tasks'} and base['tasks']==1,'T37 complete resource fields')
 for i,r in enumerate(rounds,1):
  require(r.pop('round')==i and r.pop('bytes')==sizes[(i-1)%6],'T37 round order/boundary')
  require(r==base,'T37 disk/memory/task drift')
 q=[record(l,'USER unlinkspace quota') for l in lines if l.startswith('USER unlinkspace quota')]
 require(len(q)==2 and [r['stage'] for r in q]==['held','released'],'T37 quota stage')
 h,z=q;require(h['logical']==h['quota'] and h['unlinked']==1 and h['result']==-28 and h['retry_size']==0,'T37 orphan quota/failed write')
 require(z['inode']==h['inode'] and z['logical']==h['quota']-1048576+1 and z['quota']==h['quota'] and z['free_inodes']==h['free_inodes']+1 and z['free_blocks']==h['free_blocks']+2064 and z['unlinked']==0 and z['result']==1 and z['retry_size']==1,'T37 reclaim/retry')
 cycles=[record(l,'USER unlinkspace cycle') for l in lines if l.startswith('USER unlinkspace cycle')]
 require(len(cycles)==204,'T37 cycle held/released records including warmup')
 for i in range(0,len(cycles),2):
  a,z=cycles[i:i+2]
  require(set(a)==set(z)=={'round','stage','inode','free_blocks','free_inodes','visible','logical','unlinked','opens','fds','reclaimed'},'T37 cycle fields')
  if i>0:require(a['reclaimed']==cycles[i-1]['reclaimed'],'T37 cumulative reclaim sequence')
  require(a['round']==z['round'] and a['stage']=='held' and z['stage']=='released' and a['inode']==z['inode']>0 and z['reclaimed']==a['reclaimed']+2,'T37 cycle boundaries')
 for round_index in range(100):
  h,z=cycles[4+round_index*2:6+round_index*2];n=sizes[round_index%6]
  blocks=(n+511)//512;index_blocks=(1 if blocks>28 else 0)+(2+(blocks-157)//128 if blocks>156 else 0)
  require(h['round']==z['round']==round_index+1 and h['stage']=='held' and z['stage']=='released' and h['inode']==z['inode']>0,'T37 cycle identity/order')
  require(h['free_blocks']==base['free_blocks']-blocks-index_blocks and h['free_inodes']==base['free_inodes']-1 and h['logical']==base['logical']+n and h['visible']==base['visible'] and (h['unlinked'],h['opens'],h['fds'])==(1,1,1),'T37 earlyfree/index/orphan accounting')
  require(all(z[k]==base[k] for k in ['free_blocks','free_inodes','visible','logical','unlinked','opens','fds']) and z['reclaimed']==h['reclaimed']+2,'T37 final release leak')
 buffers=[record(l,'USER unlinkspace buffer') for l in lines if l.startswith('USER unlinkspace buffer')]
 require(len(buffers)==2 and [b['stage'] for b in buffers]==['read','statfs'],'T37 buffer failure stages')
 for b in buffers:require(b['inode']>0 and b['result']==-12 and b['attempts']==b['fired']==1 and b['active']==0,'T37 buffer allocation failure audit')
 require(buffers[0]['bad_write']==-14 and buffers[0]['recovery']=='abc' and buffers[0]['offset']==3 and buffers[1]['inode']==buffers[0]['inode'] and buffers[1]['recovery']==0,'T37 buffer recovery/offset')
 finals=[record(l,'USER unlinkspace final') for l in lines if l.startswith('USER unlinkspace final')]
 require(finals==[base],'T37 quota cleanup final')
 require(lines.count('USER unlinkspace complete rounds=100')==1,'T37 completion')

def persistence(lines,rules):
 require(not any(l.startswith(('[timer]','[sched]')) for l in lines),'T38 asynchronous diagnostics')
 phase=rules.get('phase')
 if phase=='write-and-shutdown':
  es=[record(l,'USER unlinkshutdown expected') for l in lines if l.startswith('USER unlinkshutdown expected')]
  hs=[record(l,'USER unlinkshutdown held') for l in lines if l.startswith('USER unlinkshutdown held')]
  require(len(es)==len(hs)==1,'T38 shutdown stage records')
  e,h=es[0],hs[0]
  require(next(i for i,l in enumerate(lines) if l.startswith('USER unlinkshutdown expected '))<next(i for i,l in enumerate(lines) if l.startswith('USER unlinkshutdown held ')),'T38 shutdown evidence order')
  commands(lines)
  require(e['ghost_inode']>0 and h['free_blocks']==e['free_blocks']-1 and h['free_inodes']==e['free_inodes']-1 and h['visible']==e['visible'] and h['logical']==e['logical']+21 and (h['unlinked'],h['opens'],h['fds'])==(1,1,1),'T38 held shutdown resources')
 elif phase=='read-after-restart':
  records=[record(l,'USER unlinkverify actual') for l in lines if l.startswith('USER unlinkverify actual')]
  require(len(records)==1,'T38 restart record')
  r=records[0]
  require((r['unlinked'],r['opens'],r['fds'],r['ghost'],r['keep'],r['reborn'])==(0,0,0,-2,'keep-content','new-content'),'T38 restart state/content')
 else:raise AssertionError('T38 unknown boot phase')

def verify_restart(first,second):
 e=next(record(l,'USER unlinkshutdown expected') for l in first.splitlines() if l.startswith('USER unlinkshutdown expected'))
 r=next(record(l,'USER unlinkverify actual') for l in second.splitlines() if l.startswith('USER unlinkverify actual'))
 require(all(e[k]==r[k] for k in ['free_blocks','free_inodes','visible','logical']),'T38 shutdown/restart bitmap recovery')


def commands(lines):
 begins=[(i,record(l,'USER unlink command')) for i,l in enumerate(lines) if l.startswith('USER unlink command ')]
 ends=[(i,record(l,'USER unlink command-done')) for i,l in enumerate(lines) if l.startswith('USER unlink command-done ')]
 stages=['rm-multiple','rm-stdout','rm-stderr','df-stdout','df-readonly']
 require([r['stage'] for _,r in begins]==[r['stage'] for _,r in ends]==stages,'command failure stages')
 cursor=0;children=set()
 for (start,b),(finish,e) in zip(begins,ends):
  require(cursor<=start<finish and b['child']==e['child'] and b['status']==e['status']==1 and b['child']>0 and b['child'] not in children and b['parent']>0,'command PID/status/order')
  children.add(b['child']);cursor=finish+1;block=lines[start+1:finish]
  program='rm' if b['stage'].startswith('rm-') else 'df';exitline=f'[task] {program} exit=1'
  require(block.count(exitline)==1 and not any(l==f'[task] {program} exit=0' for l in block),'command output failure exit')
  if b['stage']=='rm-multiple':require('rm: uc-missing: -2 (ENOENT)' in block and 'rm: removed uc-a' in block and 'rm: removed uc-b' in block,'rm partial success evidence')
