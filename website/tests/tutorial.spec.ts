import { test, expect, url, done, edit, noOverflow } from "./site";
import { lessons } from "../src/lessons/index.mjs";

test("the course remembers edits and progress and explains a second input",async({page})=>{
  await page.addInitScript(() => localStorage.setItem("lina.tour", JSON.stringify({
    last:"payload", done:["payload"], drafts:{payload:"42"},
  })));
  await page.goto(url("tutorial/"));
  await expect(page.locator("#result")).toHaveText('"payload"');
  await expect(page.locator("#completed")).toHaveText(`0 of ${lessons.length} complete`);
  await page.locator("#hint").click();
  await expect(page.locator("#hint-text")).toBeVisible();
  await page.locator("#goal-tab").click();
  await expect(page.locator("#result")).toHaveText('"Lina"');
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("Try one more change");
  await edit(page.locator("#program"),'payload');
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(page.locator("#completed")).toHaveText(`1 of ${lessons.length} complete`);
  await page.locator("#continue").click();
  await expect(page.locator("#lesson-title")).toHaveText("Order of operations");
  await page.locator("#contents").click();
  await page.locator('[data-lesson="payload"]').click();
  await expect(page.locator("#assignment")).toContainText("delivery city");
  await edit(page.locator("#program"),'"Bremen"');
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("Check 2 of 2 failed");
  await expect(page.locator("#other-goal")).toBeVisible();
  await expect(page.locator("#other-goal")).toHaveText('"Graz"');
  await page.locator("#answer").click();
  await page.locator("#apply").click();
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("All 2 checks passed");
  await page.goto(url("tutorial/"));
  await expect(page.locator("#lesson-title")).toHaveText("Which address?");
  await expect(page.locator("#program")).toContainText("payload.shipTo.city");
  await expect(page.locator("#completed")).toHaveText(`2 of ${lessons.length} complete`);
  await page.locator("#contents").click();
  await page.locator("#clear").click();
  await page.locator("#confirm").click();
  await expect(page.locator("#result")).toHaveText('"payload"');
  await expect(page.locator("#completed")).toHaveText(`0 of ${lessons.length} complete`);
});

test("rounding and duplicate fields cannot earn tutorial progress", async ({page}) => {
  for (const [lesson, script] of [
    ["arithmetic", "(payload + 0.2) * 4 + 0.00000000000000001"],
    ["objects", "{name: payload, active: false, active: true}"],
  ]) {
    await page.goto(url("tutorial/#" + lesson));
    await edit(page.locator("#program"),script);
    await page.locator("#check").click();
    await expect(page.locator("#verdict")).toHaveText("Try one more change");
    await expect(page.locator("#completed")).toHaveText(`0 of ${lessons.length} complete`);
  }
});

test("arithmetic rejects fixed answers and accepts an equivalent expression on a phone",async({page})=>{
  await page.setViewportSize({width:390,height:844});
  await page.addInitScript(() => {
    const key = "lina.tour.orders";
    if (!localStorage.getItem(key)) localStorage.setItem(key,JSON.stringify({
      last:"arithmetic", done:["reference","arithmetic","payload"],
      drafts:{arithmetic:"1.2",payload:"payload.shipTo.city"},
    }));
  });
  await page.goto(url("tutorial/#arithmetic"));
  await expect(page.locator("#result")).toHaveText("0.9");
  await expect(page.locator("#completed")).toHaveText(`1 of ${lessons.length} complete`);
  for (const constant of ["1.2","(0.1 + 0.2) * 4"]) {
    await edit(page.locator("#program"),constant);
    await page.locator("#check").click();
    await expect(page.locator("#result")).toHaveText("1.2");
    await expect(page.locator("#verdict")).toHaveText("Check 2 of 3 failed");
    await expect(page.locator("#explanation")).toHaveText("When payload changes to 0.3, the result should be 2. Your script still returns 1.2.");
    await expect(page.locator("#explanation")).toBeInViewport({ratio:1});
    await page.locator("#retry summary").click();
    await expect(page.locator("#other-case")).toBeVisible();
    await expect(page.locator("#other-case")).toHaveText("payload 0.3");
    await expect(page.locator("#other-goal")).toHaveText("2");
    await expect(page.locator("#other-result")).toHaveText("1.2");
    await expect(page.locator("#continue")).toBeHidden();
    await expect(page.locator("#completed")).toHaveText(`1 of ${lessons.length} complete`);
  }
  await edit(page.locator("#program"),"4 * (0.2 + payload)");
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("All 3 checks passed");
  await page.reload();
  await expect(page.locator("#completed")).toHaveText(`2 of ${lessons.length} complete`);
  await expect(page.locator("#program")).toContainText("4 * (0.2 + payload)");
  await edit(page.locator("#program"),"1.2");
  await expect(page.locator("#completed")).toHaveText(`1 of ${lessons.length} complete`);
  await page.goto(url("tutorial/#payload"));
  await expect(page.locator("#program")).toContainText("payload.shipTo.city");
});

