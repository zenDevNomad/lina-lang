// Render the two landscape backdrops and encode the original Cycles artwork.
import { createCanvas } from "@napi-rs/canvas";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import sharp from "sharp";
import { height, width, paintSky, scenery } from "./scenery.mjs";

const source = process.argv[2];
const target = new URL("../public/film/",import.meta.url);
await mkdir(target,{ recursive: true });
const out=(name) => new URL(name,target).pathname;

for (const hour of ["day", "night"]) {
  const scale=1.5;
  const canvas=createCanvas(width*scale,height*scale);
  const ctx=canvas.getContext("2d");
  ctx.scale(scale,scale);
  paintSky(ctx,hour);
  const layers=scenery(hour,scale);
  for(const image of Object.values(layers)) ctx.drawImage(image,0,0,width,height);
  const pixels=canvas.toBuffer("image/png");
  await sharp(pixels).webp({quality:90}).toFile(out(`valley-${hour}.webp`));
  await sharp(pixels).resize(960).png().toFile(join(source,`valley-${hour}.png`));
}

for(const [name,w] of [["airmail",1800],["airmail",880],["fox",520]]) {
  await sharp(join(source,`${name}.png`)).resize(w).webp({quality:93,alphaQuality:96}).toFile(out(`${name}-${w}.webp`));
}
await sharp(join(source,"parcel.png")).resize(900).webp({quality:93,alphaQuality:96})
  .toFile(out("../parcel.webp"));
