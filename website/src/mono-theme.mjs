// The colors of code outside the editor, for Shiki: black, white and greys. As in a form, names step
// back and values stand out. The editor and the function reference use the --token-* colors instead.
const theme = (name, type, { ink, body, dim, ground }) => ({
  name, type,
  colors: { "editor.background": ground, "editor.foreground": body },
  settings: [
    { settings: { foreground: body, background: ground } },
    { scope: ["string", "constant.numeric", "constant.language", "constant.other", "entity.name.function", "support.function", "variable.language"], settings: { foreground: ink } },
    { scope: ["keyword", "storage.type", "storage.modifier", "entity.name.type", "support.type.primitive"], settings: { foreground: ink, fontStyle: "bold" } },
    { scope: ["keyword.operator", "punctuation", "meta.brace", "punctuation.definition.string", "support.type.property-name", "entity.name.tag", "entity.other.attribute-name", "comment"], settings: { foreground: dim, fontStyle: "" } },
  ],
});
export const light = theme("lina-light", "light", { ink: "#0b0b0c", body: "#3a3b40", dim: "#66686f", ground: "#f5f5f6" });
export const dark = theme("lina-dark", "dark", { ink: "#ffffff", body: "#d2d3d8", dim: "#9b9da5", ground: "#18181a" });
