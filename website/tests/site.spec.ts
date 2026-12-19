import { pathToFileURL } from "node:url";
import { resolve } from "node:path";
import { test, expect, url, noOverflow, done, edit } from "./site";
import builds from "../src/generated/downloads.json" with { type:"json" };
import bench from "../src/generated/benchmarks.json" with { type:"json" };
import { installer, verifyArgs } from "../src/lib/install.mjs";
import { production } from "../src/site.mjs";

test("the homepage stays light, plays the film on request and opens its real example",async({page})=>{
  const assets:string[] = [];
  page.on("request",r=>assets.push(r.url()));
  await page.goto(url());
  await expect(page.getByRole("heading",{level:1})).toContainText("Give your data");
  await expect(page.locator("#film")).not.toHaveAttribute("src",/.+/);
  expect(assets.filter(link=>link.includes(".wasm")||link.includes(".mp4")||link.includes("lab-ui"))).toEqual([]);
  await page.locator('[data-choice="dispatch"]').click();
  await expect(page.locator('[data-demo="dispatch"]')).toBeVisible();
  await page.locator("#watch").click();
  await expect(page.locator("#premiere")).toBeVisible();
  await expect.poll(()=>page.locator("#film").evaluate((el:HTMLVideoElement)=>el.currentTime)).toBeGreaterThan(.1);
  expect(await page.locator("#film").evaluate((el:HTMLVideoElement)=>el.duration)).toBeCloseTo(36,1);
  await page.keyboard.press("Escape");
  await expect(page.locator("#film")).toHaveJSProperty("paused",true);
  await page.locator("#watch").click();
  await page.getByText("Try the film’s example").click();
  await done(page);
  await expect(page.locator("#result-editor")).toContainText("OSLO,0.75");
  await noOverflow(page);
});

test("mobile navigation and the theme follow readers into the docs",async({page})=>{
  await page.setViewportSize({width:375,height:812});
  await page.goto(url());
  await noOverflow(page);
  await page.getByLabel("Toggle dark mode").click();
  await page.getByLabel("Navigation",{exact:true}).click();
  await page.getByRole("link",{name:"Docs",exact:true}).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
  await expect(page.locator("h1")).toHaveText("Lina documentation");
  await noOverflow(page);
  await page.locator("button[popovertarget='starlight__sidebar']").click();
  await page.getByRole("navigation",{name:"Main"}).getByRole("link",{name:"Tutorial",exact:true}).click();
  await expect(page.locator("#live")).toContainText("Live");
  await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
  await noOverflow(page);
});

test("the docs have a single tutorial in main navigation, with no second course in the sidebar",async({page})=>{
  await page.goto(url("guide/"));
  const sidebar = page.locator("#starlight__sidebar");
  await expect(sidebar).toBeVisible();
  await expect(sidebar.getByRole("link",{name:/tutorial/i})).toHaveCount(0);
  await expect(sidebar).not.toContainText("Order pipeline");
  const link = page.getByRole("navigation",{name:"Main"}).getByRole("link",{name:"Tutorial",exact:true});
  await expect(link).toHaveCount(1);
  await link.click();
  await expect(page.locator("#live")).toContainText("Live");
  expect(page.url().split("#")[0]).toBe(url("tutorial/"));
});

test("the function finder supports keyboard lookup, overloads and links to the correct editor",async({page})=>{
  await page.goto(url("reference/#lina-core/%2B%2B"));
  await expect(page.locator("#entry-name")).toHaveText("++");
  await page.locator("#show-overloads").click();
  await expect(page.locator("#show-overloads")).toHaveAttribute("aria-expanded","true");
  await page.keyboard.press("/");
  await expect(page.locator("#function-query")).toBeFocused();
  await page.keyboard.insertText("map");
  await expect(page.locator("#entry-name")).toHaveText("map");
  await page.locator("#module").selectOption("lina::Core");
  await expect(page.locator("#entry-module")).toHaveText("lina::Core");
  await page.locator("#function-query").fill("no such method zzz");
  await expect(page.locator("#no-entry")).toBeVisible();
  await page.locator("#reset-search").click();
  await page.locator("#function-query").fill("map");
  await page.locator("#try-function").click();
  await done(page);
  await expect(page.locator("#result-editor")).toContainText("A1");
});

