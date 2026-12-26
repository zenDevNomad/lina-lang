// Take the preview image for links to the site from the last build: node scripts/preview-image.mjs [URL]
import { chromium } from "@playwright/test";
import sharp from "sharp";

const browser = await chromium.launch({channel:"chrome"});
const page = await browser.newPage({viewport:{width:1200,height:630},deviceScaleFactor:2,reducedMotion:"reduce",colorScheme:"light"});
await page.goto(process.argv[2] ?? "http://127.0.0.1:4321/");
await page.addStyleTag({content:`
  .site-top :is(nav,.nav-tools), .release, .actions, #again .glyph, .hero ~ section { display:none !important; }
  .hero > .page-width { height:560px; min-height:0; padding-block:0 32px; } .hero h1 { font-size:76px; } #again { width:400px; margin:0; }
`});
await page.evaluate(() => document.fonts.ready);
await page.waitForLoadState("networkidle");
await sharp(await page.screenshot()).resize(1200).png({compressionLevel:9}).toFile("public/og.png");
await browser.close();
