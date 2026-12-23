// Record the flight for phones from the last build: node scripts/clips.mjs [URL] [CLIP...]
// The page runs on a clock that this script moves, so every frame is drawn in full.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync } from "node:fs";
import { chromium } from "@playwright/test";
import sharp from "sharp";

const [site = "http://127.0.0.1:4321/",...only] = process.argv.slice(2);
const beats = ["hero","manifest","formats","cockpit","landing"];
const clips = ["light","dark"].flatMap(theme => beats.map(beat => ({theme,beat,name:`${beat}-${theme}`})))
  .filter(({name}) => !only.length || only.includes(name));
// 7.9 seconds after this moment the plane is almost in the same position again. The end fades into the start.
const start = 30.1, length = 7.9, fade = .8, rate = 30;

mkdirSync("public/flight",{recursive:true});
const browser = await chromium.launch({channel:"chrome",args:["--use-angle=metal","--enable-gpu"]});

async function record({theme,beat,name}) {
  const page = await browser.newPage({viewport:{width:720,height:1560},deviceScaleFactor:1});
  await page.addInitScript(theme => {
    localStorage.setItem("starlight-theme",theme);
    let now = 0, waiting = [];
    performance.now = () => now;
    window.requestAnimationFrame = callback => waiting.push(callback);
    window.step = seconds => {
      now += seconds*1000;
      const due = waiting;
      waiting = [];
      for (const callback of due) callback(now);
    };
  },theme);
  await page.goto(`${site}?live`);
  await page.evaluate(beat => {
    document.documentElement.style.scrollBehavior = "auto";
    scrollTo(0,document.querySelector(`[data-beat="${beat}"]`).getBoundingClientRect().top+scrollY+1);
  },beat);
  await page.waitForFunction(() => { window.step(0); return document.documentElement.dataset.flight === "live"; },null,{polling:100});
  // Steps shorter than 1/42 s keep the page from lowering its resolution.
  await page.evaluate(async start => {
    for (let time=0,i=0; time<start; time+=.02,i++) {
      window.step(.02);
      if (i%40 === 0) await new Promise(done => setTimeout(done));
    }
  },start);
  const encoder = spawn("ffmpeg",["-hide_banner","-loglevel","error","-y","-f","image2pipe","-c:v","mjpeg","-framerate",String(rate),"-i","-",
    "-filter_complex",`[0]split[a][b];[a]trim=${fade},setpts=PTS-STARTPTS[a];[b]trim=0:${fade},setpts=PTS-STARTPTS[b];[a][b]xfade=duration=${fade}:offset=${length-fade},format=yuv420p,split[clip][still]`,
    "-map","[clip]","-c:v","libx264","-preset","slow","-crf","25","-profile:v","high","-movflags","+faststart","-threads","3",`public/flight/${name}.mp4`,
    "-map","[still]","-frames:v","1","-c:v","png","-f","image2pipe","-"],{stdio:["pipe","pipe","inherit"]});
  const still = [];
  encoder.stdout.on("data",part => still.push(part));
  for (let i=0; i<Math.round((length+fade)*rate); i++) {
    const frame = await page.evaluate(rate => {
      window.step(.5/rate); window.step(.5/rate);
      return document.querySelector("#flight").toDataURL("image/jpeg",.96).slice(23);
    },rate);
    if (!encoder.stdin.write(Buffer.from(frame,"base64"))) await once(encoder.stdin,"drain");
  }
  encoder.stdin.end();
  const [code] = await once(encoder,"close");
  if (code) throw new Error(`${name}: ffmpeg stopped with ${code}`);
  await sharp(Buffer.concat(still)).webp({quality:72}).toFile(`public/flight/${name}.webp`);
  await page.close();
  console.log(name);
}

const queue = [...clips];
await Promise.all([1,2].map(async () => { while (queue.length) await record(queue.shift()); }));
await browser.close();
