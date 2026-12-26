import { AxeBuilder } from "@axe-core/playwright";
import { formats, hosts } from "../src/lib/home.mjs";
import { test, expect, url, noOverflow, done } from "./site";

test("the home page stays light and opens its example in the playground",async({page})=>{
  const assets:string[] = [];
  page.on("request",r=>assets.push(r.url()));
  await page.goto(url());
  await expect(page.getByRole("heading",{level:1})).toContainText("Give every system");
  expect(assets.filter(link=>/\.(wasm|mp4)|lab-ui/.test(link))).toEqual([]);
  await page.locator('[data-choice="erp"]').click();
  const example = page.locator('[data-example="erp"]');
  await expect(example).toBeVisible();
  await expect(page.locator("#machine")).toContainText("XML");
  await expect(page.locator("#machine img")).toHaveAttribute("src",/json-xml\.webp$/);
  await noOverflow(page);
  await example.getByRole("link",{name:"Open in playground"}).click();
  await done(page);
  await expect(page.locator("#result-editor")).toContainText("SO-1042");
});

test("each step shows where its values go",async({page})=>{
  await page.goto(url());
  const example = page.locator('[data-example="warehouse"]');
  const step = (text:string)=>example.getByRole("button",{name:text});
  const lit = example.locator("[data-mark][data-on]");
  // Without motion, the page shows the finished rows.
  await expect(step("map turns")).toHaveAttribute("aria-pressed","true");
  await expect(lit.filter({hasText:"25.5"})).toBeVisible();
  await step("filter drops").click();
  await expect(step("filter drops")).toHaveAttribute("aria-pressed","true");
  await expect(lit.filter({hasText:"GSK-04"})).toHaveCSS("text-decoration-line","line-through");
  await expect(example.locator("svg [data-on] path.flow")).toHaveCount(3);
  // A line ends in the row of its value.
  const gap = await example.evaluate(box=>{
    const row = [...box.querySelectorAll('[data-on][data-mark^="via"]')][0].getBoundingClientRect();
    const end = box.querySelector("svg [data-on] circle:last-of-type")!.getBoundingClientRect();
    return Math.abs((row.top+row.bottom)/2-(end.top+end.bottom)/2);
  });
  expect(gap).toBeLessThan(1.5);
});

test("every format appears under the pointer and stays",async({page})=>{
  await page.goto(url());
  const views = page.locator("[data-view]:visible"), shape = page.locator("[data-shape]:visible");
  await page.locator("#formats .names").scrollIntoViewIfNeeded();
  const place = await page.evaluate(()=>scrollY);
  for (const {id,name} of formats) {
    await page.locator(`[data-format="${id}"]`).hover();
    await expect(views).toHaveCount(1);
    await expect(views).toHaveAttribute("data-view",id);
    await expect(shape).toHaveAttribute("data-shape",id);
    await expect(views.locator("figcaption").last()).toContainText(name);
    await expect(page.locator('[data-format][aria-pressed="true"]')).toHaveText(name);
  }
  // Nothing moves, whatever the page shows.
  expect(await page.evaluate(()=>scrollY)).toBe(place);
  await page.getByRole("button",{name:"YAML"}).click();
  await page.locator("#formats h2").hover();
  await expect(views).toHaveAttribute("data-view","yaml");
  await views.getByRole("link",{name:"Open in playground"}).click();
  await done(page);
  await expect(page.locator("#result-editor")).toContainText("- order: SO-1042");
});

test("guides, benchmark and install command",async({page,context})=>{
  await context.grantPermissions(["clipboard-read","clipboard-write"]);
  await page.goto(url());
  await page.getByRole("button",{name:"Copy the Homebrew command"}).click();
  await expect(page.getByRole("status")).toHaveText("Copied");
  for (const [name,,,path] of hosts) {
    await expect(page.getByRole("link",{name:`${name} guide`})).toHaveAttribute("href",new URL(url(path.slice(1))).pathname);
  }
  await page.getByRole("link",{name:"Explore this benchmark"}).click();
  await expect(page.locator("#workload")).toHaveValue("json-stream");
});

