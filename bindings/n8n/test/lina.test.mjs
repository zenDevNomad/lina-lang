import assert from 'node:assert/strict';
import test from 'node:test';
import { Lina } from '../dist/Lina.node.js';
import workflow from '../examples/sap-order.json' with { type: 'json' };

const node = new Lina();
const defaults = Object.fromEntries(node.description.properties.map(p => [p.name, p.default]));

// Only supply the n8n execution context. Run the packaged worker and engine.
async function execute(items, parameters = {}, { signal, keepGoing = false } = {}) {
  const values = { ...defaults, ...parameters };
  const [results] = await node.execute.call({
    getNode: () => ({ name: 'Lina Transform', type: 'n8n-nodes-lina.lina' }),
    getInputData: () => items,
    getNodeParameter: key => values[key],
    getExecutionCancelSignal: () => signal,
    continueOnFail: () => keepGoing,
    helpers: {
      assertBinaryData: (i, field) => items[i].binary[field],
      getBinaryDataBuffer: async (i, field) => items[i].binary[field].bytes,
      prepareBinaryData: async (bytes, fileName, mimeType) => ({ bytes, fileName, mimeType }),
    },
  });
  return results;
}

test('no input produces no items, even in batch mode', async () => {
  assert.deepEqual(await execute([], { input: 'all' }), []);
});

test('each order produces one SAP document and links to the source item', async () => {
  const [, sample, mapping] = workflow.nodes;
  const order = JSON.parse(sample.parameters.jsonOutput);
  const items = await execute([{ json: order }, { json: { ...order, id: 'SO-1043' } }], mapping.parameters);
  assert.deepEqual(items.map(item => item.pairedItem), [{ item: 0 }, { item: 1 }]);
  assert.deepEqual(items.map(item => item.json.PurchaseOrderByCustomer), ['SO-1042', 'SO-1043']);
  assert.equal(items[0].json.SoldToParty, order.customerId);
  assert.deepEqual(items[0].json._Item, [
    { Product: 'VLV-10', RequestedQuantity: 2, RequestedQuantityISOUnit: 'PCE' },
    { Product: 'PMP-88', RequestedQuantity: 1, RequestedQuantityISOUnit: 'PCE' },
  ]);
});

test('arrays fan out and scalars keep their value and input link', async () => {
  const items = await execute([{ json: { list: [0, false] } }, { json: { list: [null, { id: 2 }] } }], { script: 'payload.list' });
  assert.deepEqual(items.map(item => item.json), [{ value: 0 }, { value: false }, { value: null }, { id: 2 }]);
  assert.deepEqual(items.map(item => item.pairedItem.item), [0, 0, 1, 1]);
});

test('one aggregate points to every contributing item', async () => {
  const items = await execute([{ json: { qty: 2 } }, { json: { qty: 1 } }], { input: 'all', script: 'sum(payload.qty)' });
  assert.deepEqual(items, [{ json: { value: 3 }, pairedItem: [{ item: 0 }, { item: 1 }] }]);
});

test('file input uses the selected binary field and media type override', async () => {
  const bytes = Buffer.from('sku,qty\nVLV-10,2\nPMP-88,1');
  const items = await execute([{ json: {}, binary: { report: { bytes, mimeType: 'text/plain' } } }], {
    input: 'file', binaryPropertyName: 'report', mimeType: 'text/csv',
    script: 'payload map (i) -> { id: i.sku, qty: i.qty as Number }',
  });
  assert.deepEqual(items.map(item => item.json), [{ id: 'VLV-10', qty: 2 }, { id: 'PMP-88', qty: 1 }]);
});

test('file output preserves arbitrary bytes and the media type', async () => {
  const bytes = Buffer.from([0, 255, 128, 1]);
  const input = [{ json: {}, binary: { data: { bytes, mimeType: 'application/octet-stream' } } }];
  const parameters = { input: 'file', script: 'output application/octet-stream\n---\npayload' };
  const [result] = await execute(input, { ...parameters, output: 'file', fileName: 'order.bin' });
  assert.deepEqual(result.binary.data, { bytes, fileName: 'order.bin', mimeType: 'application/octet-stream' });
  await assert.rejects(execute(input, parameters), /Select File/);
});

test('XML output is available as text', async () => {
  const [item] = await execute([{ json: { sku: 'A&B' } }], { script: 'output application/xml\n---\n{ sku: payload.sku }' });
  assert.equal(item.json.mimeType, 'application/xml');
  assert.match(item.json.text, /<sku>A&amp;B<\/sku>/);
});

test('input errors identify the field, and Continue processes the next item', async () => {
  const items = [{ json: { qty: 'one' } }, { json: { qty: 2 } }];
  const parameters = { script: 'input payload: { qty: Number }\n---\npayload' };
  await assert.rejects(execute(items, parameters), /payload\.qty.*expected Number/);
  const [error, next] = await execute(items, parameters, { keepGoing: true });
  assert.match(error.json.error, /payload\.qty/);
  assert.deepEqual(error.pairedItem, { item: 0 });
  assert.deepEqual(next, { json: { qty: 2 }, pairedItem: { item: 1 } });
});

test('enforce the input limit and let cancellation stop the workflow', async () => {
  await assert.rejects(execute([{ json: { text: 'a'.repeat(8 * 1024 * 1024) } }]), /exceeds 8 MiB/);
  const signal = AbortSignal.abort(new Error('Cancelled'));
  await assert.rejects(execute([{ json: {} }], {}, { signal, keepGoing: true }), /Cancelled/);
});
