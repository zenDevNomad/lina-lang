import takeoff from "./takeoff.mjs";
import inputs from "./inputs.mjs";
import collections from "./collections.mjs";
import reports from "./reports.mjs";
import formats from "./formats.mjs";
import functions from "./functions.mjs";
import dispatch from "./dispatch.mjs";

export const chapters = [takeoff,inputs,collections,reports,formats,functions,dispatch];
export const lessons = chapters.flatMap((chapter, unit) => chapter.lessons.map(lesson => ({
  ...lesson, unit, chapter: chapter.title,
  guide: "/"+lesson.guide+(lesson.guide.includes("#") ? "" : "/"),
})));
