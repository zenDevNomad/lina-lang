import { once } from 'node:events';
import { join } from 'node:path';
import { Worker } from 'node:worker_threads';
import { NodeConnectionTypes, NodeOperationError } from 'n8n-workflow';
import type { IExecuteFunctions, INodeExecutionData, INodeType, INodeTypeDescription } from 'n8n-workflow';

const maxBytes = 8 * 1024 * 1024;

async function payload(ctx: IExecuteFunctions, items: INodeExecutionData[], i: number, mode: string) {
  const name = 'payload';
  if (mode === 'file') {
    const field = ctx.getNodeParameter('binaryPropertyName', i) as string;
    const file = ctx.helpers.assertBinaryData(i, field);
    const mime = (ctx.getNodeParameter('mimeType', i, '') as string).trim() || file.mimeType;
    const bytes = await ctx.helpers.getBinaryDataBuffer(i, field);
    if (bytes.length > maxBytes) throw new Error('Input file exceeds 8 MiB');
    return { name, mime, base64: bytes.toString('base64') };
  }
  const text = JSON.stringify(mode === 'all' ? items.map(item => item.json) : items[i].json);
  if (Buffer.byteLength(text) > maxBytes) throw new Error('JSON payload exceeds 8 MiB');
  return { name, text, mime: 'application/json' };
}

interface Result {
  mime: string;
  text: string;
  base64?: string;
}

async function outputs(ctx: IExecuteFunctions, result: Result, i: number, pairedItem: INodeExecutionData['pairedItem']) {
  const { mime, text, base64 } = result;
  if (ctx.getNodeParameter('output', i, 'items') === 'file') {
    const fileName = ctx.getNodeParameter('fileName', i) as string;
    const bytes = base64 ? Buffer.from(base64, 'base64') : Buffer.from(text);
    const data = await ctx.helpers.prepareBinaryData(bytes, fileName, mime);
    return [{ json: {}, binary: { data }, pairedItem }];
  }
  const mediaType = mime.split(';')[0];
  if (base64 || mediaType === 'application/octet-stream') throw new Error('Select File as the output for binary results');
  if (mediaType !== 'application/json') {
    return [{ json: { text, mimeType: mime }, pairedItem }];
  }
  const value = JSON.parse(text);
  return (Array.isArray(value) ? value : [value]).map(entry => ({
    json: entry !== null && typeof entry === 'object' && !Array.isArray(entry) ? entry : { value: entry },
    pairedItem,
  }));
}

export class Lina implements INodeType {
  description: INodeTypeDescription = {
    displayName: 'Lina Transform',
    name: 'lina',
    icon: 'file:lina.svg',
    group: ['transform'],
    version: 1,
    description: 'Transform and validate items or files locally with a Lina script',
    defaults: { name: 'Lina Transform' },
    inputs: [NodeConnectionTypes.Main],
    outputs: [NodeConnectionTypes.Main],
    properties: [
      {
        displayName: 'Input', name: 'input', type: 'options', default: 'each', noDataExpression: true,
        options: [
          { name: 'Each Item', value: 'each', description: 'Run once for each JSON object' },
          { name: 'All Items', value: 'all', description: 'Run once with an array of all JSON objects' },
          { name: 'File on Each Item', value: 'file', description: 'Read a binary field using its media type' },
        ],
      },
      {
        displayName: 'Input Binary Field', name: 'binaryPropertyName', type: 'string',
        default: 'data', required: true, displayOptions: { show: { input: ['file'] } },
      },
      {
        displayName: 'Input Media Type', name: 'mimeType', type: 'string', default: '',
        placeholder: 'application/csv', description: 'Leave empty to use the media type of the input file',
        displayOptions: { show: { input: ['file'] } },
      },
      {
        displayName: 'Lina Script', name: 'script', type: 'string', default: 'payload',
        typeOptions: { rows: 12 }, required: true, noDataExpression: true,
        description: 'Use payload for the selected input. Scripts run locally without network or file access.',
      },
      {
        displayName: 'Output', name: 'output', type: 'options', default: 'items', noDataExpression: true,
        options: [
          { name: 'Items', value: 'items', description: 'Split JSON arrays into items or return text with its media type' },
          { name: 'File', value: 'file', description: 'Write the exact output bytes to the data binary field' },
        ],
      },
      {
        displayName: 'File Name', name: 'fileName', type: 'string', default: 'output.json',
        required: true, displayOptions: { show: { output: ['file'] } },
      },
    ],
  };

  async execute(this: IExecuteFunctions): Promise<INodeExecutionData[][]> {
    const items = this.getInputData();
    if (!items.length) return [[]];
    const mode = this.getNodeParameter('input', 0) as string;
    const script = this.getNodeParameter('script', 0) as string;
    const signal = this.getExecutionCancelSignal();
    const out: INodeExecutionData[] = [];
    let worker: Worker | undefined;
    try {
      for (let i = 0; i < (mode === 'all' ? 1 : items.length); i++) {
        const pairedItem = mode === 'all' ? items.map((_, item) => ({ item })) : { item: i };
        signal?.throwIfAborted();
        try {
          const input = await payload(this, items, i, mode);
          worker ??= new Worker(join(__dirname, 'worker.js'), { workerData: script });
          const timeout = AbortSignal.timeout(10_000);
          const stop = signal ? AbortSignal.any([signal, timeout]) : timeout;
          worker.postMessage(input);
          const [result] = await once(worker, 'message', { signal: stop }).catch(async error => {
            await worker?.terminate();
            worker = undefined;
            throw error;
          });
          if (result.error) throw new Error(result.error);
          for (const item of await outputs(this, result, i, pairedItem)) out.push(item);
        } catch (error) {
          signal?.throwIfAborted();
          const message = error instanceof Error && error.name === 'AbortError'
            ? 'Lina exceeded 10 seconds' : error instanceof Error ? error.message : String(error);
          if (!this.continueOnFail()) throw new NodeOperationError(this.getNode(), message, { itemIndex: i });
          out.push({ json: { error: message }, pairedItem });
        }
      }
      return [out];
    } finally {
      await worker?.terminate();
    }
  }
}
