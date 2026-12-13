// The sidebar. Most groups list the pages of one directory under
// src/content/docs; pages order themselves with `sidebar.order` in their
// front matter. Groups start closed, except the one with the current page.
const dir = (label, directory, collapsed = true) => ({
  label,
  collapsed,
  items: [{ autogenerate: { directory } }],
});

export const sidebar = [
  { label: "Documentation", slug: "docs" },
  {
    label: "Getting started",
    collapsed: true,
    items: [
      { label: "Installation", slug: "getting-started/installation" },
      { label: "Quickstart", slug: "getting-started/quickstart" },
    ],
  },
  dir("Language guide", "guide"),
  dir("Data formats", "formats"),
  dir("Cookbook", "cookbook"),
  dir("Tools", "tools"),
  dir("Embedding", "embedding"),
  {
    label: "Reference",
    collapsed: true,
    items: [
      { label: "Overview", slug: "reference/overview" },
      dir("Standard library", "reference/stdlib"),
      dir("Specification", "reference/spec"),
      { label: "Error codes", slug: "reference/error-codes" },
      { label: "Configuration", slug: "reference/configuration" },
      { label: "Versioning and stability", slug: "reference/stability" },
      { label: "Changelog", slug: "reference/changelog" },
    ],
  },
];
