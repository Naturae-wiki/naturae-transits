import json, pathlib
here = pathlib.Path(__file__).parent
data = json.load(open(here / 'data.json'))
# mark.svg is a copy of assets/img/mark.svg from the Naturae wiki repository.
mark = open(here / 'mark.svg').read()
mark = mark.replace('<svg ', '<svg style="position:absolute;width:0;height:0" ', 1)

html = r'''<!doctype html><html lang="en"><head><meta charset="utf-8">
<link href="https://fonts.googleapis.com/css2?family=Newsreader:ital,opsz,wght@0,6..72,300..600;1,6..72,300..600&family=Hanken+Grotesk:wght@400;500;600&family=JetBrains+Mono:wght@400;500&display=swap" rel="stylesheet">
<style>
*{box-sizing:border-box;margin:0}
body{background:#1b1f27;font-family:'Hanken Grotesk',system-ui,sans-serif;padding:60px;display:flex;flex-direction:column;gap:90px;align-items:center}
.shot{padding:70px;border-radius:0}
.night{--bg:#0a1626;--text:#e9eef6;--strong:#f3f6fb;--soft:#aebdd3;--muted:#9fb0c8;--faint:#8fa3c2;--accent:#F2B66D;--blue:#5AA9FF;--card:rgba(255,255,255,.04);--border:rgba(255,255,255,.09);--rule:rgba(233,238,246,.14);--btn:#f8f4ec;--btnt:#2b2724;--dot:#c8d6ec;--pill:rgba(255,255,255,.07)}
.day{--bg:#f8f4ec;--text:#2b2724;--strong:#2b2724;--soft:#5d564f;--muted:#6f675e;--faint:#8a8178;--accent:#8C3B2E;--blue:#1D6FD8;--card:rgba(255,255,255,.6);--border:rgba(43,39,36,.10);--rule:rgba(43,39,36,.16);--btn:#2b2724;--btnt:#f8f4ec;--dot:#5d564f;--pill:rgba(43,39,36,.06)}
.desk-night{background:linear-gradient(180deg,#071a38 0%,#0c2a55 45%,#14477a 100%)}
.desk-day{background:linear-gradient(180deg,#e4ecf2 0%,#dbe6ee 45%,#c3d8e2 100%)}
.win{background:var(--bg);color:var(--text);border-radius:14px;overflow:hidden;box-shadow:0 40px 90px rgba(0,0,0,.45),0 0 0 1px rgba(255,255,255,.08);position:relative}
.bar{height:44px;display:flex;align-items:center;padding:0 16px;gap:8px;position:relative}
.bar i{width:12px;height:12px;border-radius:50%;display:block}
.bar i:nth-child(1){background:#ff5f57}.bar i:nth-child(2){background:#febc2e}.bar i:nth-child(3){background:#28c840}
.bar .t{position:absolute;left:0;right:0;text-align:center;font-size:13px;color:var(--muted);font-weight:500;pointer-events:none}
.mono{font-family:'JetBrains Mono',monospace}
.serif{font-family:'Newsreader',serif}
.eyebrow{font-family:'JetBrains Mono',monospace;font-size:11px;letter-spacing:.14em;text-transform:uppercase;color:var(--faint)}
.btn{background:var(--btn);color:var(--btnt);border:0;border-radius:999px;padding:10px 20px;font:500 14px 'Hanken Grotesk';display:inline-flex;gap:8px;align-items:center}
.ghost{background:transparent;color:var(--strong);border:1px solid var(--border);border-radius:999px;padding:9px 18px;font:500 14px 'Hanken Grotesk'}
.card{background:var(--card);border:1px solid var(--border);border-radius:16px}
.brand{display:flex;align-items:center;gap:10px;font-family:'Newsreader',serif;font-size:21px;color:var(--strong)}
.brand svg{width:26px;height:26px;color:var(--accent)}
.live{display:inline-flex;align-items:center;gap:8px;font-size:13px;color:var(--soft)}
.live b{width:8px;height:8px;border-radius:50%;background:#58d68d;box-shadow:0 0 0 4px rgba(88,214,141,.18)}
.note{font-size:12.5px;color:var(--faint);line-height:1.45}
h2.cap{color:#cfd6e2;font:500 15px 'Hanken Grotesk';letter-spacing:.02em;margin-bottom:-60px}

/* A */
#A .win{width:1180px;height:760px;display:grid;grid-template-columns:250px 1fr;grid-template-rows:44px 1fr}
#A .bar{grid-column:1/3}
#A .side{border-right:1px solid var(--rule);padding:14px 22px 22px;display:flex;flex-direction:column;gap:26px}
#A .nav{display:flex;flex-direction:column;gap:2px;font-size:14.5px;color:var(--soft)}
#A .nav span{padding:9px 12px;border-radius:10px}
#A .nav .on{background:var(--pill);color:var(--strong)}
#A .acct{margin-top:auto;display:flex;gap:10px;align-items:center;font-size:13.5px;color:var(--soft)}
#A .acct em{width:30px;height:30px;border-radius:50%;background:linear-gradient(135deg,#F2B66D,#8C3B2E);display:block}
#A .main{padding:10px 34px 28px;display:flex;flex-direction:column;gap:18px;min-width:0}
#A .head{display:flex;align-items:flex-end;justify-content:space-between}
#A h1{font:400 40px/1.1 'Newsreader',serif;color:var(--strong);letter-spacing:-.01em}
#A h1 i{color:var(--accent);font-style:italic}
#A .sub{color:var(--soft);font-size:15px;margin-top:6px}
#A .plot{padding:20px 22px 12px;flex:1;display:flex;flex-direction:column;min-height:0}
#A .plot .top{display:flex;justify-content:space-between;align-items:center;margin-bottom:6px}
#A .steps{display:flex;gap:18px;font-size:12.5px;color:var(--faint)}
#A .steps span{display:flex;gap:7px;align-items:center}
#A .steps span::before{content:"";width:7px;height:7px;border-radius:50%;background:var(--border)}
#A .steps .done{color:var(--soft)}#A .steps .done::before{background:var(--blue)}
#A .steps .now{color:var(--strong)}#A .steps .now::before{background:var(--accent);box-shadow:0 0 0 4px rgba(242,182,109,.2)}
#A .row{display:grid;grid-template-columns:1.15fr 1fr 1fr 1fr;gap:14px}
#A .stat{padding:16px 18px}
#A .stat .v{font:400 30px 'Newsreader',serif;color:var(--strong);margin-top:6px}
#A .stat .v small{font:400 13px 'Hanken Grotesk';color:var(--faint);margin-left:6px}
#A .fold{padding:12px 16px 8px;display:flex;gap:12px;align-items:center}
#A .fold div{flex:none;width:150px}

/* B */
#B .win{width:1040px;height:740px}
#B .body{padding:18px 56px 0;display:grid;grid-template-columns:1fr 330px;gap:48px}
#B .topline{display:flex;justify-content:space-between;align-items:center;padding:6px 56px 0}
#B h1{font:400 46px/1.08 'Newsreader',serif;letter-spacing:-.015em;margin:26px 0 12px}
#B h1 i{color:var(--accent)}
#B p.lede{font-size:16.5px;line-height:1.55;color:var(--soft);max-width:54ch}
#B .fig{margin-top:22px;border-top:1px solid var(--rule);border-bottom:1px solid var(--rule);padding:14px 0 6px}
#B .figcap{font:italic 400 14.5px 'Newsreader',serif;color:var(--muted);margin-top:4px;padding-bottom:10px}
#B .log{display:flex;flex-direction:column}
#B .log .it{display:grid;grid-template-columns:1fr auto;gap:2px 12px;padding:11px 0;border-bottom:1px solid var(--rule);font-size:14px}
#B .log .it b{font-weight:500;color:var(--strong)}
#B .log .it span{color:var(--muted);font-size:12.5px}
#B .log .it u{text-decoration:none;font-family:'JetBrains Mono',monospace;font-size:11.5px;color:var(--faint);align-self:center;grid-row:1/3;grid-column:2}
#B .tot{display:flex;gap:28px;margin:18px 0 6px}
#B .tot div{font:400 30px 'Newsreader',serif}
#B .tot small{display:block;font:400 12px 'Hanken Grotesk';color:var(--muted);margin-top:2px}
#B .foot{position:absolute;left:56px;right:56px;bottom:22px;display:flex;justify-content:space-between;align-items:center}

/* C */
#C .stage{width:760px;height:640px;position:relative;border-radius:14px;overflow:hidden;background:linear-gradient(180deg,#071a38 0%,#0c2a55 45%,#14477a 100%)}
#C .menubar{height:30px;background:rgba(10,22,38,.55);backdrop-filter:blur(20px);display:flex;justify-content:flex-end;align-items:center;gap:18px;padding:0 16px;color:#e9eef6;font-size:13px}
#C .menubar svg{width:17px;height:17px;color:#F2B66D}
#C .menubar .sel{background:rgba(255,255,255,.16);border-radius:6px;padding:3px 7px;display:flex}
#C .pop{position:absolute;top:38px;right:92px;width:380px;border-radius:16px;background:rgba(10,22,38,.92);color:var(--text);box-shadow:0 30px 70px rgba(0,0,0,.5),0 0 0 1px rgba(255,255,255,.1);padding:18px 18px 14px;display:flex;flex-direction:column;gap:14px}
#C .pop h3{font:400 24px/1.15 'Newsreader',serif;color:var(--strong)}
#C .pop h3 i{color:var(--accent)}
#C .mini{padding:10px 12px 4px}
#C .kv{display:grid;grid-template-columns:1fr 1fr 1fr;gap:8px}
#C .kv div{padding:10px 12px}
#C .kv b{display:block;font:400 22px 'Newsreader',serif;color:var(--strong)}
#C .kv span{font-size:11.5px;color:var(--faint)}
#C .acts{display:flex;justify-content:space-between;align-items:center;border-top:1px solid var(--rule);padding-top:12px}
svg text{font-family:'JetBrains Mono',monospace}
</style></head><body>
__MARK__

<h2 class="cap">A — Observatory: full window, night</h2>
<div class="shot desk-night" id="A"><div class="win night">
  <div class="bar"><i></i><i></i><i></i><span class="t">Naturae</span></div>
  <aside class="side">
    <div class="brand"><svg viewBox="0 0 64 64"><use href="#galaxy"/></svg>Naturae</div>
    <nav class="nav"><span class="on">Tonight</span><span>My stars</span><span>Signals</span><span>This computer</span></nav>
    <div class="card" style="padding:14px 16px">
      <div class="eyebrow">Campaign</div>
      <div style="font-size:14.5px;color:var(--strong);margin:6px 0 4px">Known planets, test 1</div>
      <div class="note">Experimental. A signal here is not a planet.</div>
    </div>
    <div class="acct"><em></em><div><div style="color:var(--strong)">Your account</div><div style="font-size:12px;color:var(--faint)">MacBook · connected</div></div></div>
  </aside>
  <main class="main">
    <div class="head">
      <div><div class="eyebrow">Now searching</div><h1>π Mensae <i>·</i> TIC 261136679</h1><div class="sub">TESS sector 1 · 18,259 measurements over 27.9 days</div></div>
      <div style="display:flex;gap:10px;align-items:center"><span class="live"><b></b>Working</span><button class="ghost">Pause</button></div>
    </div>
    <div class="card plot">
      <div class="top"><div class="eyebrow">Brightness of the star</div>
        <div class="steps"><span class="done">Downloaded</span><span class="done">Cleaned</span><span class="now">Searching periods</span><span>Checking</span><span>Sent</span></div></div>
      <svg id="a-full" viewBox="0 0 860 392" style="width:100%;flex:1"></svg>
    </div>
    <div class="row">
      <div class="card fold"><div><div class="eyebrow">Best match</div><div style="font:400 24px 'Newsreader',serif;color:var(--strong);margin-top:6px">6.27 days</div><div class="note">dips line up</div></div><svg id="a-fold" viewBox="0 0 220 96" style="flex:1;height:96px"></svg></div>
      <div class="card stat"><div class="eyebrow">Stars tonight</div><div class="v">12</div></div>
      <div class="card stat"><div class="eyebrow">All time</div><div class="v">348<small>stars</small></div></div>
      <div class="card stat"><div class="eyebrow">Agreement</div><div class="v">100<small>%</small></div></div>
    </div>
  </main>
</div></div>

<h2 class="cap">B — Notebook: calm, editorial, day</h2>
<div class="shot desk-day" id="B"><div class="win day">
  <div class="bar"><i></i><i></i><i></i><span class="t">Naturae</span></div>
  <div class="topline"><div class="brand"><svg viewBox="0 0 64 64"><use href="#galaxy"/></svg>Naturae</div><span class="live"><b></b>Working quietly · 4 of 8 cores</span></div>
  <div class="body">
    <section>
      <h1>Tonight this Mac is looking at <i>π Mensae</i>.</h1>
      <p class="lede">It reads 27.9 days of brightness measured by the TESS telescope, and looks for small dips that come back at a steady pace, as a planet passing in front of its star would make.</p>
      <div class="fig"><svg id="b-full" viewBox="0 0 560 190" style="width:100%"></svg></div>
      <div class="figcap">Fig. 1 — Brightness of TIC 261136679 in sector 1. Marks show where a 6.27-day pattern would dip.</div>
    </section>
    <aside>
      <div class="eyebrow">Your contribution</div>
      <div class="tot"><div>12<small>stars tonight</small></div><div>348<small>all time</small></div></div>
      <div class="eyebrow" style="margin-top:22px;margin-bottom:4px">Earlier tonight</div>
      <div class="log">
        <div class="it"><b>TIC 38846515</b><u>02:14</u><span>nothing periodic</span></div>
        <div class="it"><b>TIC 149603524</b><u>01:52</u><span>one signal · sent for checking</span></div>
        <div class="it"><b>TIC 231663901</b><u>01:31</u><span>nothing periodic</span></div>
        <div class="it"><b>TIC 100100827</b><u>01:09</u><span>two copies agreed</span></div>
        <div class="it"><b>TIC 422655579</b><u>00:47</u><span>nothing periodic</span></div>
      </div>
    </aside>
  </div>
  <div class="foot"><span class="note">Experimental campaign. A signal is not a planet until people have checked it.</span><span style="display:flex;gap:10px"><button class="ghost">Pause</button><button class="btn">Open on naturae.wiki</button></span></div>
</div></div>

<h2 class="cap">C — Menu bar: small panel, stays out of the way</h2>
<div class="shot" id="C" style="background:#1b1f27"><div class="stage night">
  <div class="menubar"><span class="sel"><svg viewBox="0 0 64 64"><use href="#galaxy"/></svg></span><span>Wi-Fi</span><span>100%</span><span>Thu 02:36</span></div>
  <div class="pop">
    <div style="display:flex;justify-content:space-between;align-items:center"><div class="brand" style="font-size:18px"><svg viewBox="0 0 64 64" style="width:22px;height:22px"><use href="#galaxy"/></svg>Naturae</div><span class="live"><b></b>Working</span></div>
    <div><div class="eyebrow">Now searching</div><h3>π Mensae <i>·</i> sector 1</h3></div>
    <div class="card mini"><svg id="c-full" viewBox="0 0 340 110" style="width:100%"></svg></div>
    <div class="kv"><div class="card"><b>12</b><span>tonight</span></div><div class="card"><b>348</b><span>all time</span></div><div class="card"><b>4/8</b><span>cores</span></div></div>
    <div class="note">Experimental campaign. A signal is not a planet.</div>
    <div class="acts"><button class="ghost" style="padding:7px 14px;font-size:13px">Pause</button><span style="font-size:13px;color:var(--soft)">Open window ›</span></div>
  </div>
</div></div>

<script>
const D = __DATA__;
function plot(id, pts, o){
  const s=document.getElementById(id), vb=s.viewBox.baseVal, W=vb.width, H=vb.height;
  const pad=o.pad||{l:8,r:8,t:10,b:22};
  const xs=pts.map(p=>p[0]), ys=pts.map(p=>p[1]);
  const x0=Math.min(...xs), x1=Math.max(...xs), y0=o.ymin??Math.min(...ys), y1=o.ymax??Math.max(...ys);
  const X=v=>pad.l+(v-x0)/(x1-x0)*(W-pad.l-pad.r), Y=v=>pad.t+(1-(v-y0)/(y1-y0))*(H-pad.t-pad.b);
  let h='';
  const cs=getComputedStyle(s);
  const c=n=>cs.getPropertyValue(n).trim();
  if(o.grid) for(const g of o.grid){h+=`<line x1="${pad.l}" x2="${W-pad.r}" y1="${Y(g)}" y2="${Y(g)}" stroke="${c('--rule')}" stroke-dasharray="${g===0?'':'2 5'}"/>`;
     if(o.labels) h+=`<text x="${pad.l+2}" y="${Y(g)+(g===0?-34:14)}" text-anchor="start" font-size="10" fill="${c('--faint')}">${g===0?'usual brightness':(g/10000).toFixed(2)+' %'}</text>`}
  if(o.marks) for(const m of o.marks){h+=`<line x1="${X(m)}" x2="${X(m)}" y1="${pad.t}" y2="${H-pad.b}" stroke="${c('--accent')}" stroke-opacity=".35"/><path d="M${X(m)-5} ${pad.t-2}h10l-5 7z" fill="${c('--accent')}"/>`}
  if(o.scan!=null){const sx=pad.l+o.scan*(W-pad.l-pad.r);h+=`<defs><linearGradient id="g${id}" x1="0" x2="1"><stop offset="0" stop-color="${c('--blue')}" stop-opacity="0"/><stop offset="1" stop-color="${c('--blue')}" stop-opacity=".16"/></linearGradient></defs><rect x="${sx-150}" y="${pad.t}" width="150" height="${H-pad.t-pad.b}" fill="url(#g${id})"/><line x1="${sx}" x2="${sx}" y1="${pad.t}" y2="${H-pad.b}" stroke="${c('--blue')}"/>`}
  if(o.line){h+=`<path d="${pts.map((p,i)=>(i?'L':'M')+X(p[0]).toFixed(1)+' '+Y(p[1]).toFixed(1)).join('')}" fill="none" stroke="${c('--accent')}" stroke-width="1.6" stroke-linejoin="round"/>`}
  for(const p of pts) h+=`<circle cx="${X(p[0]).toFixed(1)}" cy="${Y(p[1]).toFixed(1)}" r="${o.r||1.6}" fill="${c('--dot')}" fill-opacity="${o.op||.8}"/>`;
  if(o.xl) o.xl.forEach(([v,t],i)=>{h+=`<text x="${X(v)}" y="${H-5}" text-anchor="${i==0?'start':i==o.xl.length-1?'end':'middle'}" font-size="10" fill="${c('--faint')}">${t}</text>`});
  s.innerHTML=h;
}
const days=[0,7,14,21,27].map(d=>[d,'day '+d]);
plot('a-full',D.full,{ymin:-350,ymax:210,grid:[0,-200],labels:true,marks:D.transits,scan:.72,xl:days,r:1.7,pad:{l:6,r:6,t:14,b:24}});
plot('a-fold',D.fold,{ymin:-340,ymax:120,line:true,r:1.3,op:.55,pad:{l:4,r:4,t:8,b:8}});
plot('b-full',D.full,{ymin:-420,ymax:260,grid:[0],marks:D.transits,xl:days,r:1.3,op:.7,pad:{l:4,r:4,t:14,b:22}});
plot('c-full',D.full.filter((_,i)=>i%2==0),{ymin:-420,ymax:260,grid:[0],marks:D.transits,r:1.2,op:.75,pad:{l:4,r:4,t:12,b:8}});
</script></body></html>'''
html = html.replace('__MARK__', mark).replace('__DATA__', json.dumps(data))
open(here / 'mockups.html', 'w').write(html)
print('ok')