test.describe("with motion",()=>{
  test.use({reducedMotion:"no-preference"});
  test("goes through the example once and keeps the machine running",async({page})=>{
    await page.goto(url());
    const film = page.locator("#machine video");
    const paused = ()=>film.evaluate((video:HTMLVideoElement)=>video.paused);
    await expect(film).toHaveAttribute("data-ready","");
    await expect(film).toHaveAttribute("src",/json-csv-light\.mp4$/);
    const last = page.locator('[data-example="warehouse"] .notes button').last();
    await expect(last).toHaveAttribute("aria-pressed","true");
    // The film is long, because browsers hold a frame whenever a film starts over.
    expect(await film.evaluate((video:HTMLVideoElement)=>video.duration)).toBeGreaterThan(120);
    // The machine never stops by itself.
    await page.waitForTimeout(3000);
    expect(await paused()).toBe(false);
    await page.getByRole("button",{name:"Pause the machine"}).click();
    await expect.poll(paused).toBe(true);
    await page.getByRole("button",{name:"Run the machine"}).click();
    await expect.poll(paused).toBe(false);
    // A click on the machine doubles its speed for a moment.
    const rate = ()=>film.evaluate((video:HTMLVideoElement)=>video.playbackRate);
    await page.getByRole("button",{name:"Speed up the machine"}).click();
    expect(await rate()).toBe(2);
    await expect.poll(rate).toBe(1);
    // It rests while nobody sees it.
    await page.locator("#hosts").scrollIntoViewIfNeeded();
    await expect.poll(paused).toBe(true);
    await page.locator("#machine").scrollIntoViewIfNeeded();
    await expect.poll(paused).toBe(false);
    await page.locator('[data-choice="stock"]').click();
    await expect(film).toHaveAttribute("src",/csv-json-light\.mp4$/);
    await expect(film).toHaveAttribute("data-ready","");
    await page.getByLabel("Toggle dark mode").click();
    await expect(film).toHaveAttribute("src",/csv-json-dark\.mp4$/);
  });
  test("the cogs of the benchmark roll for the measured time",async({page})=>{
    await page.goto(url());
    await page.locator("#replay").scrollIntoViewIfNeeded();
    await page.getByRole("button",{name:"Run again"}).click();
    const rolls = await page.locator("#speed tr[data-ms]").evaluateAll(rows=>rows.map(row=>({
      measured:Number((row as HTMLElement).dataset.ms),
      shown:row.querySelector("svg")!.getAnimations().at(-1)!.effect!.getTiming().duration,
    })));
    expect(rolls).toHaveLength(6);
    for (const {measured,shown} of rolls) expect(shown).toBe(measured);
  });
});

test.describe("on a phone",()=>{
  test.use({viewport:{width:390,height:844},screen:{width:390,height:844},isMobile:true,hasTouch:true});
  test("fits small screens and reacts to taps",async({page})=>{
    await page.goto(url());
    for (const width of [320,360,390,430]) {
      await page.setViewportSize({width,height:844});
      await noOverflow(page);
      const cut = await page.evaluate(()=>[...document.querySelectorAll(".install,.choices button,.names button,.speed :is(th,td),.pane figcaption")]
        .filter(box=>box.scrollWidth>box.clientWidth+1).map(box=>box.className+box.textContent));
      expect(cut,`${width} px`).toEqual([]);
    }
    await page.locator('[data-choice="stock"]').tap();
    await expect(page.locator('[data-example="stock"]')).toBeVisible();
    await page.locator('[data-format="excel"]').tap();
    await expect(page.locator('[data-view="excel"]')).toBeVisible();
    await noOverflow(page);
  });
});

test("WCAG checks on the home page",async({page})=>{
  for (const theme of ["light","dark"]) {
    await page.addInitScript(value=>localStorage.setItem("starlight-theme",value),theme);
    await page.goto(url());
    for (const width of [390,1360]) {
      await page.setViewportSize({width,height:852});
      const {violations} = await new AxeBuilder({page}).withTags(["wcag2a","wcag2aa","wcag21a","wcag21aa"]).analyze();
      expect(violations.map(rule=>({theme,width,rule:rule.id,nodes:rule.nodes.slice(0,4).map(n=>[n.target,n.failureSummary])}))).toEqual([]);
    }
  }
});
