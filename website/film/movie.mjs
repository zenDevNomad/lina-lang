// Composite Special Delivery at 24 fps. With no frame list, stream RGBA to ffmpeg.
import { once } from "node:events";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { createCanvas, GlobalFonts, loadImage } from "@napi-rs/canvas";
import { paintSky, scenery, width as W, height as H } from "./scenery.mjs";
import { featured } from "../src/lib/samples.mjs";
import { headline } from "../src/site.mjs";

const [, , source, ...proof] = process.argv;
const fps = 24;
const file = (name) => join(source, name);
const frameName = (n) => `${String(n).padStart(4, "0")}.png`;
for (const font of ["Body", "Display", "Mono", "Italic"]) {
  GlobalFonts.registerFromPath(file(`${font}.ttf`), font);
}

const { project, expected } = featured.find(({ id }) => id === "mail");
const input = project.inputs[0].text.split("\n");
const script = project.script.split("\n");
const rows = expected.trim().split("\n");
const brand = await loadImage(new URL("../public/favicon.svg", import.meta.url).pathname);
const parcel = proof.length === 1 && proof[0] === "og" ? null : await loadImage(file("parcel.png"));
const alpine = new Map();
const canvas = createCanvas(W, H);
const ctx = canvas.getContext("2d");
const ink = "#102f42", paper = "#fffaec", red = "#ee452b", teal = "#077586", yellow = "#ffce61";
const { sin, cos, PI } = Math;
const clamp = (x) => Math.min(1, Math.max(0, x));
const progress = (t, a, b) => clamp((t-a)/(b-a));
const ease = (t, a, b) => .5 - .5 * cos(PI*progress(t, a, b));
const out = (t, a, b) => 1 - (1-progress(t,a,b)) ** 4;
const rise = (t, start) => 1 - out(t, start, start+.6);

function group(x, y, angle, scale, opacity, draw) {
  if (opacity <= 0 || scale <= 0) return;
  ctx.save();
  ctx.translate(x,y);
  ctx.rotate(angle);
  ctx.scale(scale,scale);
  ctx.globalAlpha *= opacity;
  draw();
  ctx.restore();
}

function rect(x, y, w, h, color, radius = 0) {
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, radius);
  ctx.fill();
}

function circle(x, y, r, color) {
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.arc(x, y, r, 0, 2*PI);
  ctx.fill();
}

function text(value, x, y, size, color = ink, face = "Display", align = "left", tracking) {
  ctx.font = `${size}px ${face}`;
  ctx.textAlign = align;
  ctx.letterSpacing = `${tracking ?? (face === "Display" ? -.047*size : 0)}px`;
  ctx.fillStyle = color;
  ctx.fillText(value, x, y);
  return ctx.measureText(value).width;
}

function floatText(t, start, value, x, y, size, ...style) {
  const offset = rise(t, start);
  group(x, y+offset*87, 0, 1-.065*offset, 1-offset, () => text(value, 0, 0, size, ...style));
}

function image(img, x, y, w) {
  const h = w*img.height/img.width;
  ctx.drawImage(img, x-w/2, y-h/2, w, h);
}

function shadow(draw, color = "#0e243746", offset = 32, blur = 60) {
  ctx.save();
  ctx.shadowOffsetY = offset;
  ctx.shadowBlur = blur;
  ctx.shadowColor = color;
  draw();
  ctx.restore();
}

function logo(x, y, size) {
  image(brand, x+size*.565, y-size*.38, size*1.14);
  text("Lina", x+size*1.13, y, size);
}

function trail(x, y, flip, shift, color = "#ffffffcb") {
  group(x, y, 0, 1, 1, () => {
    ctx.scale(flip,1);
    ctx.strokeStyle = color;
    ctx.lineWidth = 5;
    ctx.setLineDash([17, 18]);
    ctx.lineDashOffset = shift;
    ctx.beginPath();
    ctx.moveTo(-50, 25);
    ctx.bezierCurveTo(560, -34, 378, -341, 265, -242);
    ctx.bezierCurveTo(107, -98, 575, -23, 992, -440);
    ctx.stroke();
  });
}

