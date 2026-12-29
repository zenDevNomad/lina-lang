import { AxeBuilder } from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { formats, guides, mistakes, platforms } from "../src/lib/home.mjs";
import { test, expect, url, noOverflow, done } from "./site";

test("the home page stays light and opens its example in Studio",async({page})=>{
  const assets:string[] = [];
  page.on("request",r=>assets.push(r.url()));
  await page.goto(url());
  await expect(page.getByRole("heading",{level:1})).toContainText("Give every system");
  expect(assets.filter(link=>/\.(wasm|webp)|lab-ui/.test(link))).toEqual([]);
  await expect(page.locator(".hero")).toHaveAttribute("data-live","");
  for (const icon of await page.locator(".actions .glyph").all()) await expect(icon).toHaveCSS("opacity","1");
  await page.locator('[data-choice="erp"]').click();
  const example = page.locator('[data-example="erp"]');
  await expect(example).toBeVisible();
  await expect(page.locator('[data-example="warehouse"]')).toBeHidden();
  await noOverflow(page);
  await example.getByRole("link",{name:"Open in Studio"}).click();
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
  const views = page.locator("[data-view][data-shown]");
  await page.locator("#formats .names").scrollIntoViewIfNeeded();
  const place = await page.evaluate(()=>scrollY);
  for (const {id,name} of formats) {
    await page.locator(`[data-format="${id}"]`).hover();
    await expect(views).toHaveCount(1);
    await expect(views).toHaveAttribute("data-view",id);
    await expect(views.locator("figcaption").last()).toContainText(name);
    await expect(page.locator('[data-format][aria-pressed="true"]')).toHaveText(name);
  }
  // Nothing moves, whatever the page shows.
  expect(await page.evaluate(()=>scrollY)).toBe(place);
  await page.getByRole("button",{name:"YAML",exact:true}).click();
  await page.locator("#formats h2").hover();
  await expect(views).toHaveAttribute("data-view","yaml");
  await views.getByRole("link",{name:"Open in Studio"}).click();
  await done(page);
  await expect(page.locator("#result-editor")).toContainText("- order: SO-1042");
});

test("the terminal answers both mistakes and their repairs",async({page})=>{
  await page.goto(url());
  const script = page.locator('[data-spot="script"]'), data = page.locator('[data-spot="data"]');
  const terminal = page.locator("[data-log][data-shown]"), next = page.locator("#next");
  await expect(script).toHaveText(mistakes.flaw);
  await expect(terminal).toContainText(mistakes.check.error);
  await next.click();
  await expect(script).toHaveText(mistakes.repair);
  await expect(data).toHaveText('"one"');
  await expect(terminal).toContainText(mistakes.run.error);
  await expect(next).toHaveText("Fix the data");
  await next.click();
  await expect(data).toHaveText("1");
  await expect(terminal).toContainText(mistakes.done.expected);
  await next.click();
  await expect(script).toHaveText(mistakes.flaw);
  await expect(data).toHaveText('"one"');
  await page.locator('[data-step="2"]').click();
  await expect(terminal).toContainText(mistakes.done.expected);
});

test("guides, benchmark and install command",async({page,context})=>{
  await context.grantPermissions(["clipboard-read","clipboard-write"]);
  await page.goto(url());
  await page.getByRole("button",{name:"Copy the Homebrew command"}).click();
  await expect(page.getByRole("status")).toHaveText("Copied");
  for (const {name, page:path} of guides) {
    await expect(page.getByRole("link",{name:`${name} guide`})).toHaveAttribute("href",new URL(url(path.slice(1))).pathname);
  }
  await page.getByRole("button",{name:"Join two files"}).click();
  await expect(page.locator("[data-case]:not([hidden])")).toHaveAttribute("data-case","json-join");
  await page.getByRole("link",{name:/^All \d+ tools/}).click();
  await expect(page.locator("#workload")).toHaveValue("json-join");
});

// Keep timers paused until the section's IntersectionObserver starts the animation.
async function openWithPausedClock(page:Page) {
  await page.clock.install({time:0});
  await page.clock.pauseAt(60_000);
  await page.goto(url());
}

