---
title: Prepare an SAP sales order in n8n
description: Turn a shop order into a Sales Order A2X request for SAP S/4HANA. Import the sample workflow or run the mapping in Lina Studio.
---

The shop sends one order with two lines. SAP S/4HANA expects a sales area, a sold-to party and an array of sales order items. In this example n8n passes the order to **Lina Transform**, which prepares a single JSON request body.

<a href="/lina/examples/sap-order.json" download="sap-order.json">Download the n8n workflow</a> and import it into [self-hosted n8n with Lina installed](/lina/embedding/n8n/). Select **Execute workflow** and inspect the output of **Lina Transform**. The workflow ends there. It needs no credentials and sends nothing to SAP.

## Start with the shop order

The **Sample order** node supplies this item. The shop already knows the SAP customer and product IDs. Keep them as strings so leading zeros survive.

```json title="order.json" test="sales" input
{
  "id": "SO-1042",
  "customerId": "10100001",
  "items": [
    { "sku": "VLV-10", "qty": 2 },
    { "sku": "PMP-88", "qty": 1 }
  ]
}
```

## Map the header and items

Choose **Each Item** as input and **Items** as output. The script runs once per order. The inner `map` keeps both lines together in `_Item`.

```lina title="sales-order.lina" test="sales"
type Line = { sku: String, qty: Number }
input payload: { id: String, customerId: String, items: Array<Line> }
output application/json
---
{
  SalesOrderType: "OR",
  SalesOrganization: "1010",
  DistributionChannel: "10",
  OrganizationDivision: "00",
  SoldToParty: payload.customerId,
  PurchaseOrderByCustomer: payload.id,
  _Item: payload.items map (line) -> {
    Product: line.sku,
    RequestedQuantity: line.qty,
    RequestedQuantityISOUnit: "PCE"
  }
}
```

```json title="Request body" test="sales" output loose
{
  "SalesOrderType": "OR",
  "SalesOrganization": "1010",
  "DistributionChannel": "10",
  "OrganizationDivision": "00",
  "SoldToParty": "10100001",
  "PurchaseOrderByCustomer": "SO-1042",
  "_Item": [
    { "Product": "VLV-10", "RequestedQuantity": 2, "RequestedQuantityISOUnit": "PCE" },
    { "Product": "PMP-88", "RequestedQuantity": 1, "RequestedQuantityISOUnit": "PCE" }
  ]
}
```

Try changing the second quantity to `"one"` in Studio. Lina reports `payload.items[1].qty` before the workflow can send an invalid request.

## Connect a test tenant

Replace the sample sales area, order type, unit and IDs with values from your SAP system. If the shop uses its own IDs, look up their SAP equivalents before this step.

Add an **HTTP Request** node after **Lina Transform**. Set the method to `POST`, choose JSON for the body and use the expression `{{ $json }}`. Append this path to your SAP host.

```text
/sap/opu/odata4/sap/api_salesorder/srvd_a2x/sap/salesorder/0001/SalesOrder
```

Configure authentication and CSRF handling in n8n. Check [SAP’s Sales Order A2X create examples](https://help.sap.com/docs/SAP_S4HANA_CLOUD/03c04db2a7434731b7fe21dca77440da/9c75cb47849149ca8a5c644c98965ff1.html) for the headers and fields your tenant accepts. A successful POST creates an order. Check for an existing order before retrying an ambiguous response.

See how [Camel Quarkus turns the same order into a Kafka event](/lina/examples/kafka-camel/).
