import { test, expect, url, done, edit, noOverflow } from "./site";
import { lessons } from "../src/lessons/index.mjs";

test("the course remembers edits and progress and explains a second input",async({page})=>{
  await page.goto(url("tutorial/"));
  await expect(page.locator("#result")).toHaveText('"Hello, world!"');
  await page.locator("#hint").click();
  await expect(page.locator("#hint-text")).toBeVisible();
  await page.locator("#goal-tab").click();
  await expect(page.locator("#result")).toHaveText('"Hello, Lina!"');
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("Try one more change");
  await edit(page.locator("#program"),'"Hello, Lina!"');
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(page.locator("#completed")).toHaveText(`1 of ${lessons.length} complete`);
  await page.locator("#continue").click();
  await expect(page.locator("#lesson-title")).toHaveText("Weigh the mail");
  await page.locator("#contents").click();
  await page.locator('[data-lesson="payload"]').click();
  await expect(page.locator("#assignment")).toContainText("recipient");
  await edit(page.locator("#program"),'"Oslo"');
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("Check 2 needs a change");
  await page.locator("#retry summary").click();
  await expect(page.locator("#other-goal")).toHaveText('"Lima"');
  await page.locator("#answer").click();
  await page.locator("#apply").click();
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("All 2 checks passed");
  await page.goto(url("tutorial/"));
  await expect(page.locator("#lesson-title")).toHaveText("Open the envelope");
  await expect(page.locator("#program")).toContainText("payload.recipient.city");
  await expect(page.locator("#completed")).toHaveText(`2 of ${lessons.length} complete`);
  await page.locator("#contents").click();
  await page.locator("#clear").click();
  await page.locator("#confirm").click();
  await expect(page.locator("#result")).toHaveText('"Hello, world!"');
  await expect(page.locator("#completed")).toHaveText(`0 of ${lessons.length} complete`);
});

test("the first exercise fits on a phone and the directory opens to the active chapter",async({page})=>{
  await page.setViewportSize({width:390,height:844});
  await page.goto(url("tutorial/"));
  await expect(page.locator("#result")).toHaveText('"Hello, world!"');
  await expect(page.locator("#result")).toBeInViewport();
  const check = (await page.locator("#check").boundingBox())!;
  expect(check.y+check.height).toBeLessThanOrEqual(740);
  await page.locator("#contents").click();
  await expect(page.locator("#directory details[open]")).toHaveCount(1);
  const chapter=page.locator("#directory details").filter({has:page.locator('[data-lesson="payload"]')});
  await chapter.locator("summary").click();
  await chapter.locator('[data-lesson="payload"]').click();
  await expect(page.locator("#lesson-title")).toHaveText("Open the envelope");
  await page.locator("#contents").click();
  await expect(chapter.locator('[aria-current="step"]')).toBeInViewport();
  await page.keyboard.press("Escape");
  await page.goto(url("tutorial/#hello"));
  await page.locator('#jump-lessons a[href="#typed-csv"]').click();
  await expect(page.locator("#step")).toHaveText(String(lessons.findIndex(lesson=>lesson.id==="typed-csv")+1));
  await expect(page.locator("#jump-lessons")).toBeHidden();
});

test("mobile learners can inspect data, use a solution and take the module to the playground",async({page})=>{
  await page.setViewportSize({width:375,height:812});
  await page.goto(url("tutorial/#modules"));
  await page.getByRole("button",{name:"lib/rates.lina",exact:true}).click();
  await expect(page.locator("#data-view")).toContainText("export var express");
  await page.locator("#edit-script").click();
  await page.locator("#answer").click();
  await page.locator("#apply").click();
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("All 2 checks passed");
  await noOverflow(page);
  const popup=page.waitForEvent("popup");
  await page.locator("#experiment").click();
  const playground=await popup;
  await done(playground);
  await expect(playground.locator("#file-tabs")).toContainText("lib/rates.lina");
  await playground.close();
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
});

test("storage restrictions still allow a complete run and check",async({page})=>{
  await page.addInitScript(()=>Object.defineProperty(window,"localStorage",{get(){throw new Error("storage unavailable")}}));
  await page.goto(url("tutorial/#manifest"));
  await page.locator("#answer").click();
  await page.locator("#apply").click();
  await page.locator("#check").click();
  await expect(page.locator("#verdict")).toHaveText("All 3 checks passed");
  await page.locator("#contents").click();
  await expect(page.locator("#memory")).toContainText("Storage is unavailable");
});