test.describe.serial("with motion",()=>{
  test.use({reducedMotion:"no-preference",deviceScaleFactor:0.25});
  test("the hero goes through its shapes once and can be paused",async({page})=>{
    test.setTimeout(120000);
    await page.goto(url());
    const hero = page.locator(".hero");
    // Sample actual frame opportunities, even on a slow software renderer.
    const draws = ()=>page.evaluate(async()=>{
      const draw = WebGL2RenderingContext.prototype.drawArrays;
      let count = 0;
      WebGL2RenderingContext.prototype.drawArrays = function(...input) { count++; return draw.apply(this,input); };
      try {
        for (let i=0; i<6; i++) await new Promise(requestAnimationFrame);
        return count;
      } finally {
        WebGL2RenderingContext.prototype.drawArrays = draw;
      }
    });
    const [play,pause] = [page.locator("#again .glyph").first(),page.locator("#again .glyph").last()];
    await expect(hero).toHaveAttribute("data-live","");
    await expect(pause).toHaveCSS("opacity","1");
    await expect(play).toHaveCSS("opacity","0");
    await page.getByRole("button",{name:"Pause the animation"}).click();
    await expect(play).toHaveCSS("opacity","1");
    await expect(pause).toHaveCSS("opacity","0");
    await expect.poll(draws,{timeout:25000}).toBe(0);
    await page.getByRole("button",{name:"Play the animation"}).click();
    await expect.poll(draws).toBeGreaterThan(0);
    // It waits while nobody sees it.
    await page.locator("#hosts").scrollIntoViewIfNeeded();
    await expect.poll(draws,{timeout:25000}).toBe(0);
    await expect(hero).toHaveAttribute("data-playing","");
    await page.evaluate(()=>scrollTo({top:0,behavior:"instant"}));
    // At the end it rests, and a click starts it again.
    await expect(hero).not.toHaveAttribute("data-playing",{timeout:90000});
    await expect.poll(draws,{timeout:25000}).toBe(0);
    await page.getByRole("button",{name:"Play the animation"}).click();
    await expect(hero).toHaveAttribute("data-playing","");
  });
  test("goes through the example once",async({page})=>{
    await openWithPausedClock(page);
    const stepMs = 2600;
    const notes = page.locator('[data-example="warehouse"] .notes button');
    await expect(notes.first()).toHaveAttribute("aria-pressed","true");
    await page.locator("#example .panes").first().scrollIntoViewIfNeeded();
    await expect(notes.first()).toHaveAttribute("data-playing","");
    await page.clock.fastForward(stepMs);
    await expect(notes.nth(1)).toHaveAttribute("aria-pressed","true");
    await expect(page.locator(".parcel").first()).toBeVisible();
    await page.clock.fastForward(stepMs);
    await expect(notes.last()).toHaveAttribute("aria-pressed","true");
    await page.clock.fastForward(stepMs);
    await expect(notes.last()).toHaveAttribute("aria-pressed","true");
    await expect(page.locator(".parcel")).toHaveCount(0);
  });
  test("scrolling shows the first formats until someone chooses one",async({page})=>{
    await page.goto(url());
    const view = page.locator("[data-view][data-shown]"), place = (share:number)=>page.evaluate(share=>{
      scrollBy({top:document.querySelector(".views")!.getBoundingClientRect().top-innerHeight*share,behavior:"instant"});
      return new Promise(requestAnimationFrame);
    },share);
    await place(.5);
    await expect(view).not.toHaveAttribute("data-view",formats[0].id);
    await page.getByRole("button",{name:"Avro",exact:true}).click();
    await place(.1);
    await expect(view).toHaveAttribute("data-view","avro");
    await expect(page.locator(".flying")).toHaveCount(0);
  });
  test("the benchmark runs for the measured time",async({page})=>{
    await openWithPausedClock(page);
    await page.locator(".results").scrollIntoViewIfNeeded();
    const rows = page.locator("[data-case]:not([hidden]) tr[data-ms]"), busy = page.locator("[data-case]:not([hidden]) tr[data-running]");
    const measured = await rows.evaluateAll(list=>list.map(row=>Number((row as HTMLElement).dataset.ms))), longest = Math.max(...measured);
    await expect(busy).toHaveCount(measured.length);
    await page.clock.fastForward(Math.ceil(longest)+16);
    await expect(busy).toHaveCount(0);
    await page.locator('[data-run][aria-pressed="true"]').click();
    await expect(busy).toHaveCount(measured.length);
    // The slowest row finishes on the first frame at or after its measured time.
    await page.clock.runFor(Math.ceil(longest)-1);
    await expect(rows.nth(measured.indexOf(longest))).toHaveAttribute("data-running","");
    await page.clock.runFor(16);
    await expect(busy).toHaveCount(0);
    // In the end, the table shows the measured times again.
    expect(await rows.locator("[data-time]").allInnerTexts()).toEqual(measured.map(ms=>ms < 100 ? ms.toFixed(1) : ms.toFixed(0)));
  });
});

