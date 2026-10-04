"""Case-local hardware protection and installed-tree evidence validation."""
import re

def audit(text):
    text=text.replace('\r\n','\n')
    match=re.findall(r'^\[kmap\] active satp=(0x[0-9a-f]+) resident_frames=(\d+) transition=static stack=static$',text,re.M)
    assert len(match)==1
    token,frames=int(match[0][0],16),int(match[0][1]);assert token>>60==8 and frames>0
    assert len(re.findall(r'^\[kmap\] audit leaves=\d+ aliases=0 rwx=0 user=0 guard=unmapped$',text,re.M))==1
    ranges=re.findall(r'^\[kmap\] range start=(0x[0-9a-f]+) end=(0x[0-9a-f]+) flags=(0x[0-9a-f]+)$',text,re.M)
    assert len(ranges)==9
    for (s,e,f),expected in zip(ranges,[0xcb,0xcb,0xc3,0xc7,0xc7,0xc7,0xc7,0xc7,0xc7]):
        s,e,f=map(lambda x:int(x,16),(s,e,f));assert s%4096==e%4096==0 and e>s and f==expected
    return token,frames

def verify(case,text):
    text=text.replace('\r\n','\n')
    token,frames=audit(text)
    if case in ['T24','T25','T26','T27']:
        before=re.findall(r'^\[probe\] before case=(T\d+) cause=(\d+) pc=(0x[0-9a-f]+) target=(0x[0-9a-f]+)$',text,re.M)
        fault=re.findall(r'^\[kfault\] cause=(\d+) pc=(0x[0-9a-f]+) address=(0x[0-9a-f]+) privilege=(\d+) mode=(\d+) satp=(0x[0-9a-f]+) kernel=(0x[0-9a-f]+)$',text,re.M)
        assert len(before)==len(fault)==1 and before[0][0]==case
        c,pc,at=before[0][1:];assert int(c)==(12 if case=='T26' else 15)
        assert fault[0]==(c,pc,at,'1','8',hex(token),hex(token))
        ranges=[tuple(int(v,16) for v in row) for row in re.findall(r'^\[kmap\] range start=(0x[0-9a-f]+) end=(0x[0-9a-f]+) flags=(0x[0-9a-f]+)$',text,re.M)]
        target=int(at,16)
        lo,hi=([ranges[0][:2],ranges[2][:2],ranges[4][:2],(ranges[6][0]-4096,ranges[6][0])][int(case[1:])-24])
        assert lo<=target<hi
        assert text.index('[probe] before')<text.index('[kfault]')
        assert '[probe] AFTER' not in text and 'PANIC' not in text
    else:
        assert '[kfault]' not in text and 'KERNEL PANIC' not in text
        reclaimed=re.findall(r'^\[resource\] resident frames=(\d+) user=0 temporary=0 satp=(0x[0-9a-f]+)$',text,re.M)
        if case in ['T11','T12']:
            end=re.findall(r'^\[shutdown\] kernel=(0x[0-9a-f]+) resident=(\d+) frames=(\d+) active=(\d+)$',text,re.M)
            assert len(end)==1 and int(end[0][0],16)==token and int(end[0][1])==frames
            assert int(end[0][2])>=frames and int(end[0][3])>=1
        else:assert reclaimed==[(str(frames),hex(token))]
        if case=='T08':
            assert re.findall(r'^\[mm\] recovered frames=(\d+)$',text,re.M)==[str(frames)]
        if case=='T17':
            idle=re.findall(r'^\[idle\] kernel satp=(0x[0-9a-f]+)$',text,re.M)
            assert idle and all(int(s,16)==token for s in idle)
        if case=='T28':verify_isolation(text,token)
        if case=='T29':
            counts=re.findall(r'^\[switch\] entries=(\d+) timers=(\d+) waits=(\d+) faults=(\d+) kernel=(0x[0-9a-f]+)$',text,re.M)
            assert len(counts)==1
            e,t,w,f,k=counts[0];assert int(e)>int(t)>0 and int(w)>=3 and int(f)>=2 and int(k,16)==token
            for row in ['USER regs entry name=regcheck fresh=29 argc=1 sp=aligned','USER regs fork-child preserved=31 return=0','USER regs entry name=reg_exec fresh=29 argc=1 sp=aligned','[task] regcheck exit=41','[task] regcheck exit=42','[task] reg_exec exit=43']:
                assert text.splitlines().count(row)==1
            target=re.findall(r'^USER regs wait before child=([1-9][0-9]*)$',text,re.M)
            assert len(target)==1
            segment=text.split('USER regs wait before child='+target[0],1)[1].split('USER regs wait preserved=31 status=42',1)[0]
            park=re.findall(r'^\[wait\] parked parent=([1-9][0-9]*) child=([1-9][0-9]*)$',segment,re.M)
            wake=re.findall(r'^\[wait\] resumed parent=([1-9][0-9]*) result=([1-9][0-9]*)$',segment,re.M)
            assert len(park)==1 and wake==park and park[0][1]==target[0]
            assert segment.index('[wait] parked')<segment.index('[task] regcheck exit=42')<segment.index('[wait] resumed')