test("the phone reference opens, preserves a filter and identifies CLI examples",async({page})=>{
  await page.setViewportSize({width:360,height:740});
  await page.goto(url("reference/"));
  await page.locator("#function-query").fill("currentMilliseconds");
  await page.locator("#function-query").press("Enter");
  await expect(page.locator("#entry-name")).toHaveText("currentMilliseconds");
  await expect(page.locator("#use-cli")).toBeVisible();
  await expect(page.locator("#try-function")).toBeHidden();
  await noOverflow(page);
  await page.locator("#go-back").click();
  await expect(page.locator("#function-query")).toHaveValue("currentMilliseconds");
});

test("download methods expose the right commands, copy actions and guides",async({page})=>{
  await page.goto(url("download/"));
  await page.setViewportSize({width:320,height:680});
  const commands = {
    Homebrew: "brew install zendevnomad/tap/lina",
    Scoop: "scoop install zendevnomad/lina",
    Nix: "nix profile add git+https://github.com/zenDevNomad/lina-lang.git",
    Docker: `docker run --rm ghcr.io/zendevnomad/lina-lang:${builds.version}`,
    Cargo: `--tag cli-${builds.version} lina-cli lina-lsp`,
  };
  await page.evaluate(()=>Object.defineProperty(navigator,"clipboard",{value:{
    writeText: async(value:string)=>{ document.body.dataset.copied=value; },
  }}));
  for (const [name,command] of Object.entries(commands)) {
    await page.getByRole("button",{name,exact:true}).click();
    const panel=page.locator("[data-instructions]:visible");
    await expect(panel.locator("code")).toContainText(command);
    await panel.getByRole("button",{name:`Copy ${name} command`}).click();
    await expect(page.locator("body")).toHaveAttribute("data-copied",await panel.locator("code").innerText());
    await expect(panel.getByRole("link")).toHaveAttribute("href",/installation\/#.+/);
    await noOverflow(page);
  }
  await page.getByRole("link",{name:"Python",exact:true}).click();
  await expect(page.locator("main")).toContainText("#subdirectory=bindings/python");
});

test("download selectors always agree with the digest, archive and commands",async({page})=>{
  await page.goto(url("download/"));
  await expect(page.locator(".build-version code")).toHaveText(builds.revision.slice(0,12));
  await expect(page.getByRole("link",{name:"Rust source for this build"})).toHaveAttribute("href",production+"/cli/"+builds.source.file);
  for (const item of builds.downloads) {
    const {os}=installer(item);
    await page.locator(`[data-os="${os}"]`).click();
    const chip=page.locator(`[data-choice="${item.target}"]`);
    if (await chip.isVisible()) await chip.click();
    const archive=page.locator("a[download]:visible");
    const signature = page.locator(".build-card:visible details").first();
    const checksum = page.locator(".build-card:visible details").nth(1);
    await signature.locator("summary").click();
    await expect(signature.locator("code")).toHaveText(["gh", ...verifyArgs(item.file)].join(" "));
    await checksum.locator("summary").click();
    await expect(checksum.locator("code")).toHaveText(item.sha256);
    await expect(page.locator('[data-system-note="mac"]')).toBeVisible({visible:os==="mac"});
    await expect(page.locator('[data-system-note="windows"]')).toBeVisible({visible:os==="windows"});
    await expect(archive).toHaveAttribute("href",production+"/cli/"+item.file);
    const stem = item.file.replace(/\.(zip|tar\.gz)$/, "");
    await expect(page.locator("pre:visible")).toContainText(stem);
    await expect(page.locator("pre:visible")).not.toContainText("codesign");
    await noOverflow(page);
  }
  await page.getByText("Source archive SHA-256").click();
  await expect(page.getByText(builds.source.sha256)).toBeVisible();
  await noOverflow(page);
  await page.setViewportSize({width:360,height:740});
  await noOverflow(page);
  await page.locator("#arch-help").click();
  await expect(page.locator("#processor")).toBeVisible();
});

test("search the documentation for the playground guide",async({page})=>{
  await page.goto(url("docs/"));
  await page.getByRole("button",{name:/^Search/}).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox").fill("Using the playground");
  await expect(dialog.getByRole("link",{name:"Using the playground",exact:true}).first()).toHaveAttribute("href",/\/tools\/playground\//);
});

test("benchmark controls keep warm flows separate from CLI timings",async({page})=>{
  await page.goto(url("benchmarks/"));
  await expect(page.getByRole("heading",{level:1})).toContainText("Fast transforms");
  const bars = page.locator("#exp-bars .bar-row");
  const filter = bench.workloads.find(w=>w.id==="json-filter")!;
  const cli = bench.engines.filter(e=>!e.sharedJvm);
  const transform = bench.engines.find(e=>e.sharedJvm && !e.id.endsWith("lina"))!;
  const scope = (id:string)=>page.locator(`[data-scope="${id}"]`);
  const metric = (id:string)=>page.locator(`[data-metric="${id}"]`);
  await expect(bars).toHaveCount(cli.filter(e=>e.id in filter.results).length);
  await expect(page.locator("#code-lina")).toContainText("%lina 0.1");
  await expect(page.locator("#code-other")).not.toBeEmpty();

  await scope("all").click();
  await expect(bars).toHaveCount(Object.keys(filter.results).length);
  await page.locator(`#compare-tabs [data-engine="${transform.id}"]`).click();
  await expect(page.locator("#code-lina")).toContainText("<lina:transform");
  await expect(page.locator("#code-other")).toContainText("<ee:transform>");
  await metric("rss").click();
  await expect(bars).toHaveCount(cli.filter(e=>e.id in filter.results).length);
  await scope("warm").click();
  await expect(metric("rss")).toBeDisabled();
  await expect(metric("time")).toHaveAttribute("aria-pressed","true");
  await expect(bars).toHaveCount(2);
  await expect(page.locator("#compare-tabs button")).toHaveCount(1);
  await expect(page.locator('[data-workload="startup"]')).toBeHidden();
  await page.locator('[data-workload="json-join"]').click();
  await expect(page.locator("#code-lina")).toContainText("vars.customers");
  await expect(page.locator("#code-other")).toContainText("vars.customers");
  await expect(page.locator("[data-flow-case]")).toHaveCount(bench.workloads.filter(w=>transform.id in w.results).length+1);
  await expect(page.locator('[data-flow-case="api-small"]')).toContainText("25 orders");

  await scope("cli").click();
  await expect(page.locator("#code-lina")).not.toContainText("<lina:transform");
  await metric("rss").click();
  await expect(page.locator("#exp-bars")).toContainText("MiB");
  await page.getByRole("button",{name:"Log",exact:true}).click();
  await page.getByRole("button",{name:"Multi-format",exact:true}).click();
  await page.locator('[data-workload="xml-to-xml"]').click();
  const xml = bench.workloads.find(w=>w.id==="xml-to-xml")!;
  await expect(bars).toHaveCount(cli.filter(e=>e.id in xml.results).length);
  await expect(page.locator("#exp-bars")).toContainText("XSLT");
  await page.locator('[data-category="Startup"]').click();
  await scope("warm").click();
  await expect(page.locator('[data-category="All"]')).toHaveAttribute("aria-pressed","true");
  await expect(bars).toHaveCount(2);
  await noOverflow(page);
});

test("scaling and matrix show measured values for each runtime",async({page})=>{
  await page.goto(url("benchmarks/"));
  const lines=page.locator("#scaling-svg path.series-line");
  const series=bench.engines.filter(e=>bench.scaling.every(p=>e.id in p.results));
  const baseline=series.find(e=>e.sharedJvm && e.id.endsWith("lina"))!;
  await expect(lines).toHaveCount(series.length-1);
  await page.locator('[data-series="yq"]').click();
  await expect(lines).toHaveCount(series.length);
  await page.locator('[data-scaling-metric="rss"]').click();
  await expect(lines).toHaveCount(series.filter(e=>!e.sharedJvm).length);
  await expect(page.locator(`[data-series="${baseline.id}"]`)).toBeDisabled();
  await page.locator('[data-scaling-metric="time"]').click();
  for (const engine of series.filter(e=>!e.sharedJvm)) await page.locator(`[data-series="${engine.id}"]`).click();
  await expect(lines).toHaveCount(2);
  await page.locator('[data-scaling-metric="rss"]').click();
  await expect(lines).toHaveCount(1);
  await expect(page.locator('[data-series="lina"]')).toBeDisabled();

  const rows=page.locator("#matrix-body tr");
  await expect(rows).toHaveCount(bench.workloads.length);
  const filter=rows.nth(bench.workloads.findIndex(w=>w.id==="json-filter"));
  await expect(filter.locator(".best")).toHaveCount(2);
  const connector=filter.locator("td").nth(1+bench.engines.indexOf(baseline));
  await expect(connector).toContainText("1.00×");
  await page.locator('[data-matrix-metric="rss"]').click();
  await expect(connector).toHaveText("—");
  await expect(filter).toContainText("MiB");
  await noOverflow(page);
});

test("playground exposes single-file offline HTML download and runs directly over file://",async({page,browser})=>{
  await page.goto(url("playground/"));
  await done(page);
  await page.locator("#offline-info").click();
  const modal = page.locator("#offline-dialog");
  await expect(modal).toBeVisible();
  await expect(modal.locator('a[download="lina-playground.html"]')).toHaveAttribute("href",/lina-playground\.html$/);
  await page.locator("#close-offline").click();
  await expect(modal).toBeHidden();

  // Open the generated single-file HTML directly via file:// (zero server, zero network!)
  if (!process.env.TEST_SITE) {
    const offlineCtx = await browser.newContext({ offline: true });
    const offlinePage = await offlineCtx.newPage();
    const errors: string[] = [];
    offlinePage.on("pageerror", e => errors.push(e.message));
    const requests: string[] = [];
    offlinePage.on("request", r => { if (/^https?:/.test(r.url())) requests.push(r.url()); });
    const fileUrl = pathToFileURL(resolve("dist/playground/lina-playground.html")).href;
    await offlinePage.goto(fileUrl);
    await done(offlinePage);
    await expect(offlinePage.locator("#result-editor")).toContainText("LN-204");
    await expect(offlinePage.locator("#result-editor")).toContainText("38.5");
    expect(offlinePage.workers()).toHaveLength(1);
    // Pause the worker during its next job. The editor must stay responsive
    // and be able to discard the blocked worker and load a fresh copy.
    await offlinePage.workers()[0].evaluate(() => { self.onmessage = () => {}; });
    const script = offlinePage.locator("#script-editor");
    await edit(script, "1 + 1");
    await expect(offlinePage.locator("#run")).toHaveAttribute("data-running", "true");
    await offlinePage.locator("#run").click();
    await expect(offlinePage.locator("#status")).toContainText("Stopped");
    await edit(script, "40 + 2");
    await expect(offlinePage.locator("#result-editor")).toContainText("42");
    expect(requests).toEqual([]);
    expect(errors).toEqual([]);
    await offlineCtx.close();
  }
});

test("documentation examples carry the named inputs into the playground",async({page})=>{
  await page.goto(url("tools/playground/"));
  const link = page.getByRole("link",{name:"Try it in the playground"}).first();
  await expect(link).toHaveAttribute("href",/#workspace=/);
  await link.click();
  await done(page);
  await expect(page.locator("#result-editor")).toContainText("38.5");
  await noOverflow(page);
});
