import basics from "./basics.mjs";
import inputs from "./inputs.mjs";
import collections from "./collections.mjs";
import reports from "./reports.mjs";
import formats from "./formats.mjs";
import functions from "./functions.mjs";
import integration from "./integration.mjs";

export const chapters = [basics,inputs,collections,reports,formats,functions,integration];
export const lessons = chapters.flatMap((chapter, unit) => chapter.lessons.map(lesson => ({
  ...lesson, unit, chapter: chapter.title,
  /** The function to look up, as "module/name". @type {string | undefined} */
  uses: "uses" in lesson ? lesson.uses : undefined,
})));
