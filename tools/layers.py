#!/usr/bin/env python3
"""A film about the renderer: one ride from the coast into the city, filmed once for every step of how a picture is built.
  WORK=folder tools/layers.py scout            the whole ride, finished picture, small, with its sound; also notes how far the eye is open in every frame
  WORK=folder tools/layers.py film draft|4k [layers]
  WORK=folder tools/layers.py words | sound | cut draft|4k out.mp4       lettering, music and slides (needs numpy, Blender's Python has it), and the edit
Every layer is the same run and the same camera (`way:` in film.rs), so the films fit onto each other to the pixel."""
import math,os,subprocess as sp,sys,time
from concurrent.futures import ThreadPoolExecutor
W=os.environ.get('WORK','target/layers');SHOT=os.environ.get('SHOT','target/release/afterglow-shot')
BAR=240/174;AT=52.90;END=33 # the ride starts there; 32 bars
sec=lambda b:(b-1)*BAR
# bar: angle around the car (180 is behind), height, distance, lens, aim height, aim sideways
STOPS=[(1,205,1.5,6.2,46,.7,0),(5,128,1.25,6.0,44,.65,0),(9,58,1.2,5.9,44,.65,0),(12.5,-15,1.25,6.2,44,.7,0),(14.6,-95,1.4,6.4,46,.7,0),(16.4,-172,1.35,6.6,50,.8,0),(18,-184,1.25,6.4,50,.8,0),
 (21,-203,.85,6.0,50,.75,0),(23,-180,1.2,6.4,52,.85,0),(25,-172,1.7,7.0,52,1.0,0),(29,-190,1.3,6.4,52,.9,0),(33,-180,2.9,8.6,50,1.3,0)]
WAY='way:'+'|'.join(','.join(f'{x:g}' for x in(round(sec(b),3),*v)) for b,*v in STOPS)
# layer of the renderer: first and last bar it is seen in
SHOWN={0:[(1,3),(23,33)],20:[(3,4.5)],21:[(4.5,5.75)],22:[(5.75,7)],23:[(7,8.5)],24:[(8.5,10)],30:[(10,12.25)],31:[(12.25,16.25)],32:[(16.25,19)],33:[(19,21)],34:[(21,23)]}
STACK=(25,29) # all of them at once
def run(out,layer,span,size,**more):
    e=dict(os.environ,PLAN='tools/runs/layers/ride.plan',CAM=WAY,LIGHT=f'{W}/light.txt',QUIET='1',**more)
    if layer:e['LAYER']=str(layer)
    if span:e['SPAN']=f'{span[0]:.4f},{span[1]:.4f}'
    r=sp.run([SHOT,out,'coast',f'{AT}',f'{sec(END):.4f}',size,'31','-','-','5'],env=e,capture_output=True,text=True);print((r.stdout.strip().splitlines() or [r.stderr[-900:]])[-1][:170],flush=True)

FPS=60;at=lambda b:round(sec(b)*FPS)
# order of the layers in the film: number in the renderer, bar it slides in, name, what it is
ORDER=[(20,3,'Triangles','A million and a half of them, nothing else'),(21,4.5,'Distance','How far away every pixel is'),(22,5.75,'Direction','Which way every surface faces'),
 (23,7,'Colour','Paint, asphalt and leaves before any light'),(24,8.5,'Material','Teal is glossy, gold is metal'),(30,10,'Sun','Direct light and the shadows it throws'),
 (31,12.25,'Sky and bounce','Light from the sky and off everything around'),(32,16.25,'Neon','Lamps and signs switch on'),(33,19,'Reflections','Traced across wet asphalt and paint'),
 (34,21,'Air','Haze, rain, smoke and spray'),(0,23,'Lens','Motion blur, glow, drops on the glass')]
