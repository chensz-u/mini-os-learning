"""Validate ordered object identity, process, allocation and persistent evidence."""
import re
from unlink_acceptance import record, require

RESOURCE = ('free_blocks','free_inodes','visible','logical','unlinked','opens','fds','frames','heap','tasks','cwd')
def rows(lines,prefix):
    return [record(line,prefix) for line in lines if line.startswith(prefix+' ')]

def verify(case,text,rules):
    lines=text.replace('\r\n','\n').splitlines()
    require(not any(m in text for m in ['USER PANIC','KERNEL PANIC','[kfault]']),case+': panic')
    if case in ['T40','T41']:require(not any(l.startswith('[fault]') for l in lines),case+': unexpected user fault')
    if case in ['T39','T40']:
        program='directorycheck' if case=='T39' else 'directoryspace';prefix='USER directory complete' if case=='T39' else 'USER directoryspace complete'
        finish=next((i for i,l in enumerate(lines) if l.startswith(prefix+' ')),None)
        exitline=f'[task] {program} exit=0';result=f'RESULT {case} complete';release='[resource] all user frames reclaimed'
        require(finish is not None and lines.count(exitline)==lines.count(result)==lines.count(release)==1 and finish<lines.index(exitline)<lines.index(release)<lines.index(result),case+': final task/resource/result order')
    if case=='T39':
        events=rows(lines,'USER directory event')
        expected=['missing/../file','file/../file','file/child','file/','busy-self','released-self','paths-complete']
        for kind in ['normal','failed','exec','fault']:
            expected+=['parent-before-wait','inherited','child-chdir']
            if kind=='failed':expected+=['exec-failed']
            if kind=='exec':expected+=['exec-child']
            expected+=['parent-after-wait','process-released']
        require([e['stage'] for e in events]==expected,'T39 exact ordered stages')
        sequence=[]
        for line in lines:
            if line.startswith('USER directory '):
                kind=line.split()[2];fields=record(line,'USER directory '+kind)
                sequence.append(kind+(':'+str(fields['stage']) if kind in ['event','process'] else ''))
        expected_sequence=['event:'+x for x in expected[:4]]+['enumeration']+['root-unlink']*4+['event:'+x for x in expected[4:7]]+['boundaries']
        cursor=7
        for kind in ['normal','failed','exec','fault']:
            count=6 if kind in ['failed','exec'] else 5
            expected_sequence+=['process:'+kind]+['event:'+x for x in expected[cursor:cursor+count]];cursor+=count
        expected_sequence+=['objects','cross-start','cross-child','cross-done','orphan-start','orphan-middle','orphan-child','orphan-done','fork-failure','complete']
        require(sequence==expected_sequence,'T39 complete ordered phase chain')

        require(all(set(e)=={'stage','pid','inode','cwd','users','result'} for e in events),'T39 fields')
        require([e['result'] for e in events[:4]]==[-2,-20,-20,-20],'T39 intermediate component semantics')
        require(all(e['cwd']==e['inode'] and e['inode']>0 for e in events[:5]),'T39 actual cwd identity')
        root_unlinks=rows(lines,'USER directory root-unlink')
        require([e.get('path') for e in root_unlinks]==['/','///','/.','/..'],'T39 root unlink aliases')
        fields={'path','result','rmdir','inode','cwd_before','cwd_after','blocks_before','blocks_after','inodes_before','inodes_after','logical_before','logical_after'}
        for item in root_unlinks:
            require(set(item)==fields,'T39 root unlink fields')
            require(item['result']==-21 and item['rmdir']==-16 and item['inode']==0,'T39 root unlink errno/type')
            require(item['cwd_before']==item['cwd_after']==events[3]['cwd'],'T39 root unlink cwd unchanged')
            for key in ['blocks','inodes','logical']:
                require(isinstance(item[key+'_before'],int) and item[key+'_before']>=0 and
                        item[key+'_before']==item[key+'_after']==root_unlinks[0][key+'_before'],'T39 root unlink resources unchanged')
        require(events[4]['users']==1 and events[4]['result']==-16,'T39 live cwd deletion')
        require(events[5]['users']==0 and events[5]['result']==0 and events[5]['inode']==events[4]['inode'],'T39 last cwd release')
        bounds=rows(lines,'USER directory boundaries');require(bounds==[dict(depth=8,ninth=-36,path=255,component=27,crosspage=0,truncated=-14,partial=-2,enumcross=1,enumfault=-14,enumtail='unchanged',enumoutcross=1,cwdoutcross=1)],'T39 bounded/crosspage path ABI')
        enumeration=rows(lines,'USER directory enumeration');require(enumeration==[dict(names='sub,file',kinds='2,1',sizes='0,7',internal=0,tail='unchanged',page=1,end=0,malformed=-22,pointer=-14)],'T39 typed paged directory enumeration')
        processes=rows(lines,'USER directory process')
        require([r['stage'] for r in processes]==['normal','failed','exec','fault'],'T39 process phases')
        cursor=7;children=set()
        for p,status in zip(processes,[71,72,73,-11]):
            require(set(p)=={'stage','parent','child','inode','status'} and p['status']==status and p['parent']>0 and p['child']>0 and p['parent']!=p['child'] and p['child'] not in children,'T39 pid/status')
            children.add(p['child']);count=6 if p['stage'] in ['failed','exec'] else 5;block=events[cursor:cursor+count];cursor+=count
            before,inherited,moved=block[:3];after,released=block[-2:]
            require(before['pid']==after['pid']==released['pid']==p['parent'] and inherited['pid']==moved['pid']==p['child'],'T39 PID association')
            require(before['inode']==before['cwd']==inherited['inode']==inherited['cwd']==after['inode']==after['cwd']==p['inode'],'T39 parent independence/inheritance')
            require(before['users']==2 and after['users']==1 and released['users']==0,'T39 live reference release')
            require(moved['cwd']==moved['inode'] and moved['inode']!=p['inode'] and moved['users']==1,'T39 child isolation')
            require(after['result']==status and released['result']==0,'T39 wait/release results')
            if count==6:
                extra=block[3];require(extra['pid']==p['child'] and extra['cwd']==extra['inode']==moved['inode'],'T39 exec retained inode')
            begin=next(i for i,l in enumerate(lines) if l.startswith('USER directory process stage='+p['stage']+' '))
            end=next(i for i in range(begin+1,len(lines)) if lines[i].startswith('USER directory event stage=parent-after-wait '))
            segment=lines[begin+1:end]
            park=f"[wait] parked parent={p['parent']} child={p['child']}";wake=f"[wait] resumed parent={p['parent']} result={p['child']}"
            require(segment.count(park)==segment.count(wake)==1 and segment.index(park)<segment.index(wake),'T39 real wait handshake')
            program='directory_exec' if p['stage']=='exec' else 'directorycheck'
            exited=f'[task] {program} exit={status}';require(segment.count(exited)==1,'T39 actual exit')
            inherited_line=next(l for l in segment if l.startswith('USER directory event stage=inherited '));moved_line=next(l for l in segment if l.startswith('USER directory event stage=child-chdir '));require(segment.index(park)<segment.index(inherited_line)<segment.index(moved_line)<segment.index(exited)<segment.index(wake),'T39 actual child phase order')
            if p['stage']=='fault':
                faults=[l for l in segment if l.startswith('[fault]')];require(len(faults)==1 and re.fullmatch(r'\[fault\] directorycheck cause=13 pc=0x[0-9a-f]+ address=0x0',faults[0]) is not None and segment.index(moved_line)<segment.index(faults[0])<segment.index(exited),'T39 actual ordered fault')
        require(sum(l.startswith('[fault]') for l in lines)==1,'T39 exact fault count')
        objects=rows(lines,'USER directory objects');require(len(objects)==1,'T39 subdirectory file object phase');o=objects[0];require(o['old']>0 and o['new']>0 and o['old']!=o['new'] and o['held_logical']==o['baseline_logical']+8 and o['held_unlinked']==1 and o['other']=='other' and o['replacement']=='new' and o['rmdir_held']==o['lastclose']==0,'T39 subdirectory unlink identity/accounting/reclamation')
        x=rows(lines,'USER directory cross-start');y=rows(lines,'USER directory cross-child');z=rows(lines,'USER directory cross-done');require(len(x)==len(y)==len(z)==1,'T39 crossdirectory fd+cwd phases');a,b,c=x[0],y[0],z[0];require(a['parent']==c['parent'] and a['child']==b['pid']==c['child'] and a['inode']==b['inode']==c['inode'] and a['directory']==b['removed_dir']==c['directory'] and b['cwd']!=a['directory'] and a['busy']==-16 and b['byte']==98 and b['write']==-9 and a['logical']==b['logical_before']==b['logical_after']+3 and b['reclaimed_delta']==1 and b['status']==c['status']==76 and c['restored']==1,'T39 crossdirectory sharedfd rights/offset/cwd/reclaim')
        start=rows(lines,'USER directory orphan-start');middle=rows(lines,'USER directory orphan-middle');child=rows(lines,'USER directory orphan-child');done=rows(lines,'USER directory orphan-done')
        require(len(start)==len(middle)==len(child)==len(done)==1,'T39 complete orphan phases')
        a,b,c,d=start[0],middle[0],child[0],done[0]
        require(a['supervisor']==d['supervisor'] and a['middle']==b['pid']==d['middle'] and b['child']==c['pid'] and c['parent']==0 and a['inode']==b['inode']==c['inode']==c['cwd']==d['inode'] and d['users']==d['result']==0,'T39 orphan PID/inode/release')
        orphan_order=[next(i for i,l in enumerate(lines) if l.startswith(prefix+' ')) for prefix in ['USER directory orphan-start','USER directory orphan-middle','USER directory orphan-child','USER directory orphan-done']];require(orphan_order==sorted(orphan_order),'T39 orphan phase order')
        cross_order=[next(i for i,l in enumerate(lines) if l.startswith(prefix+' ')) for prefix in ['USER directory cross-start','USER directory cross-child','USER directory cross-done']];require(cross_order==sorted(cross_order),'T39 cross phase order')
        cross_segment=lines[cross_order[0]+1:cross_order[-1]];cross_pid=x[0]['child'];cross_parent=x[0]['parent'];cross_park=f'[wait] parked parent={cross_parent} child={cross_pid}';cross_wake=f'[wait] resumed parent={cross_parent} result={cross_pid}';cross_exit='[task] directorycheck exit=76';cross_user=next(l for l in cross_segment if l.startswith('USER directory cross-child '))
        require(cross_segment.count(cross_park)==cross_segment.count(cross_wake)==cross_segment.count(cross_exit)==1 and cross_segment.index(cross_park)<cross_segment.index(cross_user)<cross_segment.index(cross_exit)<cross_segment.index(cross_wake),'T39 cross wait/child/exit/wake chain')
        orphan_segment=lines[orphan_order[0]+1:orphan_order[-1]];orphan_park=f"[wait] parked parent={a['supervisor']} child={a['middle']}";orphan_wake=f"[wait] resumed parent={a['supervisor']} result={a['middle']}"
        require(orphan_segment.count(orphan_park)==orphan_segment.count(orphan_wake)==orphan_segment.count('[task] directorycheck exit=74')==orphan_segment.count('[task] directorycheck exit=75')==1,'T39 actual orphan exits and wait')

        failure=rows(lines,'USER directory fork-failure');require(len(failure)==1,'T39 fork failure phase');f=failure[0]
        require(f['inode']==f['cwd'] and f['users']==1 and f['result']==-12 and f['frames_before']==f['frames_after'] and f['heap_before']==f['heap_after'],'T39 fork failure exact cwd/reference/resources')
    elif case=='T40':
        base=rows(lines,'USER directoryspace baseline');rounds=rows(lines,'USER directoryspace round');final=rows(lines,'USER directoryspace final')
        require(len(base)==len(final)==1 and len(rounds)==100,'T40 exact 100 rounds')
        require([r['round'] for r in rounds]==list(range(1,101)),'T40 ordered rounds')
        require(base[0]['round']==0 and final[0]['round']==100,'T40 boundaries')
        require(all(set(r)==set(RESOURCE)|{'round'} for r in base+rounds+final),'T40 fields')
        require(base[0]['tasks']==1 and base[0]['cwd']==0,'T40 baseline task/root')
        require(all(all(r[k]==base[0][k] for k in RESOURCE) for r in rounds+final),'T40 exact resource restoration')
        occupied=rows(lines,'USER directoryspace occupied');require(len(occupied)==100 and [r['round'] for r in occupied]==list(range(1,101)),'T40 actual occupied rounds')
        for r in occupied:
            require(set(r)=={'round','directory','inode','cwd','bytes','free_blocks','free_inodes','visible','logical','unlinked','opens','fds'},'T40 occupied exact fields')
            n=[1,29*512,157*512,1048576][(r['round']-1)%4];data=(n+511)//512;blocks=data+int(data>28)+(1+(data-156+127)//128 if data>156 else 0)
            require(r['bytes']==n and r['directory']==r['cwd']>0 and r['inode']>0 and r['inode']!=r['directory'],'T40 real directory/file identities and bytes')
            require(r['free_blocks']==base[0]['free_blocks']-blocks-1 and r['free_inodes']==base[0]['free_inodes']-2 and r['visible']==base[0]['visible'] and r['logical']==base[0]['logical']+n and r['unlinked']==0 and r['opens']==base[0]['opens']+1 and r['fds']==base[0]['fds']+1,'T40 occupied physical/logical/fd resources')
        rb=rows(lines,'USER directoryspace rollback-before');ra=rows(lines,'USER directoryspace rollback-after');require(len(rb)==len(ra)==3,'T40 rollback resource snapshots');require([r['round'] for r in rb]==[0,1,2] and [r['round'] for r in ra]==[0,1,2],'T40 rollback resource points');require(all(a==b for a,b in zip(rb,ra)),'T40 allocation failure resource leak')
        rollback=rows(lines,'USER directoryspace rollback');retry=rows(lines,'USER directoryspace retry')
        require([r['point'] for r in rollback]==[0,1,2] and [r['point'] for r in retry]==[0,1,2],'T40 allocation points')
        for r,t in zip(rollback,retry):
            require(r==dict(point=r['point'],attempts=r['point']+1,fired=1,active=0,result=-28,absent=-2),'T40 rollback actual fired and absent')
            require(t==dict(point=r['point'],result=0,restored=1),'T40 retry')
            a=next(i for i,l in enumerate(lines) if l.startswith(f"USER directoryspace rollback point={r['point']} "));b=next(i for i,l in enumerate(lines) if l.startswith(f"USER directoryspace retry point={r['point']} "));require(a<b,'T40 rollback/retry order')
        cap=rows(lines,'USER directoryspace capacity');retrycap=rows(lines,'USER directoryspace capacity-retry');require(len(cap)==len(retrycap)==1,'T40 global capacity phases');require(cap[0]['names']==64 and cap[0]['result']==-28 and cap[0]['free_inodes']==cap[0]['baseline_inodes']-cap[0]['directories'],'T40 global64 directory inode allocation');require(retrycap[0]==dict(result=0,restored=1),'T40 global capacity retry')
        q=rows(lines,'USER directoryspace quota');require(len(q)==2 and q[0]['stage']=='held' and q[1]['stage']=='released','T40 quota order')
        require(q[0]['logical']==q[0]['quota']==25165824 and q[0]['result']==-28 and q[0]['unlinked']==1,'T40 held subdirectory quota')
        require(q[1]['logical']==q[0]['quota']-1048576+1 and q[1]['result']==1 and q[1]['unlinked']==0,'T40 quota release retry')
        phases=[l.split(' ')[2] for l in lines if l.startswith('USER directoryspace ')];expected=['baseline']+['occupied','round']*100+['rollback-before','rollback-after','rollback','retry']*3+['capacity','capacity-retry','quota','quota','final','complete'];require(phases==expected,'T40 complete ordered phase chain')
    elif case=='T41':
        r=rows(lines,'USER directorypersist');require(len(r)==1,'T41 one phase record')
        require(rules.get('phase') in ['write-and-shutdown','read-after-restart'],'T41 known phase')
        require(set(r[0])=={'stage','parent','child','free_blocks','free_inodes','visible','logical','content','gone'},'T41 exact fields')
        expected='write' if rules.get('phase')=='write-and-shutdown' else 'read'
        require(r[0]['stage']==expected and r[0]['parent']>0 and r[0]['child']>0 and r[0]['parent']!=r[0]['child'],'T41 parent identity')
        require(r[0]['content']=='persistent-content' and r[0]['gone']==-2,'T41 exact contents/deletion')

def verify_restart(first,second):
    a=rows(first.splitlines(),'USER directorypersist');b=rows(second.splitlines(),'USER directorypersist')
    require(len(a)==len(b)==1,'T41 restart phase records')
    require(a[0]['stage']=='write' and b[0]['stage']=='read','T41 phase order')
    require({k:v for k,v in a[0].items() if k!='stage'}=={k:v for k,v in b[0].items() if k!='stage'},'T41 persisted parent/inode/content/space mismatch')
