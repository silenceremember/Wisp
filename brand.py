"""Rebuild the Windows and Wisp resources from the original artwork, Python stdlib."""
from pathlib import Path
import xml.etree.ElementTree as ET
import re,sys
ASSETS=Path(__file__).resolve().parent/'src'/'Wisp'/'brand'
def replace(p,b):
    if not p.is_file() or p.read_bytes()!=b:p.write_bytes(b)
def wordmark():
    # Directly encode GDI+ path points. No font substitution at fractional DPI.
    points=[]
    for path in ET.parse(ASSETS/'wisp-wordmark.svg').iter('{http://www.w3.org/2000/svg}path'):
        tokens=iter(re.findall(r'[a-zA-Z]|[-+]?(?:\d*\.?\d+)(?:[eE][-+]?\d+)?',path.attrib['d']))
        for cmd in tokens:
            if cmd in 'zZ':
                x,y,k=points[-1]
                points[-1]=(x,y,k|128)
                continue
            if cmd in 'MLC':
                for _ in range(3 if cmd=='C' else 1):
                    x,y=float(next(tokens)),float(next(tokens))
                    points.append((x,y,{'M':0,'L':1,'C':3}[cmd]))
            elif cmd in 'HV':
                if cmd=='H':x=float(next(tokens))
                else:y=float(next(tokens))
                points.append((x,y,1))
            else:raise ValueError(cmd)
    assert len(points)>60
    return ('// Generated from the original Wisp wordmark\n[\n'+''.join(f'    ({x}, {y}, {k}),\n' for x,y,k in points)+']\n').encode()
def generate(src):
    wr=src/'WinRust'
    sm=src/'Smooth/crates/shell'
    ico=(ASSETS/'wisp.ico').read_bytes()
    replace(wr/'app.ico',ico)
    replace(wr/'src/ui/wordmark.in',wordmark())
    replace(sm/'res/smooth.ico',ico)
    replace(sm/'res/wisp.png',(ASSETS/'app-icon.png').read_bytes())
if __name__=='__main__':generate(Path(sys.argv[1]))

