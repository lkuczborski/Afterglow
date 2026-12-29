// labels.mjs LIST.json   pictures with lettering on nothing, for tools/layers.py: [{out,w,h,html}], sizes in page pixels, saved at twice that
import {spawn} from 'node:child_process';import {readFile,writeFile,mkdtemp,rm} from 'node:fs/promises';import {tmpdir} from 'node:os';import {join} from 'node:path';
const list=JSON.parse(await readFile(process.argv[2],'utf8')),font=(await readFile('web/afterglow.ttf')).toString('base64'),tmp=await mkdtemp(join(tmpdir(),'afterglow-n-'));
const css=`@font-face{font-family:A;src:url(data:font/ttf;base64,${font})}*{margin:0;box-sizing:border-box}body{position:relative;font-family:A;color:#fff;background:transparent;overflow:hidden;text-transform:uppercase}
.shade{position:absolute;left:0;bottom:0;width:1300px;height:520px;background:radial-gradient(ellipse 100% 100% at 0 100%,rgb(5 5 14/.80),rgb(5 5 14/.52) 38%,transparent 72%)}
.l{position:absolute;left:92px;bottom:78px}.l h2{font:400 82px/1 A;letter-spacing:.005em;text-shadow:0 2px 18px rgb(0 0 0/.5)}.l h2 i{font-style:normal;color:#ffb45c;margin-right:.42em}
.l p{font-size:28px;letter-spacing:.055em;margin-top:18px;color:#fff;text-shadow:0 1px 10px rgb(0 0 0/.7)}
.s{display:flex;gap:9px;margin-bottom:30px}.s b{width:44px;height:9px;transform:skewX(-18deg);background:rgb(255 255 255/.26)}.s b.d{background:#ffb45c}.s b.n{background:#fff;box-shadow:0 0 16px rgb(255 190 120/.9)}
.k{position:absolute;inset:0;display:flex;align-items:center;font-size:58px;letter-spacing:.02em;white-space:nowrap}.k i{font-style:normal;color:#ffb45c;margin-right:.45em}
.t{position:absolute;left:0;right:0;top:372px;text-align:center}.t h1{display:inline-block;font:400 226px/1 A;letter-spacing:-.01em;padding:0 .12em;background:linear-gradient(176deg,#fff5e6 30%,#ffb45c 74%,#ff6a5c);-webkit-background-clip:text;color:transparent;filter:drop-shadow(0 6px 34px rgb(255 120 60/.45))}
.t p{margin-top:26px;font-size:38px;letter-spacing:.07em;text-shadow:0 2px 16px rgb(0 0 0/.8)}`;
const shoot=(x,i)=>new Promise(async(ok,no)=>{const h=join(tmp,i+'.html');await writeFile(h,`<meta charset=utf-8><style>${css}body{width:${x.w}px;height:${x.h}px}</style>${x.html}`);
  spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',['--headless=new','--no-first-run','--hide-scrollbars','--force-device-scale-factor=2',`--window-size=${x.w},${x.h}`,'--default-background-color=00000000',`--user-data-dir=${tmp}/p${i%4}`,`--screenshot=${x.out}`,'file://'+h],{stdio:'ignore'}).on('exit',c=>c?no(Error(x.out)):ok())});
await Promise.all([0,1,2,3].map(async k=>{for(let i=k;i<list.length;i+=4)await shoot(list[i],i)}));
await rm(tmp,{recursive:true,force:true,maxRetries:5,retryDelay:200});
