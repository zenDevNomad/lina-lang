// Take the still pictures of the flight from the last build: node scripts/stills.mjs [URL]
// They stand in for the live flight, and links to the site show one as a preview.
import { chromium } from "@playwright/test";
import sharp from "sharp";

const site = process.argv[2] ?? "http://127.0.0.1:4321/";
const browser = await chromium.launch({channel:"chrome",args:["--use-angle=metal","--enable-gpu"]});

async function still(theme, viewport, css) {
  const page = await browser.newPage({viewport,deviceScaleFactor:1});
  // Time stands still, so the picture is the first frame of the flight and the flight can take over from it.
  await page.addInitScript(value => {
    localStorage.setItem("starlight-theme",value);
    const next = requestAnimationFrame;
    performance.now = () => 0;
    window.requestAnimationFrame = callback => next(() => callback(0));
  },theme);
  await page.goto(site);
  await page.addStyleTag({content:css});
  await page.waitForFunction(() => document.documentElement.dataset.flight === "live");
  await page.waitForTimeout(2500);
  const picture = await page.screenshot();
  await page.close();
  return sharp(picture);
}

const empty = "body > *, .sky::before { visibility:hidden; } #flight { visibility:visible; }";
const preview = ":is(.site-top nav,.nav-tools,.flight-plan,.hero-actions,.descend,.hero-copy > p:first-child) { visibility:hidden; }";
for (const [theme,name] of [["light","day"],["dark","night"]]) {
  await (await still(theme,{width:1920,height:1200},empty)).webp({quality:72}).toFile(`public/flight-${name}.webp`);
}
await (await still("light",{width:1200,height:630},preview)).png({palette:true,quality:92}).toFile("public/og.png");
await browser.close();