SLIDE=.75 # bars a layer needs to slide across
PILE=[x for x in ORDER if x[0]!=30] # sheets of the finale, from the back
def words():
    import json
    os.makedirs(f'{W}/words',exist_ok=True);L=[];bars=lambda k:'<div class=s>'+''.join(f'<b class={"d" if j<k else "n" if j==k else "o"}></b>' for j in range(len(ORDER)))+'</div>'
    L.append(('open',1920,1080,'<div class=shade></div><div class=l><h2>One frame, taken apart</h2><p>Every step of the picture, filmed in the game&rsquo;s own engine</p></div>'))
    for k,(n,_,a,b) in enumerate(ORDER):
        L.append((f'l{n}',1920,1080,f'<div class=shade></div><div class=l>{bars(k)}<h2><i>{k+1:02}</i>{a}</h2><p>{b}</p></div>'))
        L.append((f'k{n}',900,90,f'<div class=k><i>{k+1:02}</i>{a}</div>'))
    L.append(('title',1920,1080,'<div class=t><h1>Afterglow</h1><p>All of it live, in a browser tab</p></div>'))
    json.dump([dict(out=os.path.abspath(f'{W}/words/{n}.png'),w=w,h=h,html=x) for n,w,h,x in L],open(f'{W}/words.json','w'));sp.run(['node','tools/pagecam/labels.mjs',f'{W}/words.json'],check=True)
    for n,w,h,_ in L:sp.run(['ffmpeg','-nostdin','-v','error','-y','-i',f'{W}/words/{n}.png','-f','rawvideo','-pix_fmt','rgba',f'{W}/words/{n}.raw'],check=True)
    open(f'{W}/words/white.raw','wb').write(b'\xff'*64);open(f'{W}/words/black.raw','wb').write(b'\0\0\0\xff'*16)
    return L
# --- a little geometry: matrices as lists of columns, x right, y up, the eye looks along -z ---
def mul(a,b):return[sum(a[k*4+r]*b[c*4+k] for k in range(4)) for c in range(4) for r in range(4)]
def move(x,y,z):return[1,0,0,0,0,1,0,0,0,0,1,0,x,y,z,1]
def size(x,y):return[x,0,0,0,0,y,0,0,0,0,1,0,0,0,0,1]
def turn_y(a):c,s=math.cos(a),math.sin(a);return[c,0,-s,0,0,1,0,0,s,0,c,0,0,0,0,1]
def turn_x(a):c,s=math.cos(a),math.sin(a);return[1,0,0,0,0,c,s,0,0,-s,c,0,0,0,0,1]
FLAT=[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1];ASPECT=16/9;LENS=1/math.tan(math.radians(15)) # at distance LENS a sheet two units high fills the picture exactly
def view(yaw,pitch,away,mid):
    p=[LENS/ASPECT,0,0,0,0,LENS,0,0,0,0,-1.0,-1,0,0,-.2,0];return mul(p,mul(move(0,0,-(LENS+away)),mul(turn_x(pitch),mul(turn_y(yaw),move(0,0,-mid)))))
def ease(a,b,x):x=min(1,max(0,(x-a)/(b-a)));return x*x*x*(x*(x*6-15)+10)
def linger(u):v=2*min(1,max(0,u))-1;return .5+.5*math.copysign(abs(v)**1.65,v) # quick at both ends, slow over the car in the middle
def script(q):
    w,h=(3840,2160) if q=='4k' else (1920,1080);o=[f'size {w} {h} {at(END)}'];D=f'{W}/{q}';first=lambda a:round(max(0,sec(a-.05))*FPS)
    for n,b,*_ in ORDER:o.append(f'film f{n} {D}/{n:02}-{b}.mp4 {first(b)} {w} {h}');o+= [f'film s{n} {D}/{n:02}-25.mp4 {first(25)} 1920 1080'] if n in[x[0] for x in PILE[:-1]] else []
    o.append(f'film f00 {D}/00-1.mp4 0 {w} {h}')
    for n,_,_,_ in ORDER:o+=[f'picture l{n} {W}/words/l{n}.raw 3840 2160',f'picture k{n} {W}/words/k{n}.raw 1800 180']
    o+=[f'picture open {W}/words/open.raw 3840 2160',f'picture title {W}/words/title.raw 3840 2160',f'picture white {W}/words/white.raw 4 4',f'picture black {W}/words/black.raw 4 4']
    def sheet(n,m=FLAT,light=1,alpha=1,edge=0,kind=0,border=0,fade=0):
        if alpha>.002:o.append(f'sheet {n} '+' '.join(f'{x:.6g}' for x in(*m,light,alpha,edge,kind,border,fade)))
    for g in range(at(END)):
        t=g/FPS/BAR+1;o.append('frame');now=[k for k,x in enumerate(ORDER) if t>=x[1]]
        k=now[-1] if now else -1
        if 25<=t<29:pile(t,sheet);continue
        # the picture itself: the layer before, and the one that slides over it
        name=lambda k:'f00' if k<0 else f'f{ORDER[k][0]}'
        if k<0:
            sheet('f00');sheet('open',alpha=ease(1.05,1.35,t))
        else:
            u=(t-ORDER[k][1])/SLIDE
            if u<1:
                sheet(name(k-1));sheet('open' if k==0 else f'l{ORDER[k-1][0]}');sheet(name(k),edge=linger(u),kind=1);sheet(f'l{ORDER[k][0]}',edge=linger(u),kind=2)
            else:sheet(name(k));sheet(f'l{ORDER[k][0]}',alpha=1-ease(24.75,25,t) if t<29 else 0)
        if t>=29:
            sheet('white',alpha=.42*math.exp(-(t-29)*BAR/.11));a=ease(30.75,31,t)
            sheet('black',alpha=.20*a);z=1+.03*(t-31)/2;sheet('title',mul(move(0,.24,0),size(z,z)),alpha=a);sheet('black',alpha=ease(32.35,32.98,t))
    p=f'{W}/{q}.txt';open(p,'w').write('\n'.join(o)+'\n');return p
