"""Minimal VT screen model and PTY driver for reference differentials.

This deliberately does not depend on pyte. It decodes the subset of VT that
Pi and the Rust port emit: printable grapheme clusters, SGR, CSI cursor and
erase operations, alternate screen, autowrap, OSC/APC/DCS skipping, and
terminal query replies. Cells keep canonical foreground/background/attribute
runs so captured screens can be compared exactly.

Used by tests/reference/extension-render-parity.py. Requires a host that
permits pty.openpty().
"""
import codecs
import fcntl
import os
import pty
import re
import select
import signal
import struct
import subprocess
import termios
import time
import unicodedata
from dataclasses import dataclass, field

def cluster_width(ch):
    if not ch: return 0
    if ch == '\t': return 3
    o=ord(ch[0])
    if o < 32 or 0x7f <= o < 0xa0: return 0
    if unicodedata.combining(ch[0]) or unicodedata.category(ch[0]) in ('Mn','Me'):
        return 0
    if 0xfe00 <= o <= 0xfe0f or 0x200d == o or o == 0x20e3: return 0
    if unicodedata.east_asian_width(ch[0]) in ('W','F'): return 2
    if 0x1f000 <= o <= 0x1faff or 0x2600 <= o <= 0x27bf: return 2
    return 1

@dataclass
class Cell:
    text: str = ' '
    fg: tuple = ('default',)
    bg: tuple = ('default',)
    attrs: frozenset = frozenset()
    def copy(self): return Cell(self.text,self.fg,self.bg,self.attrs)

@dataclass
class Run:
    start: int
    end: int
    fg: tuple
    bg: tuple
    attrs: frozenset

