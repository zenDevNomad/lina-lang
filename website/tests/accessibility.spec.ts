import { AxeBuilder } from "@axe-core/playwright";
import { guides } from "../src/lib/home.mjs";
import { test, expect, url, done, noOverflow } from "./site";

for (const path of ["","playground/","tutorial/","reference/","benchmarks/","benchmarks/cli/","benchmarks/flows/","download/","getting-started/quickstart/","showcases/n8n-sap/","showcases/kafka-camel/",...guides.map(({page})=>page.slice(1)),"licenses/"]) {
  test(`WCAG checks on /${path}`,async({page})=>{
    await page.goto(url(path));
    if (path === "playground/") await done(page);
    if (path === "tutorial/") await expect(page.locator("#live")).toContainText("Live");
    for (const [width,height] of [[1360,852],[390,844],[320,660]]) {
      await page.setViewportSize({width,height});
      await noOverflow(page);
    }
    for (const width of [390, 1024]) {
      await page.setViewportSize({width,height:844});
      await page.evaluate(()=>document.documentElement.style.fontSize="150%");
      await noOverflow(page);
      await page.evaluate(()=>document.documentElement.style.removeProperty("font-size"));
    }
    await page.setViewportSize({width:1360,height:852});
    const issues = [];
    for (const theme of ["light","dark"]) {
      if (theme === "dark") await page.getByLabel("Toggle dark mode").click();
      const {violations} = await new AxeBuilder({page}).withTags(["wcag2a","wcag2aa","wcag21a","wcag21aa"]).analyze();
      for (const rule of violations) issues.push({
        theme,rule:rule.id, count:rule.nodes.length,
        nodes:rule.nodes.slice(0,3).map(n=>({element:n.target,message:n.failureSummary})),
      });
    }
    expect(issues).toEqual([]);
  });
}