def pile(t,sheet):
    """Bars 25 to 29: the picture steps back and turns out to be the front one of ten sheets; on every beat one of them comes forward, from the bare triangles to
    the lens; then they fall together again."""
    n=len(PILE);out=ease(25,26.1,t);back=ease(28.35,29,t);k=out*(1-back);gap=.50*k
    yaw=math.radians((-57+25*ease(25.6,28.6,t))*k);pitch=math.radians((13+9*math.sin((t-25)/4*math.pi))*k);mid=-gap*(n-1)*.52
    # with everything closed the eye stands exactly where the picture fills the frame
    cam=mul(move(.05*k,.03*k,0),view(yaw,pitch,(6.1-.7*ease(26,28.4,t))*k,mid))
    beat=(t-26)*4;S=size(ASPECT,1)
    for j,(l,_,_,_) in enumerate(PILE):
        up=max(0,1-abs(beat-j-.42)/.95);up=up*up*(3-2*up)*k
        front=j==n-1;z=-gap*(n-1-j);name=f'f{l}' if front else f's{l}'
        light=1 if front and k<.02 else 1-(.30*k)+.42*up;y=.30*up;m=mul(move(0,y,z),S)
        if k>.01:sheet(name,mul(cam,mul(move(0,-2.10-y,z),mul(size(1,-1),S))),light=light*.9,alpha=min(1,k*1.5),fade=.34)
        sheet(name,mul(cam,m),light=light,border=2.4*min(1,k*3))
    # the name of the sheet that is coming forward, large, in the empty corner above them
    j=int(beat) if beat>=0 else -1
    if 0<=j<n and t<28.75:
        u=beat-j;sheet(f'k{PILE[j][0]}',mul(move(-1+2*(92/1920)+.72-.05*math.exp(-u/.10),.80,0),size(.72,.72*(90/900)*ASPECT)),alpha=min(1,.5+u/.16) if j else ease(0,.3,u))
