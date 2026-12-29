import workflow from "../../../../bindings/n8n/examples/sap-order.json";

export function GET() {
  return Response.json(workflow);
}
