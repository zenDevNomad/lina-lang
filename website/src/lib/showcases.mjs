export const showcases = {
  sap: {
    name: "SAP S/4HANA with n8n", page: "/showcases/n8n-sap/",
    text: "An n8n workflow receives orders from an online shop. Lina turns each one into a sales order request, and n8n posts it to SAP.",
  },
  kafka: {
    name: "Apache Kafka with Camel Quarkus", page: "/showcases/kafka-camel/",
    text: "A Camel route in a Quarkus app reads shop orders from one Kafka topic. Lina turns them into pick lists for the warehouse, and the route publishes them to another topic.",
  },
};

/** A picture needs a description in the guides. On the home page the text is next to it. */
export const picture = (id, labelled) => labelled ? { role: /** @type {const} */ ("img"), "aria-label": showcases[id].text } : { "aria-hidden": /** @type {const} */ ("true") };
