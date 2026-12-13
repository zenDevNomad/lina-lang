// Painted scenery for the homepage and the moving backgrounds in the film.
// Each layer tiles horizontally so the camera can track the aircraft.
import { createCanvas, Path2D } from "@napi-rs/canvas";

export const width = 1920;
export const height = 1080;
export const palettes = {
  day: ["#92cee8", "#cfedfb", "#fff4d9"],
  dusk: ["#607ab2", "#fcaca2", "#ffe4ae"],
  night: ["#102438", "#254769", "#698494"],
};

function random(seed) {
  return () => {
    seed = Math.imul(1664525, seed) + 1013904223 | 0;
    return (seed >>> 0) / 4294967296;
  };
}

export function paintSky(ctx, hour) {
  const tones = palettes[hour];
  const grad = ctx.createLinearGradient(0, 0, 0, height * .9);
  grad.addColorStop(0, tones[0]);
  grad.addColorStop(.64, tones[1]);
  grad.addColorStop(1, tones[2]);
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, width, height);
  if (hour === "night") {
    const next = random(1024);
    for (let i=0; i<128; i++) {
      ctx.fillStyle = `rgba(255,255,255,${next()*.85})`;
      ctx.fillRect(next()*width,next()*650,2,2);
    }
  }
}

export function scenery(hour = "day", scale = 1) {
  const night = hour === "night", dusk = hour === "dusk";
  let ctx;
  const layer = () => {
    const target = createCanvas(width*scale, height*scale);
    ctx = target.getContext("2d");
    ctx.scale(scale, scale);
    return target;
  };
  const path = (d, ink) => {
    ctx.fillStyle=ink;
    ctx.fill(new Path2D(d));
  };
  const oval = (x,y,w,h,ink) => {
    ctx.beginPath();
    ctx.ellipse(x,y,w,h,0,0,Math.PI*2);
    ctx.fillStyle=ink;
    ctx.fill();
  };
  const poly = (pts, ink) => {
    ctx.beginPath();
    pts.forEach(([x,y],i) => i ? ctx.lineTo(x,y) : ctx.moveTo(x,y));
    ctx.closePath();
    ctx.fillStyle = ink;
    ctx.fill();
  };
  const rect = (x,y,w,h,ink) => {
    ctx.fillStyle=ink;
    ctx.fillRect(x,y,w,h);
  };
  const wash = (a,b,top,bot) => {
    const grad = ctx.createLinearGradient(0,a,0,b);
    grad.addColorStop(0,top);
    grad.addColorStop(1,bot);
    return grad;
  };
  const light = night ? "#98a9c2" : dusk ? "#fff0cd" : "#fffef8";
  const cloud = (x, y, size, seed) => {
    ctx.save();
    ctx.translate(x,y);
    ctx.scale(size,size);
    const rand = random(seed);
    const rgb = night ? "89,119,150" : dusk ? "251,196,157" : "254,253,246";
    const low = night ? "#497495" : dusk ? "#e5aa9a" : "#dfedf5";
    const ink = wash(-150,44,light,low);
    // A ribbon of billows with a sunlit rim and high wisps.
    const ripples = [];
    for (let i=0;i<42;i++) {
      const px=rand()*720-360;
      const envelope = Math.max(0, 1-Math.abs(px)/360);
      const r=9+rand()*65*envelope;
      const py=-(envelope**1.6)*136*rand()+r*.36;
      ripples.push([px,py,r*(1.15+rand()*.45),r]);
    }
    for (const [px,py,w,h] of ripples) oval(px-2,py-4,w,h,light);
    for (const [px,py,w,h] of ripples) oval(px,py,w+1,h+1,ink);
    oval(0,12,322,35,ink);
    oval(50,0,360,17,ink);
    for (let i=0;i<7;i++) oval(rand()*800-400,rand()*41-20,rand()*117+18,rand()*5+2,`rgba(${rgb},0.58)`);
    ctx.restore();
  };
  const clouds = layer();
  ctx.globalAlpha = 1;
  cloud(1230,440,.65,212);
  cloud(1820,355,.96,4087);
  cloud(756,735,.83,41);
  cloud(170,764,.64,1111);
  cloud(1784,737,1.56,906);
  cloud(1000,282,.36,911);
  cloud(10,285,.58,243);
  ctx.globalAlpha=1;
  const wisps=layer();
  ctx.globalAlpha = night ? .30 : .86;
  ctx.drawImage(clouds,0,0,width,height);
  const mountains = layer();
  const rock = night ? ["#445f77","#334e67","#243d5a"] :
    dusk ? ["#df9f8d","#bb8485","#8b7889"] : ["#a6d6e5","#76b1cd","#5294b8"];
  const snow = night ? ["#7690a2","#55718c"] : dusk ? ["#fff2d6","#edbaad"] : ["#fbfdf6","#d6e9f2"];
  const peak = (x,y,w,h,tone,seed) => {
    const rand=random(seed);
    const base=1050;
    const points=[];
    for (let i=-32;i<=32;i++) {
      const f=i/32;
      points.push([x+w*f,y+h*(Math.abs(f)**.84+.04*Math.sin(f*13)+rand()*.075)]);
    }
    poly([[x-w,base],...points,[x+w,base]],rock[tone]);
    const glints = [];
    for (let i=0;i<points.length;i++){
      const [px,py]=points[i];
      glints.push([px+rand()*18-8,py+rand()*26+h*.16]);
    }
    poly([...points,...glints.reverse()],tone===0? snow[1]:snow[0]);
    const facets = [[x,y+3],[x-.06*w,y+.173*h],[x+.024*w,y+.234*h],[x-.33*w,y+h],
      [x+w*.85,y+1.6*h],...points.slice(32).reverse()];
    ctx.save();
    ctx.beginPath();
    facets.forEach(([px,py],i)=>i ? ctx.lineTo(px,py) : ctx.moveTo(px,py));
    ctx.clip();
    rect(x-w,y-1,w*2,h*2,rock[Math.min(tone+1,2)]);
    poly([...points,...glints],snow[1]);
    for(let i=0;i<9;i++){
      const index=33+Math.floor(rand()*21);
      const [px,py]=points[index];
      poly([[px,py+6],[px-w*.13,py+h*.52],[px+w*.058,py+h*.23]],rock[tone]);
    }
    ctx.restore();
    // Haze merges the base of each range into the next.
    const mist=night?"#456181":dusk?"#ebb39f":"#d2e6e9";
    poly([[x-w,base],...points,[x+w,base]],wash(y,y+h*1.14,mist+"00",mist+"f0"));
  };
  for (const [x,y,w,h,seed] of [[74,753,352,210,7],[530,831,302,141,19],[720,806,261,175,8],
    [835,844,235,150,55],[1314,737,334,185,428],[1545,681,260,280,19],[1898,692,270,244,326]]) {
    peak(x,y,w,h,0,seed);
  }
  peak(-56,664,518,341,1,820);
  peak(1044,775,348,221,1,402);
  peak(1748,603,492,340,1,836);
  peak(1931,563,307,279,1,5);
  const shore=layer();
  const lake = night ? ["#3c6476","#16394b"] : dusk ? ["#e8b593","#876492"] : ["#76c2cd","#3a99b6"];
  const green = night? ["#304e64","#1c4253","#143646","#102c39","#0d222e"] : dusk?
    ["#a58a89","#816f7d","#5f5773","#3c4a60","#243954"] : ["#6aa8aa","#458f94","#26777d","#145e66","#0e4858"];
  const grass=night ? "#365d58" : dusk?"#b79662":"#85b778";
  const sun=night ? "#568486" : dusk?"#e9b568":"#bfd480";
  const pine = (x,y,h,ink) => {
    const half=h*.21;
    poly([[x,y-h],[x+half*.7,y-h*.51],[x+half*.47,y-h*.55],[x+half,y-h*.12],[x+half*.47,y-h*.18],
      [x+half*.93,y],[x-half,y],[x-half*.57,y-h*.19],[x-half,y-h*.13],[x-half*.48,y-h*.54],[x-half*.76,y-h*.47]],ink);
  };
  const ridge=(d,tone,seed,base,maxTree=17) => {
    const rand=random(seed);
    const edge=[];
    for(let x=0;x<=width;x+=3){
      const y=d(x)+rand()*3;
      edge.push([x,y]);
      const h=maxTree*(.12+rand()**1.2);
      pine(x,y+3,h,green[tone]);
    }
    poly([[0,base],...edge,[width,base]],green[tone]);
  };
  ridge(x=>923-83*Math.cos(x*.004)-37*Math.sin(x*.0074),0,17,height,10);
  ridge(x=>900-105*Math.cos(x*.0036-.48)-23*Math.sin(x*.012),1,713,height,14);
  rect(0,964,width,144,wash(964,1090,...lake));
  const glimmer=random(8122);
  for (let i=0;i<250;i++) {
    const x=glimmer()*width;
    rect(x, 964+glimmer()*124, glimmer()*52,1.3,glimmer()>.5?"#fffada77":"#194d6529");
  }
  path("M0 851 C340 866 538 969 907 971 Q759 991 0 1010 Z",green[2]);
  path("M1920 891 Q1478 899 1037 975 Q1196 992 1920 1012 Z",green[2]);
  const boat=(x,y,n) => {
    poly([[x,y],[x+25*n,y],[x+20*n,y+5*n],[x+6*n,y+5*n]],green[4]);
    poly([[x+14*n,y-31*n],[x+14*n,y-2*n],[x,y-2*n]],light);
    poly([[x+17*n,y-24*n],[x+17*n,y-2*n],[x+24*n,y-2*n]],dusk?"#ffe09c":"#f17152");
    rect(x-8*n,y+7,36*n,1.5,"#f8f6dd90");
  };
  boat(950,1016,1.18);boat(803,993,.71);boat(1258,1038,.8);
  const foreground=layer();
  const hillside=(x)=> 1068-201*Math.exp(-((x/460)**2))-232*Math.exp(-(((x-width)/430)**2))+13*Math.sin(x*.009);
  ridge(hillside,2,8,height+6,21);
  const meadow = [];
  for(let i=0;i<=width;i+=4) meadow.push([i,hillside(i)+53+12*Math.sin(i*.012)]);
  poly([[0,height],...meadow,[width,height]],grass);
  path("M0 973 Q150 933 617 1100 L0 1100 Z",sun);
  path("M1920 888 Q1460 987 1375 1100 H1620 L1920 967Z",sun);
  path("M1756 918 Q1550 1001 1848 1080 H1767 Q1520 981 1756 913Z",night?"#669288":"#eedcb1");
  const town=random(3457);
  const window=(x,y,w,h)=>rect(x,y,w,h,night||dusk?"#ffce79":"#285568");
  function cottage(x,y,s,church=false) {
    ctx.save();ctx.translate(x,y);ctx.scale(s,s);
    const main=night?"#74929b":dusk?"#ffd1a0":"#fff2c9";
    const side=night?"#3a5a70":dusk?"#bf8882":"#dcb28e";
    const roof=night?"#743948":dusk?"#ce4c3a":"#e45737";
    const dim=night?"#442839":"#a3372c";
    rect(-19,-28,38,28,main);rect(19,-28,25,28,side);
    poly([[-21,-28],[0,-53],[21,-28]],main);
    rect(31,-54,5,21,dim);
    poly([[0,-54],[29,-54],[48,-26],[19,-26]],roof);
    poly([[-24,-26],[0,-56],[24,-26],[18,-26],[0,-49],[-19,-26]],dim);
    window(-5,-17,9,17);window(-13,-24,5,7);window(8,-24,5,7);
    window(23,-22,5,9);window(34,-22,5,9);
    window(-3,-34,6,6);
    if(church) {
      rect(18,-94,22,55,main);rect(40,-94,10,55,side);
      poly([[12,-93],[34,-155],[42,-93]],green[4]);
      poly([[42,-93],[34,-155],[54,-93]],green[3]);
      window(26,-85,6,14);window(43,-85,4,14);
      oval(29,-59,6,6,"#ffca6c");
      rect(33,-167,1.5,17,green[4]);
      path("M34 -167 L56 -164 L34 -159 Z",roof);
    }
    ctx.restore();
  }
  for(const [x,y,s] of [[149,932,.75],[91,964,.91],[268,972,.78],[305,951,.56],[388,1010,.54],
    [1742,921,1.13],[1810,908,.8],[1860,973,1.1],[1677,947,.76],[1621,943,.58],[1545,994,.72],[1584,995,.6]]) {
    cottage(x,y,s,x===1742);
  }
  for(let i=0;i<288;i++) {
    const x=(town()<.5?0:width)+(town()-.5)*1220;
    if(x<0||x>width)continue;
    const y=hillside(x)+64+town()*136;
    const h=(120-93*Math.min(1,Math.min(x,width-x)/595))*(.11+town());
    pine(x,y,h,green[2+Math.floor(town()*3)]);
  }
  for(let i=0;i<28;i++) {
    const x=town()>.5?width-town()*165:town()*180;
    pine(x,1120,56+town()*191,green[town()>.52?3:4]);
  }
  return {clouds:wisps, mountains, shore, foreground};
}
