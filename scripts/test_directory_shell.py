"""Ordinary COW Shell directory workload and same-image read-only restart."""
import json
import re
import subprocess
import sys
from build import NORMAL_FILE_PROGRAMS, ROOT, build
import test as runner

FIRST=[
 'mkdir work','cd work','writefile note.txt hello','cat ./note.txt','pwd','ls /work',
 'mkdir sub','writefile sub/data.txt world','cat /work/sub/data.txt',
 'cat note.txt | upper > sub/upper.txt','cat sub/upper.txt','cat < sub/data.txt | wc',
 '/cat /work/sub/data.txt','cd /work/sub','pwd','cd ../','pwd',
 'cd sub > should-not-exist','cat should-not-exist','pwd','cd sub | cat',
 'cd sub extra','pwd','mkdir cat','cat note.txt','rmdir cat',
 'rm sub/data.txt','rm sub/upper.txt','rmdir sub','rm note.txt','cd','rmdir work',
 'mkdir saved','mkdir saved/sub','writefile saved/sub/data persistent-content',
 'cd saved/sub','pwd','cd ..','pwd','cd','shutdown']
SECOND=['ls /saved','cd /saved/sub','pwd','cat ./data','cd ..','pwd','ls .','cd','shutdown']

def require(condition, message):
    if not condition:
        raise AssertionError(message)

def blocks(text,commands):
    require(not any(m in text for m in ['USER PANIC','KERNEL PANIC','[kfault]','[fault]','[timer]','[pipe]']), 'normal diagnostics')
    lines=text.replace('\r\n','\n').splitlines();out=[];cursor=0
    require([line for line in lines if line.startswith('mini-os> ')] ==
            ['mini-os> '+command for command in commands], 'exact command sequence')
    for command in commands:
        begin=next((i for i in range(cursor,len(lines)) if lines[i]=='mini-os> '+command),None)
        require(begin is not None, 'missing command '+command)
        end=next((i for i in range(begin+1,len(lines)) if lines[i].startswith('mini-os> ')),len(lines));cursor=end
        out.append('\n'.join(lines[begin+1:end]))
    return out

def verify(text,phase):
    require(phase in ['write-and-shutdown', 'read-after-restart'], 'unknown phase')
    commands=FIRST if phase=='write-and-shutdown' else SECOND
    evidence=blocks(text,commands);seen=set()
    for i,(command,block) in enumerate(zip(commands,evidence)):
        stages=re.findall(r'^\[shell\] stage=(\d+) child=([1-9][0-9]*) exit=(-?\d+)$',block,re.M)
        builtin=command.split()[0] in ['cd','shutdown']
        if builtin:require(not stages, 'builtin launched children '+command);continue
        expected=(1 if i==18 else 127 if i==24 else 0) if phase=='write-and-shutdown' else 0
        count=2 if ' | ' in command else 1
        require([(int(a),int(c)) for a,_,c in stages]==[(n,expected if n==0 else 0) for n in range(count)], 'stage statuses '+command)
        programs=[part.strip().split()[0].lstrip('/') for part in command.split('|')]
        if phase=='write-and-shutdown' and i==24:programs=['shell']
        for program,(stage,pid,status) in zip(programs,stages):
            require(pid not in seen, 'duplicate PID');seen.add(pid)
            exits=list(re.finditer(re.escape(f'[task] {program} exit=')+r'([^\n]*)$',block,re.M))
            resumed=re.search(r'^'+re.escape(f'[shell] stage={stage} child={pid} exit={status}')+r'$',block,re.M)
            require(len(exits)==1 and exits[0].group(1)==status and resumed is not None and exits[0].start()<resumed.start(), 'task/stage ordering '+command)
    def has(i,value):require(value.rstrip('\n') in evidence[i].splitlines(), f'{phase} command {commands[i]} actual output {value}')
    if phase=='write-and-shutdown':
        for i,value in [(3,'hello[task] cat exit=0'),(4,'/work\n'),(5,'note.txt 5'),(8,'world[task] cat exit=0'),(10,'HELLO[task] cat exit=0'),(11,'bytes=5 lines=0'),(12,'world[task] cat exit=0'),(14,'/work/sub\n'),(16,'/work\n'),(18,'cat: open failed=-2'),(19,'/work\n'),(22,'/work\n'),(24,'[shell] exec failed=-21 (EISDIR)'),(36,'/saved/sub\n'),(38,'/saved\n')]:has(i,value)
        for i in [17,20]:has(i,'[shell] built-ins cannot run in pipelines or redirections')
        has(21,'[shell] usage: cd [PATH]')
    else:
        for i,value in [(0,'sub/ 0'),(2,'/saved/sub\n'),(3,'persistent-content[task] cat exit=0'),(5,'/saved\n'),(6,'sub/ 0')]:has(i,value)
    require(text.splitlines().count('RESULT shell session-complete')==1 and
            'RESULT shell session-complete' in evidence[-1].splitlines(), 'normal shutdown')

def main():
    build('shell');manifest=json.loads((ROOT/'build/fs-apps.manifest.json').read_text());require(manifest==list(NORMAL_FILE_PROGRAMS), 'exact normal manifest')
    image=ROOT/'build/test-directory-shell.img'
    subprocess.run([sys.executable,str(ROOT/'scripts/fs_image.py'),'--image',str(image),'--apps','build/fs-apps','--force'],check=True)
    hashes=[]
    for i,(phase,commands) in enumerate([('write-and-shutdown',FIRST),('read-after-restart',SECOND)],1):
        rules={'required':['RESULT shell session-complete'],'forbidden':['USER PANIC','KERNEL PANIC','[kfault]'],'timeout':180,'phase':phase}
        text=runner.boot('shell',rules,image,'\n'.join(commands)+'\n',f'-directory-boot{i}');verify(text,phase);hashes.append(runner.sha256_file(image))
    require(hashes[0]==hashes[1], 'read-only same-image restart changed disk')
    (ROOT/'build/directory-shell-persistence.json').write_text(json.dumps({'image':image.name,'sha256_after_each_boot':hashes,'manifest':manifest},indent=2))
    print('ordinary directory Shell and persistence verified')

if __name__=='__main__':main()