function landscape(hour, fraction, zoom = 0) {
  paintSky(ctx, hour);
  if (!alpine.has(hour)) alpine.set(hour, Object.values(scenery(hour, 1.24)));
  if (hour === "dusk") {
    const glow = ctx.createRadialGradient(1545, 644, 56, 1545, 644, 621);
    glow.addColorStop(0, "#ffeda6d0");
    glow.addColorStop(1, "#ffcf8300");
    rect(0,0,W,H,glow);
    circle(1545,644,101,"#fff4be");
  }
  alpine.get(hour).forEach((layer,i) => {
    const mag = 1.09 + i*i*.051 + zoom;
    const x = (1-mag)*W*(1-fraction);
    const y = (1-mag)*H*(.74 + .08*i);
    ctx.drawImage(layer,x,y,W*mag,H*mag);
  });
}

function wind(t, opacity = 1) {
  for (let k=0; k<19; k++) {
    const u = (t*(.33+(k%7)*.036)+k*.715)%1;
    const x = -487+u*2910, y = 93+((k*743)%966);
    group(x,y,-.04,1,opacity*sin(PI*u)**2,()=>rect(0,0,66+k*10,k%3+2,"#ffffffa6",3));
  }
}

function takeOff(t, plane) {
  const pull = ease(t,.19,2.64);
  const dive = ease(t,5.63,7.23);
  landscape("day",t/7,.2*(1-pull));
  wind(t,1-.75*pull+.65*dive);
  if (t>1.3) {
    group(0,0,0,1,ease(t,1.3,3),()=>trail(1400,474,1,t*125));
    group(115-900*ease(t,5.23,6.51), 450, -.028*ease(t,5.23,6.4), 1+.017*(t-3), 1-ease(t,5.4,6.3), () => {
      const appear = rise(t,1.77);
      group(0,appear*94,0,1-.12*appear,1-appear,()=>logo(-28,0,235));
      floatText(t,2.22,"A language for",0,121,73);
      floatText(t,2.52,"transforming data.",0,204,81,ink,"Italic");
    });
  }
  image(plane, 904+434*pull-2050*dive,465+27*pull+43*sin(t*2.35)-462*dive,
    2180-664*pull+810*dive);
}

function border(w, h) {
  ctx.save();
  ctx.beginPath();
  ctx.roundRect(-w/2,-h/2,w,h,34);
  ctx.clip();
  rect(-w/2,-h/2,w,h,paper);
  for (let i=-w; i<w; i+=96) {
    ctx.beginPath();
    ctx.moveTo(i-h/2,h/2);
    ctx.lineTo(i+h/2,-h/2);
    ctx.lineWidth = 44;
    ctx.strokeStyle = (i+w)%192 === 0 ? red : "#0b82a1";
    ctx.stroke();
  }
  rect(-w/2+21,-h/2+21,w-42,h-42,paper,17);
  ctx.restore();
}

