// The sidebar of the documentation. "Functions" lists the module pages that
// scripts/gen-reference.mjs writes. /reference/ searches the same functions.
export const sidebar = [
  { label: "Quickstart", slug: "getting-started/quickstart" },
  { label: "Command line", slug: "tools/cli" },
  { label: "MuleSoft", slug: "embedding/mulesoft" },
  { label: "Apache Camel", slug: "embedding/camel" },
  { label: "Spring Boot", slug: "embedding/spring-boot" },
  { label: "n8n", slug: "embedding/n8n" },
  { label: "Quarkus", slug: "embedding/quarkus" },
  { label: "Examples", items: [
    { label: "SAP S/4HANA with n8n", slug: "examples/n8n-sap" },
    { label: "Kafka with Camel Quarkus", slug: "examples/kafka-camel" },
  ] },
  { label: "Functions", collapsed: true, items: [{ autogenerate: { directory: "reference/stdlib" } }] },
];
