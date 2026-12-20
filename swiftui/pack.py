"""python pack.py <folder with the built libraries> assets/swift [arm64]: packs every library, Intel code
by default, with `arm64` the code for Apple's chips (into assets/swift/arm64)."""
import sys,struct,gzip,pathlib
src,out=map(pathlib.Path,sys.argv[1:3])
arm=sys.argv[3:]==['arm64']
cpu,head=(0x0100000c,b'\xcf\xfa\xed\xfe\x0c\x00\x00\x01\x00\x00\x00') if arm else (0x01000007,b'\xcf\xfa\xed\xfe\x07\x00\x00\x01')
if arm: out=out/'arm64'
out.mkdir(parents=True,exist_ok=True)
files=sorted(p for p in src.iterdir() if p.is_file() and (p.suffix=='.dylib' or p.name in('SwiftUI','Combine')))
for old in out.glob('*.gz'): old.unlink()
total=0
for p in files:
    b=p.read_bytes()
    if b[:4]==b'\xca\xfe\xba\xbe':
        for i in range(struct.unpack('>I',b[4:8])[0]):
            c,sub,o,s,_=struct.unpack('>5I',b[8+20*i:28+20*i])
            if c==cpu and (not arm or sub&0xff==0): b=b[o:o+s]; break
        else: raise SystemExit(f'{p.name}: Code fehlt')
    assert b[:len(head)]==head,p
    z=gzip.compress(b,9,mtime=0); (out/(p.name+'.gz')).write_bytes(z); total+=len(z)
print(len(files),'Bibliotheken,',total,'Bytes'); print(' '.join(f'"{p.name}"' for p in files))