def sound():
    import numpy as np,wave
    sys.path.insert(0,'tools');import trailer as T
    R=48000;n=round(at(END)/FPS*R);T.AREA='2';T.SEED='7';bars=np.arange(n)/R/BAR+1;rng=np.random.default_rng(3)
    T.play(f'{W}/music.wav',END+1,MUSIC);m=T.wav(f'{W}/music.wav')[:n];m=np.pad(m,((0,n-len(m)),(0,0)))*(np.interp(bars,*LIFT)*.80)[:,None]
    car=T.wav(f'{W}/scout.mp4.wav')[:n];car=np.pad(car,((0,n-len(car)),(0,0)))*np.interp(bars,*LEVEL)[:,None];fx=np.zeros((n,2))
    def put(b,x,l=1,r=1):
        s=round(sec(b)*R);x=x[:n-s];fx[s:s+len(x),0]+=x*l;fx[s:s+len(x),1]+=x*r
    # the sound of a sheet sliding by: air whose pitch rises, crossing from left to right with the edge
    N=round(SLIDE*BAR*R);u=np.arange(N)/N;pos=np.array([linger(x) for x in u[::256]]);pos=np.interp(np.arange(N),np.arange(len(pos))*256,pos);speed=np.abs(np.gradient(pos))*N
    noise=np.fft.rfft(rng.standard_normal(N));f=np.fft.rfftfreq(N,1/R);air=np.zeros(N)
    for i,c in enumerate((350,700,1400,2800,5600)):air+=np.fft.irfft(noise*np.exp(-(np.log2(np.maximum(f,1)/c))**2/.18),N)*np.exp(-((pos*3.2+.4-i)/.95)**2)
    air/=np.abs(air).max();air*=(.25+.75*np.minimum(1,speed/2))*np.minimum(1,np.arange(N)/900)*np.minimum(1,(N-np.arange(N))/6000)
    for _,b,_,_ in ORDER:put(b,air*.20,np.cos(pos*np.pi/2),np.sin(pos*np.pi/2))
    def deep(loud,f0=34,f1=46,long=.55):k=np.arange(round(2.2*R))/R;return loud*np.sin(2*np.pi*np.cumsum(f0+f1*np.exp(-k/.07))/R)*np.exp(-k/long)*np.minimum(1,k/.004)
    for b,l in((3,.30),(17,.34),(25,.30),(29,.46)):put(b,deep(l))
    k=np.arange(round(.16*R))/R
    for j in range(len(PILE)):put(26+j/4,.10*(np.sin(2*np.pi*(520*2**(j/12))*k)+.4*np.sin(2*np.pi*(1040*2**(j/12))*k))*np.exp(-k/.030),.9-.05*j,.45+.05*j)
    o=m+car+fx;t=np.arange(n)/R;o*=np.interp(t,[0,.05,n/R-1.0,n/R],[0,1,1,0])[:,None]
    w=480;pk=np.abs(o).max(1);pk=np.pad(pk,(0,-len(pk)%w)).reshape(-1,w).max(1);need=np.minimum(1,.89/np.maximum(pk,1e-6));need=np.minimum.reduce([np.roll(need,i) for i in range(-4,5)]);need=np.convolve(np.pad(need,4,mode='edge'),np.ones(9)/9,'valid');o*=np.interp(np.arange(n),np.arange(len(need))*w+w/2,need)[:,None]
    db=lambda x:20*np.log10(np.sqrt((x**2).mean())+1e-9);print('sound: all %.1f dB, peak %.2f, held back %.1f dB; music %.1f, car %.1f, slides %.1f'%(db(o),np.abs(o).max(),20*np.log10(need.min()),db(m),db(car),db(fx)))
    x=wave.open(f'{W}/mix.wav','wb');x.setnchannels(2);x.setsampwidth(2);x.setframerate(R);x.writeframes((np.clip(o,-1,1)*32767).astype('<i2').tobytes());x.close()
# calm while the surfaces are shown, rising with the light, the drop where the neon comes on; a breath for the sheets, and the drop again when they fall together
MUSIC='1=0,3=0.2,5=0.3,7=0.5,10=0.6,12=0.7,17=1,25=0.2,27=0.6,29=1,33=0'
LIFT=([1,4,8,12,16.9,17,24.9,25,28.9,29,32,33],[2.0,1.7,1.45,1.3,1.15,1,1,1.6,1.3,1,1,1.4]);LEVEL=([1,3,16.8,17,24.9,25,26,28.9,29,33],[.75,.45,.45,.55,.55,.40,.15,.15,.6,.6])
if __name__=='__main__':
    os.makedirs(W,exist_ok=True)
    if sys.argv[1]=='scout':
        if os.path.exists(f'{W}/light.txt'):os.remove(f'{W}/light.txt')
        run(f'{W}/scout.mp4',0,None,'640x360',KEEPWAV='1')
    elif sys.argv[1]=='film':
        # every layer for as long as it is seen, a bar longer for the next one to slide over it, and all of them for the stack
        q=sys.argv[2];want=[int(x) for x in sys.argv[3:]] or list(SHOWN);os.makedirs(f'{W}/{q}',exist_ok=True);os.environ['RATE']='160M' if q=='4k' else '20M'
        jobs=[(k,a,b) for k in want for a,b in(SHOWN[k] if k in(0,30) else SHOWN[k]+[STACK])] # at night the sun gives nothing, so it has no sheet in the stack
        def one(j):k,a,b=j;run(f'{W}/{q}/{k:02}-{a}.mp4',k,(round(max(0,sec(a-.05))*60)/60,min(sec(END),sec(b+1.1 if (a,b)!=STACK else b+.05))),'3840x2160' if q=='4k' else '1920x1080')
        t=time.time()
        with ThreadPoolExecutor(int(os.environ.get('JOBS','4' if q=='draft' else '2'))) as p:list(p.map(one,jobs))
        print(f'{time.time()-t:.0f} s')
    elif sys.argv[1]=='words':words()
    elif sys.argv[1]=='sound':sound()
    elif sys.argv[1]=='cut':q=sys.argv[2];sp.run([os.path.join(os.path.dirname(SHOT),'layers'),script(q),sys.argv[3],f'{W}/mix.wav',*sys.argv[4:]],check=True)
