import { AxeBuilder } from "@axe-core/playwright";
import { hosts, shapes } from "../src/lib/voyage.mjs";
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
  await page.locator(".rack").evaluate(rack=>rack.scrollIntoView({block:"end",behavior:"instant"}));
  const place = await page.evaluate(()=>scrollY);
  for (const {id,system} of shapes) {
    await page.locator(`[data-format="${id}"]`).hover();
    await expect(page.locator(`[data-shape="${id}"]`)).toBeVisible();
    await expect(page.locator("[data-shape]:visible")).toHaveCount(1);
    await expect(page.locator('.stops [data-current]')).toContainText(system);
  }
  // The formats stay under the pointer, whatever they show.
  expect(await page.evaluate(()=>scrollY)).toBe(place);
  await page.locator("#hosts").scrollIntoViewIfNeeded();
  await expect(page.locator("#hosts a")).toHaveCount(hosts.length);
  await page.getByRole("button",{name:"Pause the animation"}).click();
  await expect(root).toHaveAttribute("data-held");
  await noOverflow(page);
});

test("a click on a note selects its text",async({page})=>{
  await page.goto(url());
  await expect(page.locator("html")).toHaveAttribute("data-flight","live",{timeout:20_000});
  await page.locator("#manifest").scrollIntoViewIfNeeded();
  const note = page.locator('[data-demo="warehouse"] .log li').last();
  await expect(note).toBeVisible({timeout:20_000});
  await note.click({clickCount:3});
  expect((await page.evaluate(()=>getSelection()!.toString())).trim()).toBe(await note.innerText());
});

test("a picture of the flight is there before the flight",async({page})=>{
  await page.route(/\.glb/,()=>{});
  await page.goto(url());
  await expect(page.locator(".landscape")).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("data-flight","boarding");
  await expect(page.getByRole("link",{name:"Open playground"}).first()).toBeInViewport();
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
  test("runtime guides and the streaming result stay readable on small screens",async({page})=>{
    await page.goto(url());
    for (const width of [320,390,430]) {
      await page.setViewportSize({width,height:844});
      for (const [name,version,detail,path] of hosts) {
        const guide = page.locator("#hosts a").filter({hasText:name});
        await expect(guide).toHaveAttribute("href",new URL(url(path.slice(1))).pathname);
        await expect(guide.locator("strong")).toContainText([name,version].filter(Boolean).join(" · "));
        await expect(guide.getByText(detail,{exact:true})).toBeVisible();
      }
      await noOverflow(page);
    }
    await page.getByRole("link",{name:"Explore this benchmark"}).click();
    await expect(page.locator("#workload")).toHaveValue("json-stream");
  });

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
