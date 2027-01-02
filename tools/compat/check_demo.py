"""Build synthetic demo fixtures and compare C++/Rust adapters without Quake data."""
import argparse
from pathlib import Path
import struct
import gzip
import tempfile
import subprocess
import sys

def fixtures(directory):
    def i32(n): return struct.pack('<i',n)
    def f32(n): return struct.pack('<f',n)
    def string(s): return s.encode()+b'\0'
    def server(mvd):
        header = bytes([11])+i32(28)+i32(7)+string('qw')+(f32(0) if mvd else bytes([0]))+string('synthetic')+f32(1)*10
        return header + bytes([40,0])+i32(1)+string('\\name\\&cf00ana&r') + bytes([40,1])+i32(2)+string('\\name\\bia')
    def mvd(delta, tag, payload): return bytes([delta,tag])+i32(len(payload))+payload
    def packet(seq,payload): return i32(seq)+i32(0)+payload
    def qwd(t,kind,payload): return f32(t)+bytes([kind])+payload
    cmd=bytes([10,0,0,0])+f32(10)+f32(20)+f32(30)+struct.pack('<hhhBB',1,-2,3,3,7)+f32(10)+f32(20)+f32(30)
    initial=server(False)+bytes([3,0,100,9])+string('//demomark\n')
    first=packet(1,initial)
    second=packet(2,bytes([3,0,50,8,1])+string('ana rides bia\'s rocket\n'))
    finish=i32(-1)+bytes([2])+string('EndOfDemo')
    data=qwd(0,2,i32(2)+i32(1))+qwd(0,1,i32(len(first))+first)+qwd(.05,0,cmd)+qwd(.2,1,i32(len(second))+second)+qwd(.5,1,i32(len(finish))+finish)
    (directory/'fixture.qwd').write_bytes(data)
    (directory/'wide.qwd').write_bytes(data.replace(cmd,cmd[:24]+bytes(4)+cmd[24:],1))
    extensions=b'FTEX'+i32(1<<30)+b'MVD1'+i32(1<<10)
    stream=mvd(0,6,bytes([11])+extensions+server(True)[1:])+mvd(0,5,bytes([3,0,100]))+mvd(0,5|(1<<3),bytes([3,0,50]))
    stream+=mvd(0,6,bytes([8,3])+string('same'))*2
    stream+=mvd(50,6,bytes([3,0,90,9])+string('//demomark\n'))
    stream+=mvd(100,6,bytes([3,0,80]))+mvd(100,6,bytes([2])+string('EndOfDemo'))
    (directory/'fixture.mvd').write_bytes(stream)
    (directory/'.MVD').write_bytes(stream)
    (directory/'gzip.mvd').write_bytes(gzip.compress(stream,mtime=0))
    (directory/'cut.qwd').write_bytes(data[:3])
    (directory/'cut.mvd').write_bytes(stream[:1])
    source=(Path(__file__).resolve().parents[2]/'src/client/obituary.cpp').read_text()
    import re,json
    table=source[source.index('kLines[]'):];table=table[:table.index('};')]
    lines=[]
    for kind,before,after in re.findall(r'\{(By|Kills|Alone|Suicide|Mate|KillsMate),\s*("(?:\\.|[^"\\])*"),\s*("(?:\\.|[^"\\])*")',table):
        before,after=json.loads(before),json.loads(after)
        lines.append('ana'+before+('bia'+after if kind in ['By','Kills'] else ''))
    lines.extend(['not a death','ana rides bia\'s rocket!'])
    (directory/'deaths.txt').write_text('\n'.join(lines)+'\n',encoding='utf-8')

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference',type=Path,required=True);parser.add_argument('--candidate',type=Path,required=True)
    args=parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='qwnext-demo-compat-') as directory:
        fixtures(Path(directory))
        subprocess.run([sys.executable,str(Path(__file__).with_name('check_assets.py')),'--label','demos',
                        '--reference',str(args.reference.resolve()),'--candidate',str(args.candidate.resolve()),'--argument',directory],check=True)
if __name__=='__main__':main()