class Screen:
    def __init__(self,width,height):
        self.width=width; self.height=height; self.reset()
        self.history=[]
        self.decoder=codecs.getincrementaldecoder('utf-8')('replace')
        self.buf=''
        self.state='text'
        self.seq=''
        self.esc=''
        self.fg=('default',); self.bg=('default',); self.attrs=set()
        self.row=0; self.col=0; self.saved=(0,0); self.wrap=True; self.pending=False
        self.scroll_top=0; self.scroll_bottom=height-1
        self.alt=False
    def reset(self):
        self.grid=[[Cell() for _ in range(self.width)] for _ in range(self.height)]
        self.row=0; self.col=0
    def resize(self,width,height):
        grid=[[Cell() for _ in range(width)] for _ in range(height)]
        for y in range(min(height,self.height)):
            for x in range(min(width,self.width)):
                grid[y][x]=self.grid[y][x].copy()
        self.width=width; self.height=height; self.grid=grid
        self.row=min(self.row,height-1); self.col=min(self.col,width-1)
        self.scroll_top=0; self.scroll_bottom=height-1
    def style(self):
        return (self.fg,self.bg,frozenset(self.attrs))
    def blank(self):
        return Cell(' ',self.fg,self.bg,frozenset(self.attrs))
    def scroll_up(self,n=1):
        for _ in range(n):
            if self.alt:
                del self.grid[self.scroll_top]; self.grid.insert(self.scroll_bottom,self.blank_row())
            else:
                self.history.append([c.copy() for c in self.grid[self.scroll_top]])
                del self.grid[self.scroll_top]; self.grid.insert(self.scroll_bottom,self.blank_row())
    def scroll_down(self,n=1):
        for _ in range(n):
            del self.grid[self.scroll_bottom]; self.grid.insert(self.scroll_top,self.blank_row())
    def blank_row(self): return [Cell(' ',self.fg,self.bg,frozenset(self.attrs)) for _ in range(self.width)]
    def linefeed(self):
        if self.row==self.scroll_bottom: self.scroll_up()
        else: self.row=min(self.height-1,self.row+1)
        self.pending=False
    def put(self,ch):
        w=cluster_width(ch)
        prev=''
        x=self.col-1
        while x>=0 and not self.grid[self.row][x].text and self.grid[self.row][x].text!=' ':
            x-=1
        if x>=0: prev=self.grid[self.row][x].text
        if 0x1f1e6 <= ord(ch[0]) <= 0x1f1ff:
            if prev and (0x1f1e6 <= ord(prev[-1]) <= 0x1f1ff): w=0
        if w>0 and prev.endswith('\u200d'): w=0
        if w==0:
            # attach to previous cell
            x=self.col-1 if self.col>0 else 0
            while x>0 and self.grid[self.row][x].text=='': x-=1
            self.grid[self.row][x].text+=ch
            return
        if self.pending and self.wrap:
            self.col=0; self.linefeed(); self.pending=False
        if self.col + w > self.width:
            if self.wrap:
                self.col=0; self.linefeed()
            else:
                self.col=self.width-w
        cell=Cell(ch,self.fg,self.bg,frozenset(self.attrs))
        self.grid[self.row][self.col]=cell
        for k in range(1,w):
            if self.col+k<self.width: self.grid[self.row][self.col+k]=Cell('',self.fg,self.bg,frozenset(self.attrs))
        if self.col + w >= self.width:
            self.col=self.width-1; self.pending=self.wrap
        else:
            self.col+=w
    def sgr(self,params):
        vals=[int(x) if x else 0 for x in params.split(';')] if params else [0]
        i=0
        while i<len(vals):
            v=vals[i]
            if v==0: self.fg=('default',); self.bg=('default',); self.attrs.clear()
            elif v==1: self.attrs.add('bold')
            elif v==2: self.attrs.add('dim')
            elif v==3: self.attrs.add('italic')
            elif v==4: self.attrs.add('underline')
            elif v==5: self.attrs.add('blink')
            elif v==7: self.attrs.add('inverse')
            elif v==8: self.attrs.add('hidden')
            elif v==9: self.attrs.add('strike')
            elif v==22: self.attrs.discard('bold'); self.attrs.discard('dim')
            elif v==23: self.attrs.discard('italic')
            elif v==24: self.attrs.discard('underline')
            elif v==25: self.attrs.discard('blink')
            elif v==27: self.attrs.discard('inverse')
            elif v==28: self.attrs.discard('hidden')
            elif v==29: self.attrs.discard('strike')
            elif 30<=v<=37: self.fg=('idx',v-30)
            elif v==39: self.fg=('default',)
            elif 40<=v<=47: self.bg=('idx',v-40)
            elif v==49: self.bg=('default',)
            elif 90<=v<=97: self.fg=('idx',v-90+8)
            elif 100<=v<=107: self.bg=('idx',v-100+8)
            elif v in (38,48,58,59):
                which={38:'fg',48:'bg'}.get(v)
                if v==59: i+=1; continue
                if i+1<len(vals) and vals[i+1]==5 and i+2<len(vals):
                    color=('idx',vals[i+2]); i+=2
                elif i+1<len(vals) and vals[i+1]==2 and i+4<len(vals):
                    color=('rgb',vals[i+2],vals[i+3],vals[i+4]); i+=4
                else:
                    color=None; i+=1
                if which and color: setattr(self,which,color)
            i+=1
    def erase_line(self,mode):
        if mode==0:
            for x in range(self.col,self.width): self.grid[self.row][x]=self.blank()
        elif mode==1:
            for x in range(0,min(self.col+1,self.width)): self.grid[self.row][x]=self.blank()
        else:
            for x in range(self.width): self.grid[self.row][x]=self.blank()
    def erase_display(self,mode):
        if mode==2 or mode==3:
            for y in range(self.height): self.grid[y]=[self.blank() for _ in range(self.width)]
        elif mode==0:
            self.erase_line(0)
            for y in range(self.row+1,self.height): self.grid[y]=[self.blank() for _ in range(self.width)]
        elif mode==1:
            self.erase_line(1)
            for y in range(0,self.row): self.grid[y]=[self.blank() for _ in range(self.width)]
    def csi(self,seq,final):
        private=seq.startswith('?'); p=seq[1:] if private else seq
        if private and final in 'hl':
            modes=[int(x) for x in p.split(';') if x.isdigit()]
            for m in modes:
                if m==1049:
                    self.alt=(final=='h')
                    if final=='h': self.reset()
                    else: self.reset()
                if m==7: self.wrap=(final=='h')
            return
        if p.startswith('>') or p.startswith('=') or p.startswith('<'):
            return
        vals=[int(x) if x else 0 for x in p.split(';')] if p not in ('','?') else [0]
        first=vals[0]
        if final in 'Hf':
            r=(vals[0] or 1)-1; c=(vals[1] if len(vals)>1 and vals[1] else 1)-1
            self.row=max(0,min(self.height-1,r)); self.col=max(0,min(self.width-1,c)); self.pending=False
        elif final=='A': self.row=max(0,self.row-(first or 1)); self.pending=False
        elif final=='B': self.row=min(self.height-1,self.row+(first or 1)); self.pending=False
        elif final=='C': self.col=min(self.width-1,self.col+(first or 1)); self.pending=False
        elif final=='D': self.col=max(0,self.col-(first or 1)); self.pending=False
        elif final=='E': self.row=min(self.height-1,self.row+(first or 1)); self.col=0; self.pending=False
        elif final=='F': self.row=max(0,self.row-(first or 1)); self.col=0; self.pending=False
        elif final=='G': self.col=max(0,min(self.width-1,(first or 1)-1)); self.pending=False
        elif final=='d': self.row=max(0,min(self.height-1,(first or 1)-1)); self.pending=False
        elif final=='J': self.erase_display(first)
        elif final=='K': self.erase_line(first)
        elif final=='@':
            n=first or 1
            self.grid[self.row]=self.grid[self.row][:self.col]+[self.blank() for _ in range(n)]+self.grid[self.row][self.col:self.width-n]
        elif final=='P':
            n=first or 1
            self.grid[self.row]=self.grid[self.row][:self.col]+self.grid[self.row][self.col+n:self.width]+[self.blank() for _ in range(n)]
        elif final=='X':
            n=first or 1
            for x in range(self.col,min(self.width,self.col+n)): self.grid[self.row][x]=self.blank()
        elif final=='L':
            n=first or 1
            for _ in range(n): del self.grid[self.scroll_bottom]; self.grid.insert(self.row,self.blank_row())
        elif final=='M':
            n=first or 1
            for _ in range(n): del self.grid[self.row]; self.grid.insert(self.scroll_bottom,self.blank_row())
        elif final=='S':
            for _ in range(first or 1): self.scroll_up()
        elif final=='T':
            for _ in range(first or 1): self.scroll_down()
        elif final=='r':
            self.scroll_top=(vals[0]-1) if vals[0] else 0
            self.scroll_bottom=(vals[1]-1) if len(vals)>1 and vals[1] else self.height-1
            self.row=0; self.col=0
        elif final=='s': self.saved=(self.row,self.col)
        elif final=='u': self.row,self.col=self.saved
        elif final=='m': self.sgr(p)
        # ignore t, c, n, q, etc.
    def feed(self,data):
        text=self.decoder.decode(data)
        for ch in text:
            if self.state=='text':
                if ch=='\x1b': self.state='esc'
                elif ch=='\r': self.col=0; self.pending=False
                elif ch=='\n': self.linefeed()
                elif ch=='\b': self.col=max(0,self.col-1); self.pending=False
                elif ch=='\t': self.col=min(self.width-1,(self.col//8+1)*8)
                elif ch=='\x07': pass
                elif ch=='\x00': pass
                elif ch=='\x9b': self.state='csi'; self.seq=''
                else: self.put(ch)
            elif self.state=='esc':
                if ch=='[': self.state='csi'; self.seq=''
                elif ch==']': self.state='osc'; self.seq=''
                elif ch in ('P','_','^'): self.state='str'; self.seq=''
                elif ch=='7': self.saved=(self.row,self.col); self.state='text'
                elif ch=='8': self.row,self.col=self.saved; self.state='text'
                elif ch=='c': self.reset(); self.state='text'
                elif ch=='\\': self.state='text'
                else: self.state='text'
            elif self.state=='csi':
                if '@' <= ch <= '~':
                    self.csi(self.seq,ch); self.state='text'; self.seq=''
                elif ch=='\x1b': self.state='esc'
                else: self.seq+=ch
            elif self.state=='osc':
                if ch=='\x07': self.state='text'
                elif ch=='\x1b': self.state='osc_esc'
                else: self.seq+=ch
            elif self.state=='osc_esc':
                self.state='text' if ch=='\\' else 'osc'
            elif self.state=='str':
                if ch=='\x1b': self.state='str_esc'
            elif self.state=='str_esc':
                self.state='text' if ch=='\\' else 'str'
    def row_text(self,y):
        out=''
        for c in self.grid[y]:
            out+=c.text
        return out.rstrip()
    def row_runs(self,y):
        runs=[]; start=None; last=None
        for x,c in enumerate(self.grid[y]):
            key=(c.fg,c.bg,c.attrs)
            if key!=last:
                if start is not None: runs.append(Run(start,x,last[0],last[1],last[2]))
                start=x; last=key
        if start is not None: runs.append(Run(start,self.width,last[0],last[1],last[2]))
        # trim trailing default blanks
        while runs and runs[-1].start>=len(self.row_text(y)) and runs[-1].fg==('default',) and runs[-1].bg==('default',) and not runs[-1].attrs:
            runs.pop()
        return runs
    def snapshot(self):
        return [{'row':i+1,'text':self.row_text(i),'runs':[r.__dict__ for r in self.row_runs(i)]} for i in range(self.height)]
    def all_rows(self):
        hist=[self.row_from_cells(cells) for cells in self.history]
        return hist+self.snapshot()
    def row_text_from(self,cells):
        return ''.join(c.text for c in cells).rstrip()
    def row_from_cells(self,cells):
        runs=[]; start=None; last=None
        for x,c in enumerate(cells):
            key=(c.fg,c.bg,c.attrs)
            if key!=last:
                if start is not None: runs.append(Run(start,x,last[0],last[1],last[2]))
                start=x; last=key
        if start is not None: runs.append(Run(start,len(cells),last[0],last[1],last[2]))
        text=self.row_text_from(cells)
        while runs and runs[-1].start>=len(text) and runs[-1].fg==('default',) and runs[-1].bg==('default',) and not runs[-1].attrs:
            runs.pop()
        return {'text':text,'runs':[r.__dict__ for r in runs]}

class Pty:
    def __init__(self,exe,args,env,cwd,width=80,height=24):
        self.master,self.slave=pty.openpty()
        self.size(width,height)
        self.proc=subprocess.Popen([exe,*args],cwd=cwd,env=env,stdin=self.slave,stdout=self.slave,stderr=self.slave,close_fds=True)
        os.close(self.slave)
        self.width=width; self.height=height
        self.screen=Screen(width,height)
        self.raw=bytearray()
        self.chunks=[]
    def size(self,width,height):
        fcntl.ioctl(self.slave if not hasattr(self,'master') else self.master,termios.TIOCSWINSZ,struct.pack('HHHH',height,width,0,0))
        if hasattr(self,'screen'):
            self.width=width; self.height=height; self.screen.resize(width,height)

    def respond(self,data):
        out=b''
        if b'\x1b[c' in data:
            out+=b'\x1b[?1;2c'
        if b'\x1b[16t' in data:
            out+=b'\x1b[6;20;10t'
        if b'\x1b]10;?' in data:
            out+=b'\x1b]10;rgb:ffff/ffff/ffff\x07'
        if b'\x1b]11;?' in data:
            out+=b'\x1b]11;rgb:0000/0000/0000\x07'
        for m in re.finditer(rb'\x1b\]4;(\d+);\?',data):
            n=int(m.group(1)); c=(0,0,0) if n==0 else (255,255,255)
            out+=f'\x1b]4;{n};rgb:{c[0]:02x}{c[0]:02x}/{c[1]:02x}{c[1]:02x}/{c[2]:02x}{c[2]:02x}\x07'.encode()
        if b'\x1b[?u' in data:
            out+=b'\x1b[?0u'
        if out:
            try: os.write(self.master,out)
            except OSError: pass
    def read_some(self,timeout=0.1):
        if select.select([self.master],[],[],timeout)[0]:
            try: data=os.read(self.master,65536)
            except OSError: return False
            if not data: return False
            self.raw.extend(data); self.chunks.append((time.time(),data)); self.screen.feed(data)
            self.respond(data)
            return True
        return False
    def settle(self,quiet=0.35,timeout=15):
        start=time.time(); last=None
        while time.time()-start<timeout:
            if self.read_some(0.05):
                last=time.time()
            elif last is not None and time.time()-last>=quiet:
                return True
            elif last is None and time.time()-start>=timeout*0.8:
                return False
        return last is not None
    def send(self,data):
        os.write(self.master,data); time.sleep(0.05); return self.settle()
    def resize(self,width,height):
        self.size(width,height); self.screen.resize(width,height)
        try: os.kill(self.proc.pid, signal.SIGWINCH)
        except OSError: pass
        return self.settle()
    def close(self):
        try: self.proc.terminate(); self.proc.wait(timeout=2)
        except Exception:
            try: self.proc.kill(); self.proc.wait()
            except Exception: pass
        try: os.close(self.master)
        except Exception: pass

def base_env(root, extra=None):
    env=dict(os.environ,HOME=str(root),PI_CODING_AGENT_DIR=str(root),TERM='xterm-256color',COLORTERM='truecolor',PI_TRUE_COLOR='1',PI_OFFLINE='1',PI_SKIP_VERSION_CHECK='1')
    for k in ('TMUX','TMUX_PANE','TERM_PROGRAM','TERM_PROGRAM_VERSION','WT_SESSION','SSH_CONNECTION','SSH_CLIENT','SSH_TTY','NO_COLOR'): env.pop(k,None)
    bindir=os.path.join(str(root),'bin'); os.makedirs(bindir,exist_ok=True)
    fd=os.path.join(bindir,'fd'); open(fd,'w').write('#!/bin/sh\necho "fd 10.0.0"\n'); os.chmod(fd,0o755)
    env['PATH']=bindir+os.pathsep+env.get('PATH','')
    if extra: env.update(extra)
    return env

def diff_rows(a,b):
    out=[]
    for i in range(max(len(a),len(b))):
        ta=a[i]['text'] if i<len(a) else '<missing>'
        tb=b[i]['text'] if i<len(b) else '<missing>'
        if ta!=tb: out.append((i+1,ta,tb))
    return out

def cell_signature(row):
    return [(r['start'],r['end'],r['fg'],r['bg'],sorted(r['attrs'])) for r in row['runs']]
