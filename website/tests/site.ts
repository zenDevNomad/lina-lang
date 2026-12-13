import { readFileSync, statSync } from "node:fs";
import { join, resolve, sep } from "node:path";
import { test as base, expect, type Locator, type Page } from "@playwright/test";
import { contentSecurityPolicy } from "../scripts/content-security.mjs";

// Use the last static build (including its configured base) without a server.
const output = resolve("dist");
const headers = process.env.TEST_SITE ? undefined : { "Content-Security-Policy": contentSecurityPolicy(output) };
const canonical = readFileSync(join(output,"index.html"),"utf8").match(/rel="canonical" href="([^"]+)"/)![1];
const basePath = new URL(canonical).pathname;
const origin = process.env.TEST_SITE || "http://localhost:4176"+basePath;
export const url = (suffix = "") => origin + suffix;

const types:Record<string,string> = {
  wasm:"application/wasm",woff2:"font/woff2",mp4:"video/mp4",vtt:"text/vtt",js:"text/javascript",
};

export const test = base.extend({
  page: async ({context,page}, use) => {
    const errors:string[] = [];
    page.on("pageerror",error => errors.push(error.message));
    page.on("console",message => {
      if (message.text().includes("Content Security Policy")) errors.push(message.text().slice(-360));
    });
    page.on("response",response => {
      if (response.status() >= 400) errors.push(`${response.status()} ${response.url()}`);
    });
    if (!process.env.TEST_SITE) {
      await context.route("**/*", async route => {
        const request = route.request();
        const path = decodeURIComponent(new URL(request.url()).pathname);
        if (!request.url().startsWith(origin)) return route.abort();
        let file = resolve(output,path.slice(basePath.length));
        if (file !== output && !file.startsWith(output+sep)) return route.abort();
        try {
          if (statSync(file).isDirectory()) file=join(file,"index.html");
        } catch {
          await route.fulfill({status:404,body:"Page not found"});
          return;
        }
        const contentType = types[file.split(".").at(-1)!];
        await route.fulfill({path:file,contentType,headers});
      });
    }
    await use(page);
    expect(errors).toEqual([]);
  },
});

export {expect};

export async function edit(editor:Locator,text:string) {
  const box = editor.locator(".cm-content");
  await box.click();
  await box.press("ControlOrMeta+a");
  await box.page().keyboard.insertText(text);
}

export async function done(page:Page) {
  await expect(page.locator("#lab")).toHaveAttribute("data-outcome","done");
}

export async function result(page:Page) {
  await done(page);
  return page.locator("#result-editor .cm-line").allTextContents();
}

export async function noOverflow(page:Page) {
  await page.evaluate(()=>document.fonts.ready);
  expect(await page.evaluate(()=>document.documentElement.scrollWidth-window.innerWidth)).toBeLessThanOrEqual(1);
}