test.describe("on a phone with motion",()=>{
  test.use({viewport:{width:390,height:844},isMobile:true,hasTouch:true,reducedMotion:"no-preference"});
  test("a tap pauses the hero, and scrolling does not",async({page})=>{
    await page.goto(url());
    const hero = page.locator(".hero");
    await expect(hero).toHaveAttribute("data-live","");
    for (const top of [40,90,20,60]) {
      await page.evaluate(top=>{
        scrollTo({top,behavior:"instant"});
        return new Promise(requestAnimationFrame);
      },top);
    }
    await expect(hero).toHaveAttribute("data-playing","");
    await page.locator("#again").tap();
    await expect(hero).not.toHaveAttribute("data-playing");
    await page.locator("#again").tap();
    await expect(hero).toHaveAttribute("data-playing","");
  });
});

test.describe("on a phone",()=>{
  test.use({viewport:{width:390,height:844},screen:{width:390,height:844},isMobile:true,hasTouch:true});
  test("fits small screens and reacts to taps",async({page})=>{
    await page.goto(url());
    for (const width of [320,360,390,430]) {
      await page.setViewportSize({width,height:844});
      await noOverflow(page);
      const cut = await page.evaluate(()=>[...document.querySelectorAll(".hero h1,.install,.choices button,.names button,.jobs button,.results tbody :is(th,td),.starts strong,.sheet figcaption")]
        .filter(box=>box.scrollWidth>box.clientWidth+1).map(box=>box.className+box.textContent));
      expect(cut,`${width} px`).toEqual([]);
    }
    await page.locator('[data-choice="stock"]').tap();
    await expect(page.locator('[data-example="stock"]')).toBeVisible();
    await page.locator('[data-format="excel"]').tap();
    await expect(page.locator("[data-view][data-shown]")).toHaveAttribute("data-view","excel");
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
      expect(violations.map(rule=>({theme,width,rule:rule.id,nodes:rule.nodes.slice(0,8).map(n=>[n.target,n.failureSummary])}))).toEqual([]);
    }
  }
});

for (const [platform, path, field] of [
  ["SAP S/4HANA", "examples/n8n-sap/", "RequestedQuantity"],
  ["Apache Kafka", "examples/kafka-camel/", "picks"],
]) {
  test(`the ${platform} example opens a runnable Studio project`,async({page})=>{
    await page.goto(url());
    const section = page.getByRole("region",{name:"Integration examples"});
    await section.getByRole("link",{name:new RegExp(platform)}).click();
    await expect(page).toHaveURL(url(path));
    await page.getByRole("link",{name:"Try it in Studio"}).click();
    await done(page);
    await expect(page.locator("#result-editor")).toContainText(field);
    await expect(page.locator("#result-editor")).toContainText("SO-1042");
  });
}

test("the SAP example downloads a workflow ready to import",async({page})=>{
  await page.goto(url("examples/n8n-sap/"));
  const link = page.getByRole("link",{name:"Download the n8n workflow"});
  await expect(link).toHaveAttribute("download","sap-order.json");
  // Chrome's download manager bypasses the static build's request interception.
  const workflow = await link.evaluate(async (a:HTMLAnchorElement) => (await fetch(a.href)).json());
  expect(workflow.nodes.map((node:{type:string})=>node.type)).toEqual([
    "n8n-nodes-base.manualTrigger", "n8n-nodes-base.set", "n8n-nodes-lina.lina",
  ]);
});

test("the browser runs the CLI example locally and carries edits into Studio",async({page,context})=>{
  await context.grantPermissions(["clipboard-read","clipboard-write"]);
  await page.goto(url());
  const local = page.getByRole("region",{name:"Where Lina runs"});
  const script = local.getByRole("textbox",{name:"Lina expression"});
  const output = local.locator("#local-result");
  await local.getByRole("button",{name:"Copy the Lina command"}).click();
  expect(await page.evaluate(()=>navigator.clipboard.readText())).toBe(`lina run '${await script.inputValue()}'`);
  await local.getByRole("button",{name:"Run here"}).click();
  await expect(output).toHaveText('"SO-1042"');
  await context.setOffline(true);
  try {
    await script.fill('["DE", "123"] joinBy "/"');
    await expect(output).toBeEmpty();
    await script.press("Enter");
    await expect(output).toHaveText('"DE/123"');
  } finally {
    await context.setOffline(false);
  }
  const cards = page.getByRole("region",{name:"Integration platforms"}).getByRole("heading",{level:3});
  await expect(cards).toHaveCount(4);
  await expect(cards).toHaveText(platforms.map(({name})=>name));
  await local.getByRole("link",{name:"Open Studio"}).click();
  await done(page);
  await expect(page.locator("#result-editor")).toContainText("DE/123");
});
