// Take the preview image for links to the site from the last build: node scripts/preview-image.mjs [URL]
import { chromium } from "@playwright/test";
import sharp from "sharp";

const browser = await chromium.launch({channel:"chrome"});
const page = await browser.newPage({viewport:{width:1200,height:630},reducedMotion:"reduce",colorScheme:"light"});
await page.goto(process.argv[2] ?? "http://127.0.0.1:4321/");
await page.addStyleTag({content:`
  .site-top :is(nav,.nav-tools), .release, .actions, #pause, .example, .part { display:none !important; }
  .site-top { border:0; } .hero { height:540px; padding-block:0 24px; }
`});
await page.evaluate(() => document.fonts.ready);
await page.waitForLoadState("networkidle");
await sharp(await page.screenshot()).png({palette:true,quality:92}).toFile("public/og.png");
await browser.close();
