"""px.py <out-prefix> file.ans... : draw captured terminal screens to PNG sheets and measure the cell grid."""
import re,sys,unicodedata,os
from PIL import Image,ImageDraw,ImageFont
BASE=[(0,0,0),(205,49,49),(13,188,121),(229,229,16),(36,114,200),(188,63,188),(17,168,205),(229,229,229),(102,102,102),(241,76,76),(35,209,139),(245,245,67),(59,142,234),(214,112,214),(41,184,219),(255,255,255)]
def c256(n):
    if n<16:return BASE[n]
    if n>231:v=8+(n-232)*10;return(v,v,v)
    n-=16;f=lambda x:0 if x==0 else 55+40*x
    return f(n//36),f(n//6%6),f(n%6)
def width(ch): return 0 if unicodedata.combining(ch) or ch=='\ufe0f' else 2 if unicodedata.east_asian_width(ch) in'WF' else 1
def parse(text):
    rows=[];fg=bg=None;bold=dim=rev=False
    for line in text.split('\n'):
        row=[];line=re.sub(r'\x1b\]8;[^\x1b\x07]*(?:\x1b\\|\x07)','',line)
        for m in re.finditer(r'\x1b\[([\d;:]*)m|\x1b[()][A-Z0-9]|[\x0e\x0f]|(.)',line):
            if m.group(1) is not None:
                p=[int(x or 0) for x in re.split('[;:]',m.group(1))];i=0
                while i<len(p):
                    n=p[i]
                    if n==0:fg=bg=None;bold=dim=rev=False
                    elif n==1:bold=True
                    elif n==2:dim=True
                    elif n==22:bold=dim=False
                    elif n==7:rev=True
                    elif n==27:rev=False
                    elif n in(38,48):
                        if p[i+1]==2:v=tuple(p[i+2:i+5]);i+=4
                        else:v=c256(p[i+2]);i+=2
                        if n==38:fg=v
                        else:bg=v
                    elif n==39:fg=None
                    elif n==49:bg=None
                    elif 30<=n<38:fg=BASE[n-30]
                    elif 90<=n<98:fg=BASE[n-82]
                    elif 40<=n<48:bg=BASE[n-40]
                    elif 100<=n<108:bg=BASE[n-92]
                    i+=1
            elif m.group(2):
                f,b=fg or(204,204,204),bg or(16,16,16)
                if rev:f,b=b,f
                if dim:f=tuple((x*6+y*4)//10 for x,y in zip(f,b))
                w=width(m.group(2))
                if w: row.append((m.group(2),f,b,bold)); row+= [('',f,b,bold)]*(w-1)
        rows.append(row)
    while rows and not rows[-1]:rows.pop()
    return rows
def lum(c):
    f=lambda v:(v/255/12.92 if v/255<=.03928 else((v/255+.055)/1.055)**2.4)
    return .2126*f(c[0])+.7152*f(c[1])+.0722*f(c[2])
def contrast(a,b):x,y=sorted((lum(a),lum(b)),reverse=True);return(x+.05)/(y+.05)
def audit(name,rows,W):
    out=[];s=[''.join(c[0] or' ' for c in r).ljust(W) for r in rows]
    for y,l in enumerate(s):
        if len(l.rstrip())>W: out.append(f'row {y+1} is {len(l.rstrip())} wide, screen {W}')
    top=[(y,l.index('╭'),l.rindex('╮')) for y,l in enumerate(s) if '╭' in l and '╮' in l]
    for y,a,b in top:
        end=next((k for k in range(y+1,len(s)) if len(s[k])>b and s[k][a]=='╰'),None)
        if end is None: out.append(f'box at row {y+1} has no bottom'); continue
        if abs(a-(W-1-b))>1: out.append(f'box margins left {a} right {W-1-b}')
        for k in range(y+1,end):
            if s[k][a] not in'│├' or s[k][b] not in'│┤': out.append(f'box edge broken at row {k+1}: {s[k][a]!r} {s[k][b]!r}')
        for k in range(y+1,end):
            if s[k][a]=='│' and (s[k][a+1]!=' ' or s[k][b-1]!=' ') : out.append(f'text touches the border, row {k+1}')
        out.append(f'box x{a} y{y+1} w{b-a+1} h{end-y+1}')
    low={}
    for y,r in enumerate(rows):
        for ch,f,b,_ in r:
            if ch.strip() and ch not in'─│╭╮╰╯├┤━' and contrast(f,b)<4.5: low.setdefault((f,b),[y+1,'']) [1]+=ch
    for(f,b),(y,t) in low.items(): out.append(f'contrast {contrast(f,b):.1f} row {y}: {t[:40]!r}')
    for y,l in enumerate(s):
        for w in re.findall(r'\S*\s?\S*…',l): out.append(f'cut row {y+1}: {w!r}')
    return out
CW,CH=9,19;F=ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf',15);FB=ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf',15)
def draw(rows,W):
    im=Image.new('RGB',(W*CW,max(len(rows),4)*CH),(16,16,16));d=ImageDraw.Draw(im)
    for y,r in enumerate(rows):
        for x,(ch,f,b,bo) in enumerate(r):
            d.rectangle((x*CW,y*CH,x*CW+CW-1,y*CH+CH-1),fill=b)
        for x,(ch,f,b,bo) in enumerate(r):
            q={'▀':(0,0,CW,9),'▄':(0,9,CW,CH),'▐':(5,0,CW,CH),'▌':(0,0,4,CH),'█':(0,0,CW,CH),'╹':(3,3,6,10),'╻':(3,9,6,16),'╴':(1,8,8,11)}.get(ch)
            if q: d.rectangle((x*CW+q[0],y*CH+q[1],x*CW+q[2]-1,y*CH+q[3]-1),fill=f)
            elif ch.strip(): d.text((x*CW,y*CH+1),ch,font=FB if bo else F,fill=f)
    return im
if __name__=='__main__':
    ims=[]
    for p in sys.argv[2:]:
        rows=parse(open(p).read());W=max([len(r) for r in rows]+[20]);W=next((w for w in(60,80,100,120) if w>=W),W)
        n=os.path.basename(p)[:-4];ims.append((n,draw(rows,W)))
        print('##',n);[print('  ',l) for l in audit(n,rows,W)]
    cols=2 if len(ims)>1 else 1;H=[];
    for i in range(0,len(ims),cols):H.append(max(a.height for _,a in ims[i:i+cols])+26)
    cw=max(a.width for _,a in ims)+12;S=Image.new('RGB',(cw*cols,sum(H)),(70,70,90));d=ImageDraw.Draw(S);y=0
    for i in range(0,len(ims),cols):
        for j,(n,a) in enumerate(ims[i:i+cols]):d.text((j*cw+6,y+4),n,font=F,fill=(255,255,255));S.paste(a,(j*cw+4,y+24))
        y+=H[i//cols]
    S.save(sys.argv[1]+'.png')