function parcels(t) {
  const settle = out(t,6.41,7.3);
  const move = t-7;
  rect(0,0,W,H,"#ffca73");
  trail(414,928,1,t*113,"#9f4f2749");
  group(W/2-80*(1-settle),H/2+161*(1-settle),-.037+.009*move+.28*(1-settle),.84+.16*settle+.012*move,1,()=>{
    shadow(()=>rect(-797,-374,1594,748,paper,34));
    border(1594,748);
    floatText(t,6.91,"Two parcels.",-694,-178,104);
    floatText(t,7.37,"One manifest.",-700,-48,137,teal,"Italic");
    const width = 24.9;
    for (let i=0;i<input.length;i++) {
      const start = [7.28,7.83,8.48,8.89][i];
      const line = input[i];
      const n = Math.ceil(out(t,start,start+.62)*line.length);
      const y = 52+i*69;
      let x = -681;
      for (const token of line.slice(0,n).split(/("[^"]*"|\d+)/)) {
        const color = /^"\w+"$/.test(token) ? teal : /^\d+$/.test(token) ? "#cc3b26" : ink;
        text(token, x, y, width/.6, color,"Mono");
        x+=width*token.length;
      }
    }
    const bob = 15*sin(3.1*move);
    group(495,12+bob,-.087+.044*sin(t*3),1-.32*rise(t,6.94),1,()=>{
      shadow(()=>image(parcel,0,0,512),"#995a363d",25,22);
    });
    text("JSON",-681, -263, 29,red,"Mono","left",4);
  });
}

const labels = ["Write CSV", "One row per parcel", "oslo becomes OSLO", "750 g becomes 0.75 kg"];
const starts = [10.93,12.25,13.61,15.11];
function code(t) {
  rect(0,0,W,H,"#0d283c");
  const part = Math.max(0, starts.findLastIndex(time => time <= t));
  const top = 315;
  group(0,0,0,1,1,()=>{
    for (let i=0;i<4;i++) {
      rect(152+i*82,100,66,9,i <= part ? yellow : "#375768",5);
    }
    text(project.name,1767,116,36,"#9fbac8","Mono","right");
    for (let i=0;i<script.length;i++) {
      const line = script[i];
      const y = top+i*97;
      const start = [10.93,11.73,12.25,13.61,15.11,15.94][i];
      const n = Math.floor(out(t,start,start+1.04)*line.length);
      const active = i === [0,2,3,4][part];
      text(String(i+1),171,y,45,active?yellow:"#6c8999","Mono","center");
      if (active) rect(222,y-69,12,82,yellow,6);
      let x = 278;
      let remaining = n;
      for (const token of line.split(/(\boutput\b|application\/csv|\bmap\b|upper|payload|\d+|---|->)/)) {
        const color = ["output","map","->"].includes(token) ? "#ff8e74" :
          ["application/csv","upper"].includes(token) ? "#7ce6df" :
          token === "payload" || token === "---" || /\d/.test(token) ? yellow : paper;
        const visible = token.slice(0,remaining);
        text(visible, x, y, 74, color, "Mono");
        x += 74*.6*visible.length;
        remaining -= visible.length;
        if (!remaining) break;
      }
      if (active && (n<line.length || t%.64<.35)) rect(x+8,y-62,5,77,"#fff8df");
    }
    const offset = rise(t,starts[part]+.07);
    group(270+offset*68,936,0,1,1-offset,()=>{
      circle(-98,-24,36,yellow);
      text("›",-98,-3,75,ink,"Display","center");
      text(labels[part],0,0,65,yellow);
    });
    // Show an individual field before and after the operation.
    if (part > 0) {
      const f = out(t,starts[part]+.38,starts[part]+1);
      group(1560+204*(1-f),488,-.044+.025*sin(t*2),1,f,()=>{
        shadow(()=>rect(-222,-184,444,368,paper,20));
        const values = [["Two parcels","Two rows"],["oslo","OSLO"],["750 g","0.75 kg"]][part-1];
        text(values[0],0,-60,57,ink,"Display","center");
        rect(-3,-16,6,45,red,4);
        for(const side of [-1,1]) group(0,30,side*.77,1,1,()=>rect(-3,-23,6,27,red,3));
        floatText(t,starts[part]+.69,values[1],0,116,66,teal,"Display","center");
      });
    }
  });
}

function stamp(t) {
  const press = progress(t,19.02,19.24);
  group(524,115,-.226,2.78-1.78*press+.045*sin(t*5),press**2,()=>{
    for (const radius of [160,147]) {
      ctx.lineWidth = radius===160 ? 10 : 4;
      ctx.strokeStyle=red;
      ctx.beginPath();
      ctx.arc(0,0,radius,0,PI*2);
      ctx.stroke();
    }
    rect(-126,-51,252,102,red,6);
    text("SENT",0,27,83,paper,"Display","center");
    text("LINA",0,-76,32,red,"Mono","center",5);
    text("LN 204",0,103,30,red,"Mono","center",4);
  });
}

function receipt(t) {
  rect(0,0,W,H,"#0b7e8d");
  trail(-90,929,1,-t*75,"#ffffff69");
  trail(2004,332,-1,t*92,"#ffffff69");
  const impact = t<19.22 ? 0 : 17* Math.exp(-(t-19.22)*12)*sin((t-19.22)*59);
  group(W/2,H/2+82*rise(t,17.35)+impact,.038-.015*(t-18),1+.021*(t-18),1,()=>{
    shadow(()=>rect(-804,-347,1608,694,paper,20));
    for (let k=-4;k<=4;k++) {
      for (const i of [-1,1]) circle(i*809,k*68,20,"#0b7e8d");
    }
    for (let k=-6;k<=6;k++) rect(288,k*51-14,4,27,"#b6bab1");
    floatText(t,17.49,"Out comes CSV.",-662,-145,106);
    for (let i=0;i<rows.length;i++) {
      floatText(t,17.79+.356*i,rows[i],-650,-5+i*104,86,i===0 ? teal : ink,"Mono");
    }
    image(brand,523,-183,167);
    stamp(t);
  });
}
function formats(t, plane) {
  const turn = ease(t,23.36,26.86);
  const approach = ease(t,20.07,21.98);
  landscape("day",(t-20)/7,.07*turn);
  wind(t,.53);
  const drift = (t-20)*.77;
  // Envelopes peel off in the slipstream as the camera passes the wing.
  const cards = [["JSON",.11,150],["CSV",.61,776],["XML",1.3,172],["YAML",2.0,811],["NDJSON",2.76,176],["XLSX",3.42,754]];
  cards.forEach(([label,delay,y],i) => {
    const f = progress(t,20+delay,23.08+delay);
    const x = 444+1927*f;
    group(x,y+187*(1-f)**4+44*sin(drift*4+i),.29*cos(6*f+i),.56+.86*f,
      ease(f,0,.1)*(1-ease(f,.83,1)),()=>{
        shadow(()=>rect(-164,-96,328,192,paper,12),"#152d3c37",13,19);
        for(let k=-3;k<=3;k++) rect(k*42-14,-83,29,8,k%2 ? red : teal);
        text(label,0,29,63,ink,"Display","center");
      });
  });
  group(0,0,0,1,1-ease(t,23.24,24.07),()=>{
    floatText(t,20.94,"15 formats.",996,449,138);
    floatText(t,21.68,"One language.",976,603,149,ink,"Italic");
  });
  image(plane, 1220-766*approach+483*turn,471+48*cos(t*2.9)+24*turn,1160+715*turn);
}

function terminal(t) {
  landscape("night",(t-26)/5);
  floatText(t,26.66,"In the browser.",130,239,115,paper);
  floatText(t,27.15,"At the terminal.",973,239,125,yellow,"Italic");
  const f = rise(t,26.71);
  group(960,574+94*f,0,1-.08*f,1-f,()=>{
    shadow(()=>rect(-837,-245,1674,501,"#081e2f",32));
    for (const [k,color] of [red,yellow,"#70d6b6"].entries()) circle(-782+k*42,-189,12,color);
    text("lina",0,-176,37,"#91b6c4","Mono","center");
    const command = "lina run -f mail.lina -i payload=parcels.json";
    const n = Math.round(progress(t,27.1,28.13)*command.length);
    text("$",-777,-69,53,"#7ce6df","Mono");
    text(command.slice(0,n),-713,-69,52,paper,"Mono");
    if(t<28.16) rect(-710+n*31.2,-112,16,56,yellow);
    for(let i=0;i<rows.length;i++) {
      floatText(t,28.13+.32*i,rows[i],-776,18+75*i,59,i===0 ? "#7ce6df" : paper,"Mono");
    }
  });
}

function home(t, plane) {
  const swoop = out(t,30.22,32.19);
  landscape("dusk",(t-30)/6);
  wind(t,.61-.4*swoop);
  trail(1410,423,1,t*153);
  const fade = ctx.createRadialGradient(340,398,80,340,398,690);
  fade.addColorStop(0,"#ffefcc99");
  fade.addColorStop(1,"#ffefcc00");
  rect(0,0,W,H,fade);
  const unveil = rise(t,31.25);
  group(123,422+108*unveil,0,1-.14*unveil,1-unveil,()=>logo(-28,0,242));
  floatText(t,31.85,"Give your data",122,569,99);
  floatText(t,32.17,"a new shape.",121,689,125,ink,"Italic");
  const mark = out(t,32.69,33.52);
  group(307,728,-.05,1,mark,()=>{
    ctx.scale(mark,1);
    ctx.beginPath();
    ctx.moveTo(0,0);
    ctx.bezierCurveTo(133,-29,331,-19,372,5);
    ctx.quadraticCurveTo(240,-5,9,10);
    ctx.fillStyle = red;
    ctx.fill();
  });
  image(plane, 2010-640*swoop+20*sin(t*2),312+190*swoop+32*sin(t*2.3),1234+197*swoop);
}

// One continuous airmail stripe reveals each incoming scene.
function transition(t, start, end, draw) {
  if (t <= start) return;
  if (t >= end) return draw();
  const x = -640+(W+1280)*ease(t,start,end);
  ctx.save();
  ctx.beginPath();
  ctx.moveTo(0,0);
  ctx.lineTo(x+236,0);
  ctx.lineTo(x-236,H);
  ctx.lineTo(0,H);
  ctx.clip();
  draw();
  ctx.restore();
  group(x,H/2,.412,1,1,()=>{
    rect(-40,-900,88,1800,paper);
    rect(-128,-900,94,1800,red);
    rect(43,-900,68,1800,teal);
  });
}

async function social() {
  const still = await loadImage(new URL("../public/film/airmail-1800.webp", import.meta.url).pathname);
  landscape("day",.85);
  trail(1300,505,1,54);
  logo(94,366,210);
  text(headline[0],110,533,96);
  text(headline[1],110,638,96);
  image(still,1377,521,1093);
  const og = createCanvas(1200,630);
  og.getContext("2d").drawImage(canvas,0,0,W,H,0,-22.5,1200,675);
  return writeFile(new URL("../public/og.png",import.meta.url),og.toBuffer("image/png"));
}

async function frame(n) {
  const t = n/fps;
  const plane = (t<7 || (20<=t && t<27) || t>=30) && await loadImage(file(frameName(n)));
  ctx.save();
  ctx.imageSmoothingQuality = "high";
  if (t < 7) takeOff(t,plane);
  if (t < 10.91) transition(t,6.43,6.98,()=>parcels(t));
  if (t < 17.76) transition(t,10.36,10.88,()=>code(t));
  if (t < 20.55) transition(t,17.14,17.72,()=>receipt(t));
  if (t >= 20 && t < 27) transition(t,20,20.54,()=>formats(t,plane));
  if (t < 30.87) transition(t,26.29,26.88,()=>terminal(t));
  if (t >= 30) transition(t,30.24,30.79,()=>home(t,plane));
  ctx.restore();
}

if (proof.length) {
  for (const arg of proof) {
    if (arg === "og") await social();
    else {
      const n = Math.round(Number(arg)*fps);
      await frame(n);
      await writeFile(file("preview-"+frameName(n)),canvas.toBuffer("image/png"));
    }
  }
} else {
  for (let n=0;n<36*fps;n++) {
    await frame(n);
    if (!process.stdout.write(canvas.data())) await once(process.stdout, "drain");
    if (n%24 === 0) console.error("Scene at",n/fps,"seconds");
    if (n%8 === 7) global.gc?.();
  }
}
