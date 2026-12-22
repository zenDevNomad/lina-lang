import { pathToFileURL } from "node:url";
import { resolve } from "node:path";
import { test, expect, url, noOverflow, done, edit } from "./site";
import builds from "../src/generated/downloads.json" with { type:"json" };
import { reports } from "../src/benchmarks.mjs";
const { bench } = reports[0];
import { installer, verifyArgs } from "../src/lib/install.mjs";
import { production } from "../src/site.mjs";

test("the homepage stays light, plays the film on request and opens its real example",async({page})=>{
  const assets:string[] = [];
  page.on("request",r=>assets.push(r.url()));
  await page.goto(url());
  await expect(page.getByRole("heading",{level:1})).toHaveText("Transform data between systems.");
  await expect(page.locator("#film")).not.toHaveAttribute("src",/.+/);
  expect(assets.filter(link=>link.includes(".wasm")||link.includes(".mp4")||link.includes("lab-ui"))).toEqual([]);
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

test("the home example edits the real inputs, runs locally and restores the original result",async({page})=>{
  await page.setViewportSize({width:390,height:844});
  await page.goto(url());
  const csv = page.locator("#parcel-payload");
  const demo = page.locator("#case-parcel");
  const result = demo.getByRole("status");
  const initial = await csv.inputValue();
  const launch = page.locator("#open-example");
  await expect(page.getByRole("link",{name:/Use Lina in your app/})).toHaveAttribute("href",/\/embedding\/$/);
  await expect(page.getByRole("link",{name:"stream large files"})).toHaveAttribute("href",/\/guide\/streaming\/$/);
  await expect(page.getByRole("link",{name:/What’s new in Lina/})).toHaveAttribute("href",/\/reference\/changelog\/$/);
  await expect(page.locator("footer .fine span a")).toHaveText("Maximilian Ralser");
  await expect(csv).toBeInViewport();
  await expect(result).toBeInViewport();
  await expect(launch).toHaveAttribute("href",/#example=parcel$/);
  expect(page.workers()).toHaveLength(0);
  await demo.locator(".edit-hint").click();
  await expect(csv).toBeFocused();
  expect(await csv.evaluate((el:HTMLTextAreaElement) => el.value.slice(el.selectionStart,el.selectionEnd))).toBe("750");
  await page.locator("#add-row").click();
  await expect(result).toContainText('"parcelId": "008"');
  await page.locator("#bad-row").click();
  await expect(result).toContainText("LI006");
  await expect(csv).toHaveValue(initial+"g\n008,2000");
  await page.locator("#bad-row").click();
  await expect(result).toHaveText(/0\.75[\s\S]*"008"/);
  await page.locator("#add-row").click();
  await expect(csv).toHaveValue(initial);
  await csv.fill("id,grams\n009,100");
  await csv.fill("id,grams\n009,1250");
  await expect(result).toContainText('"weightKg": 1.25');
  await expect(page.locator("#bad-row")).toBeHidden();
  await page.locator('[data-choice="types"]').click();
  await expect(page.locator("#case-types [role=status]")).toContainText("LC017");
  await page.locator("#repair").click();
  await expect(page.locator("#case-types [role=status]")).toContainText("0.75");
  await page.locator('[data-choice="parcel"]').click();
  await expect(csv).toHaveValue("id,grams\n009,1250");
  await expect(result).toContainText("1.25");
  await demo.locator(".reset-demo").click();
  await expect(csv).toHaveValue(initial);
  await expect(result).toContainText("0.75");
  await expect(launch).toHaveAttribute("href",/#example=parcel$/);
});

test("homepage mappings, joins and diagnostics open unchanged in the editor",async({page})=>{
  await page.setViewportSize({width:390,height:844});
  for (const [id,action,expected] of [
    ["parcel","","0.75"],["parcel","change","1.234"],["parcel","bad","LI006"],
    ["types","","LC017"],["types","repair","0.75"],["manifest","","Kyoto"],["manifest","change","Vienna"],
  ]) {
    await page.goto(url());
    await page.locator('[data-choice="'+id+'"]').click();
    const demo = page.locator('[data-demo="'+id+'"]');
    if (action==="bad") await page.locator("#bad-row").click();
    if (action==="repair") await page.locator("#repair").click();
    if (action==="change" && id==="manifest") await page.locator("#manifest-routes").fill('{"007":"Vienna","008":"Oslo"}');
    if (action==="change" && id==="parcel") await page.locator("#parcel-payload").fill("id,grams\n005,1234");
    await expect(demo.getByRole("status")).toContainText(expected);
    const message = await demo.locator(".demo-error span").textContent();
    const script = await demo.locator(".script-source pre").innerText();
    const input = await demo.locator("textarea").first().inputValue();
    await page.locator("#open-example").click();
    const error = /^L[CI]/.test(expected);
    await expect(page.locator("#lab")).toHaveAttribute("data-outcome",error ? "error" : "done");
    await expect(page.locator("#script-editor .cm-line")).toHaveText(script.split("\n"));
    await page.locator('[data-switch="inputs"]').click();
    await expect(page.locator("#input-editor .cm-line")).toHaveText(input.split("\n"));
    await page.locator('[data-switch="output"]').click();
    await expect(page.locator(error ? "#status" : "#result-editor")).toContainText(expected);
    if (error) {
      expect(message).toBeTruthy();
      await expect(page.locator("#issue-title")).toHaveText(message!);
      await expect(page.locator("#diagnostic")).not.toContainText(message!);
      await expect(page.locator("#error-help")).toHaveAttribute("href",new RegExp("/reference/error-codes/#"+expected.toLowerCase()+"$"));
      if (id==="types") {
        await page.locator("#jump").click();
        await expect(page.locator("#script-editor .cm-lintRange-error")).toHaveText("p.id / 1000");
      }
    }
    if (id==="manifest") await expect(page.locator("#result-editor")).toContainText("ship:destination");
    await noOverflow(page);
  }
});

test("homepage examples fit at every layout breakpoint",async({page})=>{
  await page.goto(url());
  for (const width of [1440,1024,928,865,768,700,600,428,390,360,320]) {
    await page.setViewportSize({width,height:812});
    for (const id of ["parcel","types","manifest"]) {
      await page.locator('[data-choice="'+id+'"]').click();
      const demo = page.locator('[data-demo="'+id+'"]');
      await expect(demo).toBeVisible();
      await noOverflow(page);
      const blocks = await demo.locator("pre:visible, textarea").evaluateAll(els=>els.map(el=>({
        y:el.getBoundingClientRect().top + scrollY, overflow:el.scrollWidth-el.clientWidth,
      })));
      expect(blocks.every(block=>block.overflow<=1)).toBe(true);
      if (width <= 700 && id==="parcel") {
        expect(blocks[0].y).toBeLessThan(600);
        expect(blocks[2].y).toBeLessThan(blocks[1].y);
      }
    }
  }
});

test("mobile navigation and the theme follow readers into the docs",async({page})=>{
  await page.setViewportSize({width:375,height:812});
  await page.goto(url());
  await noOverflow(page);
  await page.getByLabel("Toggle dark mode").click();
  await page.getByLabel("Navigation",{exact:true}).click();
  await page.getByRole("link",{name:"Docs",exact:true}).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
  await expect(page.locator("h1")).toHaveText("Documentation");
  await expect(page.locator(".get-lina span")).toBeInViewport();
  await noOverflow(page);
  await page.locator("button[popovertarget='starlight__sidebar']").click();
  const menu = page.getByRole("navigation",{name:"Main"});
  await expect(menu.getByRole("link",{name:"Benchmarks"})).toBeInViewport();
  await menu.getByRole("link",{name:"Tutorial",exact:true}).click();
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
  await page.goBack();
  await expect(page.locator("#function-query")).toHaveValue("currentMilliseconds");
  await expect(page.locator("#function-list a").first()).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.locator(".see-also a").first()).toBeVisible();
  await page.locator("#go-back").click();
  await expect(page.locator("#function-query")).toHaveValue("currentMilliseconds");
});

test("download methods expose the right commands, copy actions and guides",async({page})=>{
  await page.goto(url("download/"));
  await page.setViewportSize({width:320,height:680});
  const commands = {
    Homebrew: "brew install zendevnomad/tap/lina",
    Scoop: "scoop install zendevnomad/lina",
    Nix: "nix profile add github:zenDevNomad/lina-lang/",
    Cargo: `--tag v${builds.version} lina-cli lina-lsp`,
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
  await expect(page.locator(".download-hero")).toContainText(builds.version);
  await expect(page.locator(".steps").getByRole("link",{name:"parcel quickstart"})).toHaveAttribute("href",/getting-started\/quickstart\/$/);
  await expect(page.locator(".verification:visible")).toHaveCount(0);
  await page.locator(".signature summary").click();
  await expect(page.locator(".build-version code")).toHaveText(builds.revision.slice(0,12));
  await expect(page.getByRole("link",{name:"Rust source for this build"})).toHaveAttribute("href",production+"/cli/"+builds.source.file);
  for (const item of builds.downloads) {
    const {os}=installer(item);
    await page.locator(`[data-os="${os}"]`).click();
    const chip=page.locator(`[data-choice="${item.target}"]`);
    if (await chip.isVisible()) await chip.click();
    const archive=page.locator("a[download]:visible");
    const signature = page.locator(".verification:visible");
    const checksum = page.locator(".build-card:visible details");
    await expect(signature.locator("code")).toHaveText(["gh", ...verifyArgs(item.file)].join(" "));
    await checksum.locator("summary").click();
    await expect(checksum.locator("code")).toHaveText(item.sha256);
    await expect(page.locator('[data-system-note="mac"]')).toBeVisible({visible:os==="mac"});
    await expect(page.locator('[data-system-note="windows"]')).toBeVisible({visible:os==="windows"});
    await expect(archive).toHaveAttribute("href",production+"/cli/"+item.file);
    const stem = item.file.replace(/\.(zip|tar\.gz)$/, "");
    await expect(page.locator("pre:visible")).toContainText(stem);
    await expect(page.locator("pre:visible")).not.toContainText("codesign");
    await expect(page.locator("pre:visible")).toContainText("lina-lsp --version");
    await expect(page.locator("pre:visible")).toHaveText(installer(item).commands);
    await expect(page.locator("pre:visible")).toContainText(item.sha256);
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

test("a download link keeps the requested processor and matches the verification command",async({page})=>{
  const item=builds.downloads.find(entry=>entry.target.startsWith("x86_64-apple"))!;
  await page.goto(url("download/#"+item.target));
  await page.locator('[data-os="mac"]').click();
  await expect(page.locator("a[download]:visible")).toHaveAttribute("download",item.file);
  await page.locator(".signature summary").click();
  await expect(page.locator(".verification:visible")).toContainText(item.file);
  await page.goto(url("download/#terminal"));
  await expect(page.locator("#terminal")).toBeInViewport();
  await expect(page).toHaveURL(url("download/#terminal"));
});

test("the changelog’s phone menu jumps between releases",async({page})=>{
  await page.setViewportSize({width:375,height:812});
  await page.goto(url("download/"));
  await page.getByRole("link",{name:"What changed"}).click();
  await expect(page.locator("main h2").first()).toContainText(builds.version);
  const menu = page.locator("#starlight__mobile-toc");
  await menu.locator("summary").click();
  const releases = menu.locator('a:not([href="#_top"])');
  await expect(releases).toHaveCount(await page.locator("main h2").count());
  await expect(releases.first()).toContainText(builds.version);
  await releases.nth(1).click();
  await expect(page.locator("main h2").nth(1)).toBeInViewport();
  await expect(page.locator("main").getByRole("link",{name:"Installation guide"})).toHaveAttribute("href",/getting-started\/installation\/$/);
});

test("search the documentation for the playground guide",async({page})=>{
  await page.goto(url("docs/"));
  await page.getByRole("button",{name:/^Search/}).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox").fill("Using the playground");
  await expect(dialog.getByRole("link",{name:"Using the playground",exact:true}).first()).toHaveAttribute("href",/\/tools\/playground\//);
});

test("the benchmark archive switches the explorer and load report together",async({page})=>{
  await page.setViewportSize({width:360,height:800});
  await page.goto(url("benchmarks/"));
  const choices = page.getByRole("navigation",{name:"Choose a runtime"});
  await expect(choices.getByRole("link",{name:/Command-line tools/})).toHaveAttribute("href",/\/benchmarks\/cli\/$/);
  await expect(page.locator("section#explorer, section#load-benchmarks")).toHaveCount(0);
  await expect(choices.locator(".runtime-value")).toHaveText([/ms| s$/, /×$/]);
  await noOverflow(page);
  await choices.locator('a[href$="/flows/"]').click();
  await expect(page).toHaveURL(url("benchmarks/flows/"));
  const archive = page.locator("#benchmark-archive");
  const banner = page.locator(".archive-banner");
  await expect(page.locator("#bench-version")).toHaveCount(0);
  await expect(archive).toHaveJSProperty("open",false);
  await expect(banner).toHaveCount(0);
  await page.locator('a[href="#benchmark-archive"]').click();
  await expect(archive).toHaveJSProperty("open",true);
  await expect(archive.locator("li")).toHaveCount(reports.length);
  expect(reports.length).toBeGreaterThan(1);
  await noOverflow(page);
  for (const report of [...reports.slice(1),reports[0]]) {
    if (report === reports[0]) {
      await banner.getByRole("link").click();
      await expect(banner).toHaveCount(0);
    } else {
      await archive.locator(`[data-version="${report.version}"] a`).click();
      await expect(banner).toContainText("Archived snapshot · Lina "+report.version);
      await expect(banner.getByRole("link")).toContainText(reports[0].version);
      await expect(archive).toHaveJSProperty("open",true);
    }
    await expect(page).toHaveURL(url(report.path.slice(1)+"flows/"));
    await expect(page.locator("section#small-requests")).toHaveCount(report.requests ? 1 : 0);
    const study = reports.find(r=>r.requests);
    if (study && report === reports[0] && !report.requests) {
      await expect(page.locator("a#small-requests")).toHaveAttribute("href",new URL(url(study.permalink.slice(1)+"flows/")).pathname + "#small-requests");
    }
    await expect(archive.locator('[aria-current="page"]')).toContainText(report.version);
    await expect(page.locator(".bench-meta-strip")).toContainText(report.version);
    await expect(page.locator("section#load-benchmarks")).toHaveCount(report.load ? 1 : 0);
    for (const selector of report.load ? [".load-table",".flow-table"] : [".flow-table"]) {
      const table = page.locator(selector).first();
      expect(await table.evaluate(el=>el.parentElement!.scrollWidth - el.parentElement!.clientWidth)).toBeLessThanOrEqual(1);
    }
    if (report.load) {
      const rate = report.load.results.find(r=>r.profile==="mixed" && r.engine==="lina")!.phases[0].perSecond;
      await expect(page.locator('[data-load-case="mixed"] td').nth(2)).toHaveText(rate.toLocaleString("en-US",{maximumFractionDigits:2}));
    }
    await noOverflow(page);
  }
  await page.goBack();
  await expect(banner).toContainText(reports.at(-1)!.version);
  await page.setViewportSize({width:320,height:780});
  await noOverflow(page);
});

test("benchmark section links keep the release and clear the sticky navigation",async({page})=>{
  await page.setViewportSize({width:320,height:780});
  const root = reports.at(-1)!.permalink.slice(1);
  await page.goto(url(root));
  await page.getByRole("link",{name:"Streaming", exact:true}).click();
  await expect(page).toHaveURL(url(root+"cli/#streaming"));
  const nav = page.getByRole("navigation",{name:"Benchmark pages"});
  const section = page.locator("section#streaming");
  await expect(section).toBeInViewport();
  await expect.poll(async()=> (await section.boundingBox())!.y - (await nav.boundingBox())!.height).toBeGreaterThanOrEqual(0);
  await section.locator("summary").click();
  await expect(section.locator("[data-stream-tool]")).toHaveCount(5);
  const streamingPeer = section.locator("[data-stream-tool]").filter({hasText:"streaming=true"});
  await expect(streamingPeer).toHaveCount(1);
  const peerId = await streamingPeer.getAttribute("data-stream-tool");
  await noOverflow(page);
  await section.getByRole("link",{name:"Compare the scripts"}).click();
  await expect(page.locator("#workload")).toHaveValue("json-stream");
  await expect(page.locator("#compare-engine")).toHaveValue(peerId!);
  await expect(page.locator("#code-other")).toContainText("streaming=true");
  await expect(page).toHaveURL(url(root+"cli/?workload=json-stream#explorer"));
  await nav.getByRole("link",{name:/flows/i}).click();
  await expect(page).toHaveURL(url(root+"flows/"));
  await nav.getByRole("link",{name:"Overview"}).click();
  await expect(page).toHaveURL(url(root));
});

test("small requests without a baseline show each engine’s measured throughput",async({page})=>{
  const report = reports.find(r=>r.requests && !("earlier" in r.requests.workers))!;
  const study = page.locator("section#small-requests");
  for (const orders of [1,10]) {
    await page.goto(url(report.path.slice(1)+`flows/?orders=${orders}&baseline=1#small-requests`));
    await expect(study.locator("#request-baseline, #request-earlier-row")).toHaveCount(0);
    await expect(study.locator("polyline")).toHaveCount(2);
    for (const clients of [1,4,8]) {
      await study.locator(`[data-clients="${clients}"]`).click();
      await expect(study.getByRole("slider")).toHaveValue(String(orders));
      const row = report.requests!.rows.find(r=>r.clients===clients && r.orders===orders)!;
      for (const series of ["lina","peer"] as const) {
        const rates = row[series].map(t=>t.perSecond).sort((a,b)=>a-b);
        const median = Math.round((rates[1]+rates[2])/2);
        await expect(study.locator("#request-"+series)).toHaveText(median.toLocaleString("en-US"));
      }
      expect(new URL(page.url()).searchParams.has("baseline")).toBe(false);
    }
  }
  await noOverflow(page);
});

test("small request benchmarks follow the measured sizes, clients and metrics",async({page})=>{
  const report = reports.find(r=>r.requests && "earlier" in r.requests.workers)!;
  const data = report.requests!;
  const rows = data.rows.filter(row => "earlier" in row);
  expect(rows).toHaveLength(data.rows.length);
  await page.goto(url(report.path.slice(1)+"flows/#small-requests"));
  const study = page.locator("section#small-requests");
  const slider = study.getByRole("slider");
  const input = study.getByRole("combobox");
  const metric = (key:string)=>study.locator(`[data-request-metric="${key}"]`);
  const summary = study.locator("#request-summary");
  await expect(slider).toHaveAttribute("aria-valuetext","1 order");
  const toggle = study.locator("#request-baseline");
  const earlier = study.locator("#request-earlier-row");
  await expect(toggle).not.toBeChecked();
  await expect(earlier).toBeHidden();
  await expect(study.locator("polyline")).toHaveCount(2);
  await expect(study.locator("#request-plot .request-earlier")).toHaveCount(0);
  await expect(summary).not.toContainText(/earlier|baseline/i);
  await expect(study.locator(".request-stats")).not.toContainText(/RC[0-9]|earlier/i);
  await expect(study.locator("#request-size")).toHaveText("1 order");
  for (const n of [1,4,8]) {
    const jump = study.locator(`[data-clients="${n}"]`);
    await jump.click();
    await expect(input).toHaveValue(String(n));
    await expect(slider).toHaveAttribute("aria-valuetext","1 order");
    await expect(jump.locator("strong")).toHaveText(await study.locator("#request-delta").innerText());
    await expect(summary).toContainText("across 4 rounds");
  }
  await input.selectOption("1");
  await slider.press("ArrowRight");
  await expect(study.locator("#request-size")).toHaveText("2 orders");
  await expect(study.locator('[data-clients="4"]')).toBeDisabled();
  await expect(study.locator('[data-clients="8"] strong')).toHaveText("—");
  await input.selectOption("8");
  await slider.press("End");
  await expect(slider).toHaveAttribute("aria-valuetext","25 orders");
  await slider.press("ArrowLeft");
  await expect(slider).toHaveAttribute("aria-valuetext","20 orders");
  const current = rows.find(r=>r.clients===8 && r.orders===20)!;
  const before = await summary.innerText();
  const original = await study.locator("polyline.request-lina").getAttribute("points");
  await toggle.check();
  await expect(study.locator("polyline")).toHaveCount(3);
  await expect(study.locator("polyline.request-earlier")).toBeVisible();
  await expect(earlier).toBeVisible();
  await expect(summary).toHaveText(before);
  for (const key of ["p50","p95","p99","peakMiB","perSecond"] as const) {
    await metric(key).click();
    await expect(metric(key)).toHaveAttribute("aria-pressed","true");
    if (key==="p95") await expect(study.locator("#request-metric")).toHaveText("p95 latency");
    const medians = {lina:0,peer:0,earlier:0};
    for (const series of ["lina","peer","earlier"] as const) {
      const trials = current[series].map(t=>t[key]).sort((a,b)=>a-b);
      const median = (trials[1]+trials[2])/2;
      medians[series] = median;
      const expected = key==="perSecond" ? Math.round(median).toLocaleString("en-US") :
        (key==="peakMiB" ? median : median*1000).toFixed(1);
      await expect(study.locator("#request-"+series)).toHaveText(expected);
    }
    const percent = (value:number)=>Math.abs(value)<.05 ? "Within 0.1%" : (value>0?"+":"")+value.toFixed(1)+"%";
    await expect(study.locator("#request-delta")).toHaveText(percent(100*(medians.lina/medians.peer-1)));
    await expect(study.locator("#request-change")).toHaveText(percent(100*(medians.earlier/medians.lina-1)));
  }
  await toggle.uncheck();
  await expect(study.locator("polyline")).toHaveCount(2);
  await expect(study.locator("polyline.request-lina")).toHaveAttribute("points",original!);
  await expect(earlier).toBeHidden();
  await page.setViewportSize({width:320,height:780});
  await input.selectOption("values");
  const bars = study.locator("#request-plot rect");
  await expect(bars).toHaveCount(6);
  await toggle.check();
  await expect(bars).toHaveCount(9);
  await expect(earlier).toBeVisible();
  const trials = rows.find(r=>r.orders===null)!.earlier.map(t=>t.perSecond).sort((a,b)=>a-b);
  await expect(study.locator("#request-earlier")).toHaveText(Math.round((trials[1]+trials[2])/2).toLocaleString("en-US"));
  await noOverflow(page);
  await toggle.uncheck();
  await expect(bars).toHaveCount(6);
  await expect(earlier).toBeHidden();
  await expect(study.locator("#request-bytes")).toHaveText("1 byte");
  await study.locator('[data-value="1"]').click();
  await expect(slider).toHaveAttribute("aria-valuetext","Line item");
  await slider.press("End");
  await expect(slider).toHaveAttribute("aria-valuetext","Single order");
  await expect(study.locator("#request-bytes")).toHaveText("130–221 bytes");
  await noOverflow(page);
  await input.selectOption("1");
  await expect(slider).toHaveAttribute("aria-valuetext","1 order");
  await study.locator("summary").click();
  await expect(study.locator(".request-expressions code")).toHaveText(
    rows.filter(row=>row.orders===null).map(row=>row.input.expression!));
  const link = study.locator("a[download]");
  const raw = await link.evaluate(async (a:HTMLAnchorElement)=>(await fetch(a.href)).json());
  expect(raw).toEqual(data);
  await noOverflow(page);
  const withoutStudy = reports.find(r=>!r.requests)!;
  if (!await page.locator("#benchmark-archive").evaluate(el=>(el as HTMLDetailsElement).open)) {
    await page.locator("#benchmark-archive summary").click();
  }
  await page.locator(`#benchmark-archive [data-version="${withoutStudy.version}"] a`).click();
  await expect(page).toHaveURL(url(withoutStudy.permalink.slice(1)+"flows/"));
  await expect(study).toHaveCount(0);
  await expect(page.locator('a[href="#small-requests"]')).toHaveCount(0);
});

test("a shared flow link restores only measured inputs and explicitly selected comparisons",async({page})=>{
  const paired = reports.find(r=>r.requests && "earlier" in r.requests.workers)!;
  await page.goto(url(paired.path.slice(1)+"flows/"));
  const study = page.locator("section#small-requests");
  const slider = study.getByRole("slider");
  const input = study.getByRole("combobox");
  await input.selectOption("8");
  await slider.press("End");
  await slider.press("ArrowLeft");
  await study.locator('[data-request-metric="p95"]').click();
  const before=await study.locator("#request-lina").innerText();
  await page.reload();
  await expect(input).toHaveValue("8");
  await expect(slider).toHaveAttribute("aria-valuetext","20 orders");
  await expect(study.locator('[data-request-metric="p95"]')).toHaveAttribute("aria-pressed","true");
  await expect(study.locator("#request-lina")).toHaveText(before);
  await expect(study.locator("#request-baseline")).not.toBeChecked();
  await input.selectOption("values");
  await slider.press("End");
  await page.reload();
  await expect(slider).toHaveAttribute("aria-valuetext","Single order");
  await page.goto(url(paired.path.slice(1)+"flows/?clients=8&orders=2&stat=unknown#small-requests"));
  await expect(slider).toHaveAttribute("aria-valuetext","1 order");
  await expect(study.locator('[data-request-metric="perSecond"]')).toHaveAttribute("aria-pressed","true");
});

test("benchmark controls keep warm flows separate from CLI timings",async({page})=>{
  await page.goto(url("benchmarks/cli/"));
  await expect(page.getByRole("heading",{level:1})).toHaveText("Command-line benchmarks");
  const bars = page.locator("#exp-bars .bar-row");
  const filter = bench.workloads.find(w=>w.id==="json-filter")!;
  const cli = bench.engines.filter(e=>!e.sharedJvm);
  const transform = bench.engines.find(e=>e.sharedJvm && !e.id.endsWith("lina"))!;
  const nav = page.getByRole("navigation",{name:"Benchmark pages"});
  const metric = (id:string)=>page.locator(`[data-metric="${id}"]`);
  await expect(bars).toHaveCount(cli.filter(e=>e.id in filter.results).length);
  await expect(page.locator("#code-lina")).toContainText("%lina 0.1");
  await expect(page.locator("#code-other")).not.toBeEmpty();

  await expect(page.locator("#warm-flows, #load-benchmarks, #small-requests")).toHaveCount(0);
  await page.locator("#workload").selectOption("json-stream");
  await expect(page.locator("#code-other")).toContainText("streaming=true");
  await page.setViewportSize({width:320,height:780});
  await page.locator("#methodology").scrollIntoViewIfNeeded();
  await expect(nav.locator('[aria-current="page"]')).toBeInViewport();
  await expect(nav.locator('[aria-current="page"]')).toHaveAccessibleName("CLI tools");
  await noOverflow(page);
  await nav.getByRole("link",{name:/flows/i}).click();
  await expect(page).toHaveURL(url("benchmarks/flows/"));
  await expect(page.locator("#code-lina")).toContainText("<lina:transform");
  await expect(page.locator("#code-other")).toContainText("<ee:transform>");
  await expect(metric("rss")).toHaveCount(0);
  await expect(metric("time")).toHaveAttribute("aria-pressed","true");
  await expect(bars).toHaveCount(2);
  await expect(page.locator('#workload option[value="startup"], #matrix-body, #streaming, [data-scaling-metric]')).toHaveCount(0);
  await expect(page.locator("#scaling-svg path.series-line")).toHaveCount(2);
  await expect(nav.locator('[aria-current="page"]')).toHaveText(/flows/i);
  await page.locator("#workload").selectOption("json-join");
  await expect(page.locator("#code-lina")).toContainText("vars.customers");
  await expect(page.locator("#code-other")).toContainText("vars.customers");
  await expect(page.locator("[data-flow-case]")).toHaveCount(bench.workloads.filter(w=>transform.id in w.results).length+1);
  await expect(page.locator('[data-flow-case="api-small"]')).toContainText("25 orders");

  await nav.getByRole("link",{name:"CLI tools"}).click();
  await expect(page).toHaveURL(url("benchmarks/cli/"));
  await expect(page.locator("#code-lina")).not.toContainText("<lina:transform");
  await metric("rss").click();
  await expect(page.locator("#exp-bars")).toContainText("MiB");
  await page.getByRole("checkbox",{name:"Log scale"}).check();
  await page.locator("#workload").selectOption("xml-to-xml");
  const xml = bench.workloads.find(w=>w.id==="xml-to-xml")!;
  await expect(bars).toHaveCount(cli.filter(e=>e.id in xml.results).length);
  await expect(page.locator("#exp-bars")).toContainText("XSLT");
  await page.locator("#workload").selectOption("startup");
  await expect(page.locator("#workload")).toHaveValue("startup");
  await expect(metric("throughput")).toBeDisabled();
  await noOverflow(page);
});

test("a shared benchmark URL keeps the chart, metric and comparison script",async({page})=>{
  await page.setViewportSize({width:390,height:844});
  await page.goto(url("benchmarks/cli/"));
  await expect(page.locator("#exp-bars .bar-row").first()).toBeInViewport();
  await page.locator("#workload").selectOption("json-stream");
  await page.locator('[data-metric="rss"]').click();
  await page.locator("#log-scale").check();
  await page.locator("#compare-engine").selectOption("jaq");
  const script=await page.locator("#code-other").innerText();
  await page.reload();
  await expect(page.locator("#workload")).toHaveValue("json-stream");
  await expect(page.locator("#log-scale")).toBeChecked();
  await expect(page.locator('[data-metric="rss"]')).toHaveAttribute("aria-pressed","true");
  await expect(page.locator("#compare-engine")).toHaveValue("jaq");
  await expect(page.locator("#code-other")).toHaveText(script);
  const menu=page.locator(".bench-index");
  await menu.locator("summary").click();
  await page.keyboard.press("Escape");
  await expect(menu.locator("summary")).toBeFocused();
  await menu.locator("summary").click();
  await menu.getByRole("link",{name:"Method"}).click();
  await expect(menu).toHaveJSProperty("open",false);
  await expect(page.locator("#methodology")).toBeInViewport();
  await expect(page.locator("#repro-command")).toHaveText("node website/scripts/run-benchmarks.mjs cli-results.json");
  await noOverflow(page);
});

test("Concurrent benchmark results show both engines and the complete five-minute interval",async({page})=>{
  const report = reports.find(r=>r.load)!;
  const load = report.load!;
  await page.goto(url(report.path.slice(1)+"flows/#load-benchmarks"));
  const section = page.locator("#load-benchmarks");
  const mixed = section.locator('[data-load-case="mixed"]');
  const engines = load.results.filter(r=>r.profile==="mixed").map(r=>r.engine);
  for (const [index,engine] of engines.sort().entries()) {
    const run = load.results.find(r=>r.profile==="mixed" && r.engine===engine)!.phases[0];
    await expect(mixed.locator("td").nth(index+1)).toHaveText(run.perSecond.toLocaleString("en-US",{maximumFractionDigits:2}));
    const time = (ms:number) => ms < 1 ? Math.round(ms*1000)+" µs" : ms.toLocaleString("en-US",{maximumFractionDigits:2})+" ms";
    const latency = mixed.locator("td").nth(index+3);
    await expect(latency).toContainText(time(run.p50));
    await expect(latency.locator(".row-sub")).toHaveText("p95 "+time(run.p95));
    await expect(mixed.locator("td").nth(index+5)).toHaveText(Math.round(run.peakMiB)+" MiB");
  }
  await section.getByText("Compare response times by payload size during the mix").click();
  await expect(section.getByRole("region",{name:"Latency by workload during the mixed run"}).locator("tbody tr")).toHaveCount(3);
  await section.getByText("Inspect the five-minute run in 30-second intervals").click();
  const timeline = section.getByRole("region",{name:"Mixed load over time"}).locator("tbody tr");
  await expect(timeline).toHaveCount(10);
  await expect(timeline.last()).toContainText("270–300 s");
  await page.setViewportSize({width:360,height:800});
  await noOverflow(page);
});

test("scaling and matrix benchmarks separate CLI tools from warm flows",async({page})=>{
  await page.goto(url("benchmarks/cli/"));
  const lines=page.locator("#scaling-svg path.series-line");
  const series=bench.engines.filter(e=>!e.sharedJvm && bench.scaling.every(p=>e.id in p.results));
  await expect(lines).toHaveCount(series.length-1);
  await page.locator('[data-series="yq"]').click();
  await expect(lines).toHaveCount(series.length);
  await page.locator('[data-scaling-metric="rss"]').click();
  await expect(lines).toHaveCount(series.length);
  await page.locator('[data-scaling-metric="time"]').click();
  for (const engine of series.slice(1)) await page.locator('[data-series="'+engine.id+'"]').click();
  await expect(lines).toHaveCount(1);
  await expect(page.locator('[data-series="lina"]')).toBeDisabled();

  const rows=page.locator("#matrix-body tr");
  await expect(rows).toHaveCount(bench.workloads.length);
  const filter=rows.nth(bench.workloads.findIndex(w=>w.id==="json-filter"));
  const cli=bench.engines.filter(e=>!e.sharedJvm);
  await expect(page.locator("#all-results thead th")).toHaveText(["Workload",...cli.map(e=>e.name.split(" (")[0])]);
  await expect(filter.locator(".best")).toHaveCount(1);
  await expect(filter.locator("td").first()).toContainText("1.00×");
  await expect(page.locator("#warm-flows")).toHaveCount(0);
  await page.locator('[data-matrix-metric="rss"]').click();
  await expect(filter.locator("td")).toHaveCount(cli.length);
  await expect(filter).toContainText("MiB");
  await noOverflow(page);
  const matrix=page.getByRole("region",{name:"CLI benchmark results"});
  expect(await matrix.evaluate(el=>el.scrollWidth-el.clientWidth)).toBeLessThanOrEqual(1);
  await page.setViewportSize({width:375,height:812});
  await noOverflow(page);
  await filter.locator("td").last().scrollIntoViewIfNeeded();
  await expect(filter.getByRole("rowheader")).toBeInViewport();
  await expect(filter.locator("td").last()).toBeInViewport();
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
    await expect(offlinePage.locator("#result-editor")).toContainText("007");
    await expect(offlinePage.locator("#result-editor")).toContainText("0.75");
    await offlinePage.setViewportSize({width:390,height:844});
    await offlinePage.getByRole("button",{name:"Navigation"}).click();
    await expect(offlinePage.getByRole("navigation",{name:"Main"})).toBeVisible();
    await offlinePage.keyboard.press("Escape");
    await offlinePage.setViewportSize({width:1360,height:855});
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

test("site navigation keeps its alignment and download button across pages",async({page})=>{
  for (const width of [390, 1360]) {
    await page.setViewportSize({width,height:844});
    let reference: number[] | undefined;
    for (const route of ["","tutorial/","benchmarks/","reference/changelog/","download/","playground/"]) {
      await page.goto(url(route));
      await page.evaluate(()=>document.fonts.ready);
      const brand=(await page.locator(".lina-brand").first().boundingBox())!;
      const download=(await page.locator(".get-lina").first().boundingBox())!;
      const positions=[brand.x,brand.y,download.width,download.x];
      reference ??= positions;
      positions.forEach((value,i)=>expect(Math.abs(value-reference![i]),route).toBeLessThan(2));
      await noOverflow(page);
    }
  }
});