test("the first exercise fits on a phone and the directory opens to the active chapter",async({page})=>{
  await page.setViewportSize({width:390,height:844});
  await page.goto(url("tutorial/"));
  await expect(page.locator("#result")).toHaveText('"payload"');
  await expect(page.locator("#result")).toBeInViewport();
  const check = (await page.locator("#check").boundingBox())!;
  expect(check.y+check.height).toBeLessThanOrEqual(740);
  await page.getByRole("button",{name:"payload",exact:true}).click();
  await expect(page.locator("#data-view .cm-line")).toHaveText('"Lina"');
  await expect(page.locator("#data-view .cm-line")).toBeInViewport({ratio:1});
  await page.locator("#edit-script").click();
  await page.locator("#contents").click();
  await expect(page.locator("#directory details[open]")).toHaveCount(1);
  const chapter=page.locator("#directory details").filter({has:page.locator('[data-lesson="payload"]')});
  await chapter.locator("summary").click();
  await chapter.locator('[data-lesson="payload"]').click();
  await expect(page.locator("#lesson-title")).toHaveText("Which address?");
  await page.locator("#contents").click();
  await expect(chapter.locator('[aria-current="step"]')).toBeInViewport();
  await page.keyboard.press("Escape");
  await page.goto(url("tutorial/#reference"));
  await page.locator('#jump-lessons a[href="#typed-csv"]').click();
  await expect(page.locator("#step")).toHaveText(String(lessons.findIndex(lesson=>lesson.id==="typed-csv")+1));
  await expect(page.locator("#jump-lessons")).toBeHidden();
  await page.goto(url("tutorial/#reconcile"));
  const attributes = page.getByRole("button",{name:"attributes",exact:true});
  await expect(attributes).toBeInViewport({ratio:1});
  await attributes.click();
  await expect(page.locator("#data-view")).toContainText("PO-4711");
  await noOverflow(page);
});

test("mobile learners can inspect data, use a solution and take the module to Studio",async({page})=>{
  await page.setViewportSize({width:375,height:812});
  await page.goto(url("tutorial/#modules"));
  await page.getByRole("button",{name:"lib/pricing.lina",exact:true}).click();
  await expect(page.locator("#data-view")).toContainText("export var contract");
  await page.locator("#edit-script").click();
  await page.locator("#answer").click();
  await page.locator("#apply").click();
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("All 2 checks passed");
  await noOverflow(page);
  const popup=page.waitForEvent("popup");
  await page.getByRole("link",{name:"Open in Studio"}).click();
  const studio=await popup;
  await done(studio);
  await expect(studio.locator("#file-tabs")).toContainText("lib/pricing.lina");
  await studio.close();
});

test("every lesson is reachable, solves in the browser and completes the course",async({page})=>{
  test.setTimeout(90_000);
  await page.goto(url("tutorial/"));
  for (const [i,lesson] of lessons.entries()) {
    await expect(page.locator("#lesson-title")).toHaveText(lesson.title);
    await page.locator("#answer").click();
    await page.locator("#apply").click();
    await page.locator("#check").click();
    await expect(page.locator("#completed")).toHaveText(`${i+1} of ${lessons.length} complete`);
    if (i<lessons.length-1) await page.locator("#continue").click();
  }
  await expect(page.locator("#verdict")).toHaveText("You finished the tutorial!");
  await expect(page.locator("#continue")).toHaveText("Open Studio");
});

test("storage restrictions still allow a complete run and check",async({page})=>{
  await page.addInitScript(()=>Object.defineProperty(window,"localStorage",{get(){throw new Error("storage unavailable")}}));
  await page.goto(url("tutorial/#reconcile"));
  await page.locator("#answer").click();
  await page.locator("#apply").click();
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("All 4 checks passed");
  await page.locator("#contents").click();
  await expect(page.locator("#memory")).toContainText("Storage is unavailable");
});
