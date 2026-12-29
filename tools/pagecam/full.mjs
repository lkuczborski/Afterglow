// full.mjs OUT_DIR   presses the real keys and buttons for full screen in a windowless Chrome (dist served on 8123) and says what happened
import{open}from'./hc.mjs';
const out=process.argv[2],b=await open('http://localhost:8123/',[1280,720,1]),zz=ms=>new Promise(r=>setTimeout(r,ms));let bad=0;
const key=async(code,k,v)=>{for(const type of['keyDown','keyUp'])await b.tell('Input.dispatchKeyEvent',{type,code,key:k,windowsVirtualKeyCode:v,...(type=='keyDown'&&k.length==1?{text:k}:{})});await zz(900)};
const click=async sel=>{const[x,y]=await b.run(`const r=document.querySelector('${sel}').getBoundingClientRect();return[r.x+r.width/2,r.y+r.height/2]`);for(const type of['mousePressed','mouseReleased'])await b.tell('Input.dispatchMouseEvent',{type,x,y,button:'left',clickCount:1});await zz(900)};
const now=()=>b.run(`const c=document.getElementById('c');return{full:!!document.fullscreenElement,menu:!document.getElementById('menu').classList.contains('off'),garage:!document.getElementById('garage').hidden,label:document.getElementById('full').textContent.trim(),focus:document.activeElement.id||document.activeElement.tagName,canvas:[c.width,c.height],page:[innerWidth,innerHeight]}`);
const see=async(what,want)=>{const s=await now(),ok=Object.entries(want).every(([k,v])=>s[k]===v);if(!ok)bad++;console.log(ok?'ok  ':'BAD ',what,JSON.stringify(s))};
// Chrome refuses full screen to a page that is not in front.
await b.tell('Emulation.clearDeviceMetricsOverride');await b.tell('Page.bringToFront');await b.tell('Emulation.setFocusEmulationEnabled',{enabled:true});await zz(1200);
await see('start',{full:false,label:'Full screen'});
await key('KeyF','f',70);await see('F in the menu',{full:true,menu:true,label:'Leave full screen',focus:'go'});await b.pic(out+'/full-menu.png');
await key('KeyF','f',70);await see('F again',{full:false,label:'Full screen'});
await click('#full');await see('button',{full:true,menu:true,focus:'go'});
await key('Enter','Enter',13);await see('Enter drives, stays full',{full:true,menu:false,focus:'c'});
// a held accelerator must survive F: the car keeps gaining speed in both directions
const press=(type,code,k,v)=>b.tell('Input.dispatchKeyEvent',{type,code,key:k,windowsVirtualKeyCode:v}),speed=()=>b.run('return app.view()[8]');
await press('keyDown','ArrowUp','ArrowUp',38);await zz(700);const v0=await speed();await key('KeyF','f',70);const v1=await speed();await key('KeyF','f',70);const v2=await speed();await press('keyUp','ArrowUp','ArrowUp',38);await zz(900);const v3=await speed();
{const ok=v1>v0&&v2>v1&&v3<v2;if(!ok)bad++;console.log(ok?'ok  ':'BAD ','Up held through F twice, then let go',[v0,v1,v2,v3].map(x=>x.toFixed(1)).join(' '))}
await key('KeyF','f',70);await see('F while driving',{full:false,menu:false,focus:'c'});
await key('KeyF','f',70);await see('F while driving, back',{full:true,menu:false});await zz(1500);await b.pic(out+'/full-drive.png');
await b.run('document.getElementById("tools").style.display="flex"');await click('#tfull');await see('thumb button',{full:false,menu:false});
await b.run('location.reload()').catch(()=>{});await zz(1000);for(let i=0;i<80&&!await b.run('return !!window.app&&!document.getElementById("cars").disabled').catch(()=>false);i++)await zz(150);
await click('#cars');await zz(1500);await key('KeyF','f',70);await see('F in the garage',{full:true,garage:true});
await key('Escape','Escape',27);await see('Escape: the garage stays open',{garage:true});
await b.run('if(document.fullscreenElement)await document.exitFullscreen()');await zz(700);await key('Escape','Escape',27);await zz(900);await see('Escape in a window leaves the garage',{full:false,garage:false,menu:true});
await b.close();console.log(bad?bad+' wrong':'all right');process.exit(bad?1:0);
