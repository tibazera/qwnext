# fakeqtv.py FILE.mvd [PORT] [drop=SECONDS stall=AT:LEN]: one viewer at a time, the demo in real time
import sys,gzip,socket,struct,time
d=open(sys.argv[1],'rb').read(); d=gzip.decompress(d) if d[:2]==b'\x1f\x8b' else d
port=int(sys.argv[2]); o=dict(x.split('=') for x in sys.argv[3:]); drop=float(o.get('drop','1e9')); sa,sl=map(float,o.get('stall','1e9:0').split(':'))
recs=[];p=0;t=0
while p+2<=len(d):
    t+=d[p]/1000; ty=d[p+1]&7; a=p+2
    if ty==2:a+=8
    else:
        if ty==3:a+=4
        a+=4+struct.unpack_from('<I',d,a)[0]
    recs.append((t,p,a)); p=a
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); s.bind(('127.0.0.1',port)); s.listen(1); s.settimeout(60)
c,_=s.accept(); q=b''
while b'\n\n' not in q: q+=c.recv(999)
print(q,flush=True); q=b''; c.sendall(b'QTVSV 1\nBEGIN: test\n\n'); z=time.time()
try:
    for t,a,b in recs:
        if t>drop: break
        w=z+t+(sl if t>sa else 0)-time.time()
        if w>0: time.sleep(w)
        c.sendall(d[a:b])
        try:q+=c.recv(999,socket.MSG_DONTWAIT) if hasattr(socket,'MSG_DONTWAIT') else b''
        except BlockingIOError: pass
        while len(q)>3 and len(q)>=(n:=struct.unpack_from('<H',q)[0]):  # chat of the viewer: said back as a proxy does
            m,q=q[3:n-1],q[n:]; print(m,flush=True); w,_,x=m.partition(b' ')
            x=bytes([8,3])+b'#0:qtv_'+w+b':#7:viewer: '+x.strip(b'"')+b'\n\0'; c.sendall(bytes([0,6])+struct.pack('<I',len(x))+x)
except OSError as e: print('gone',e)
c.close()