def verify_isolation(text,token):
    events=re.findall(r'^USER protection (?:before|restored).*$',text,re.M)
    assert len(events)==30
    ranges=[tuple(int(v,16) for v in row[:2]) for row in re.findall(r'^\[kmap\] range start=(0x[0-9a-f]+) end=(0x[0-9a-f]+) flags=(0x[0-9a-f]+)$',text,re.M)]
    baseline=None;positions=[]
    assert len(re.findall(r'^\[fault\] ',text,re.M))==15
    assert text.splitlines().count('[task] vmprotect exit=-11')==15
    for i in range(15):
        region,op=divmod(i,3);region+=1
        before,after=events[2*i:2*i+2]
        b=re.fullmatch(rf'USER protection before region={region} op={op} cause=([0-9]+) pc=(0x[0-9a-f]+) target=(0x[0-9a-f]+)',before)
        a=re.fullmatch(rf'USER protection restored region={region} op={op} exit=-11 frames=(\d+) heap=(\d+)',after)
        assert b and a and int(b[1])==[13,15,12][op]
        if baseline is None:baseline=a.groups()
        assert a.groups()==baseline
        lo,hi=ranges[[0,2,4,1,5][region-1]];assert lo<=int(b[3],16)<hi
        if op==2:assert b[2]==b[3]
        begin=text.index(before);end=text.index(after);assert begin<end
        if positions:assert begin>positions[-1]
        positions.append(end)
        between=text[begin:end]
        assert re.findall(r'^\[fault\] vmprotect cause=(\d+) pc=(0x[0-9a-f]+) address=(0x[0-9a-f]+)$',between,re.M)==[b.groups()]
        assert between.splitlines().count('[task] vmprotect exit=-11')==1
        u=re.findall(r'^\[ufault\] privilege=(\d+) mode=(\d+) user=(0x[0-9a-f]+) kernel=(0x[0-9a-f]+)$',between,re.M)
        assert u and u[-1][0:2]==('0','8') and int(u[-1][2],16)!=token and int(u[-1][3],16)==token
        assert between.index('[fault]')<between.index('[task] vmprotect exit=-11')
    assert text.splitlines().count('USER protection complete operations=15')==1
    assert text.index('USER protection complete')>positions[-1]

def verify_probe_elf(case,text,elf):
    """Correlate hardware sepc with the linked probe instruction, not a fixed PC."""
    import subprocess
    pc=re.search(r'^\[probe\] before .* pc=(0x[0-9a-f]+)',text,re.M)[1]
    if case=='T26':return # runtime-allocated controlled ret; audited heap range + exact PC/stval
    symbol='probe_stack_store' if case=='T27' else 'probe_store'
    nm=subprocess.check_output(['riscv64-linux-gnu-nm',str(elf)],text=True)
    address=re.findall(rf'^([0-9a-f]+) T {symbol}$',nm,re.M)
    assert len(address)==1 and int(address[0],16)==int(pc,16)
    dis=subprocess.check_output(['riscv64-linux-gnu-objdump','-d',str(elf),'--start-address='+pc,'--stop-address='+hex(int(pc,16)+4)],text=True)
    assert re.search(r'\bsd\s+a1,0\((sp|a0)\)',dis)
