import { AxeBuilder } from "@axe-core/playwright";
import { test, expect, url, noOverflow } from "./site";

// The other suites ask for reduced motion and see the still pictures.
test.use({reducedMotion:"no-preference",launchOptions:{args:["--enable-gpu","--ignore-gpu-blocklist"]}});

test("takes off, carries values into the output and can be paused",async({page})=>{
  const assets:string[] = [];
  page.on("request",r=>assets.push(r.url()));
  await page.goto(url());
  const root = page.locator("html");
  await expect(root).toHaveAttribute("data-flight","live",{timeout:20_000});
  expect(assets.filter(link=>link.includes(".wasm")||link.includes(".mp4")||link.includes("lab-ui"))).toEqual([]);
  await page.getByRole("button",{name:"Make the plane roll"}).click();
  const travel = (id:string,part:number)=>page.evaluate(([id,part])=>{
    const box = document.getElementById(id as string)!;
    scrollTo({top:box.offsetTop+(box.offsetHeight-innerHeight)*(part as number),behavior:"instant"});
  },[id,part] as const);
  const landed = page.locator('[data-demo="warehouse"] .out [data-landed]');
  await expect(landed).toHaveCount(0);
  await travel("manifest",.5);
  await expect(page.locator('[data-demo="warehouse"] .courier[data-moving]').first()).toBeVisible();
  await expect(landed).toHaveCount(9,{timeout:15_000});
  await expect(page.locator('[data-demo="warehouse"] [data-refused]')).toContainText("GSK-04");
  await page.locator('[data-choice="erp"]').click();
  await expect(page.locator('[data-demo="erp"] .out [data-landed]').first()).toBeVisible();
  await travel("formats",.5);
  await expect(page.locator('[data-shape="xml"]')).toBeVisible();
  await expect(page.locator('.stops [data-current]')).toBeVisible();
  await page.locator('[data-format="ndjson"]').hover();
  await expect(page.locator('[data-shape="ndjson"]')).toBeVisible();
  await expect(page.locator('.stops [data-current]')).toContainText("Event log");
  await page.locator(".board").scrollIntoViewIfNeeded();
  await expect(page.locator(".board li").first().locator(".flaps").first()).toHaveText(/^RUST/);
  await page.getByRole("button",{name:"Pause the animation"}).click();
  await expect(root).toHaveAttribute("data-held");
  await noOverflow(page);
});

test("scrolling always moves the page",async({page})=>{
  for (const [width,height] of [[1360,855],[390,844]]) {
    await page.setViewportSize({width,height});
    await page.goto(url());
    await expect(page.locator("html")).toHaveAttribute("data-flight","live",{timeout:20_000});
    const { screens, pinned } = await page.evaluate(()=>({
      screens: document.documentElement.scrollHeight/innerHeight,
      pinned: [...document.querySelectorAll("main *")].filter(item => getComputedStyle(item).position === "sticky").length,
    }));
    expect(pinned).toBe(0);
    expect(screens).toBeLessThan(9);
  }
});

test("shows a still picture without WebGL",async({page})=>{
  await page.addInitScript(()=>{ HTMLCanvasElement.prototype.getContext = () => null; });
  await page.goto(url());
  await expect(page.locator(".landscape")).toBeVisible();
  await expect(page.locator("html")).not.toHaveAttribute("data-flight");
  await expect(page.locator('[data-demo="warehouse"] .out')).toContainText("SO-1042,VLV-10,25.5");
});

test.describe("on a phone",()=>{
  test.use({viewport:{width:390,height:844},screen:{width:390,height:844},isMobile:true,hasTouch:true});
  test("plays films of the flight instead of drawing it",async({page})=>{
    const assets:string[] = [];
    page.on("request",r=>assets.push(r.url()));
    await page.goto(url());
    const playing = page.locator("#clips [data-current] video[data-playing]");
    await expect(playing).toHaveAttribute("src",/hero-light\.mp4$/);
    await page.evaluate(()=>document.querySelector("#formats")!.scrollIntoView({behavior:"instant"}));
    await expect(playing).toHaveAttribute("src",/formats-light\.mp4$/);
    await page.getByRole("button",{name:"Pause the animation"}).click();
    await expect(playing).toHaveJSProperty("paused",true);
    await expect.poll(()=>page.locator("#clips video").count()).toBeLessThan(3);
    expect(assets.filter(link=>/\.(glb|relief|wasm)/.test(link))).toEqual([]);
    await noOverflow(page);
  });
});

test("WCAG checks on the live home page",async({page})=>{
  await page.goto(url());
  await expect(page.locator("html")).toHaveAttribute("data-flight","live",{timeout:20_000});
  for (const [width,height] of [[390,844],[320,660],[1360,852]]) {
    await page.setViewportSize({width,height});
    await noOverflow(page);
  }
  // Let the opening animations settle before measuring contrast.
  await page.waitForTimeout(1_600);
  const {violations} = await new AxeBuilder({page}).withTags(["wcag2a","wcag2aa","wcag21a","wcag21aa"]).analyze();
  expect(violations.map(rule=>({rule:rule.id,nodes:rule.nodes.slice(0,3).map(n=>[n.target,n.failureSummary])}))).toEqual([]);
});
