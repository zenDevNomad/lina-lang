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
  { label: "Showcases", items: [
    { label: "SAP S/4HANA with n8n", slug: "showcases/n8n-sap" },
    { label: "Kafka with Camel Quarkus", slug: "showcases/kafka-camel" },
  ] },
  { label: "Functions", collapsed: true, items: [{ autogenerate: { directory: "reference/stdlib" } }] },
];
