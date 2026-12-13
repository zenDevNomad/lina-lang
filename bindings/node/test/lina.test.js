'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const lina = require('..');

const { compile, input, value, LinaError } = lina;

function linaError(fields) {
  return (error) => {
    assert.ok(error instanceof LinaError, `expected a LinaError, got ${error}`);
    assert.ok(error instanceof Error);
    for (const [name, expected] of Object.entries(fields)) assert.equal(error[name], expected, name);
    return true;
  };
}

test('compiles and runs a script', () => {
  const script = compile('%lina 0.1\noutput application/json\n---\n{ total: sum(payload.items.price) }');
  assert.equal(script.outputMediaType, 'application/json');
  assert.deepEqual(script.inputs, [{ name: 'payload', mime: null }]);
  const result = script.run({ payload: { data: '{"items": [{"price": 2}, {"price": 3.5}]}', mime: 'application/json' } });
  assert.ok(result instanceof lina.Result);
  assert.equal(result.mime, 'application/json');
  assert.ok(Buffer.isBuffer(result.bytes));
  assert.deepEqual(JSON.parse(result.text), { total: 5.5 });
  assert.equal(String(result), result.text);
  assert.equal(result.value, undefined);
});

test('compiles and runs Lina', () => {
  const script = compile('%lina 0.1\n---\n[1, 2] map ((x) -> x + 1)');
  assert.deepEqual(script.evaluate(), [2, 3]);
  const named = compile('---\n[1, 2] map ((x) -> x * 10)', { name: 'double.lina' });
  assert.deepEqual(named.evaluate(), [10, 20]);
});

test('reads inputs in data formats', () => {
  const script = compile('%lina 0.1\noutput application/json\n---\n{ csv: payload[1].name, xml: vars.root.item, n: sizeOf(attributes) }');
  const result = script.run({
    payload: input('name\nAda\nGrace\n', 'application/csv'),
    vars: ['<root><item>x</item></root>', 'application/xml'],
    attributes: { data: Buffer.from('[1, 2, 3]'), mime: 'application/json' },
  });
  assert.deepEqual(JSON.parse(result.text), { csv: 'Grace', xml: 'x', n: 3 });
});

test('writes other output formats', () => {
  const csv = compile('%lina 0.1\noutput application/csv\n---\npayload');
  assert.equal(csv.outputMediaType, 'application/csv');
  const result = csv.run({ payload: [{ a: 1, b: 'x' }] });
  assert.equal(result.mime, 'application/csv');
  assert.equal(result.text.trim(), 'a,b\n1,x');
});

test('takes a declared input media type', () => {
  const script = compile('%lina 0.1\ninput payload application/json\noutput application/json\n---\npayload.a');
  assert.deepEqual(script.inputs, [{ name: 'payload', mime: 'application/json' }]);
  assert.equal(script.run({ payload: input('{"a": 7}') }).text, '7');
});

test('round-trips native values', () => {
  const script = compile('%lina 0.1\noutput application/json\n---\npayload');
  const payload = {
    string: 'grüß',
    integer: 42,
    negative: -7,
    double: 1.25,
    bigint: 2n ** 70n,
    decimal: new lina.Decimal('12345678901234567890.125'),
    bool: true,
    nothing: null,
    bytes: Buffer.from([0, 1, 255]),
    list: [1, 'two', [3]],
    nested: { a: { b: 'c' } },
    date: new lina.LocalDate(2026, 10, 20),
    time: new lina.LocalTime(10, 20, 30, 5),
    offsetTime: new lina.OffsetTime(10, 20, 30, 0, 7200),
    localDateTime: new lina.LocalDateTime(2026, 10, 20, 10, 20, 30),
    dateTime: new Date(Date.UTC(2026, 9, 20, 8, 0, 0, 123)),
    zone: new lina.TimeZone('Europe/Berlin'),
    period: new lina.Period(1, 2, 3),
    duration: new lina.Duration(5400, 500),
  };
  assert.deepEqual(script.evaluate({ payload }), payload);
  const big = script.evaluate({ payload: 2n ** 63n });
  assert.equal(big, 2n ** 63n);
  assert.equal(script.evaluate({ payload: 9007199254740993n }), 9007199254740993n);
});

test('maps JavaScript values to Lina types', () => {
  const script = compile('%lina 0.1\noutput application/json\n---\npayload mapObject ((v, k) -> { (k): typeOf(v) as String })');
  const text = script.run({
    payload: value({
      n: 1,
      s: 's',
      b: Buffer.from('x'),
      dt: new Date(0),
      d: new lina.LocalDate(2026, 1, 1),
      lt: new lina.LocalTime(1, 2),
      t: new lina.OffsetTime(1, 2),
      ldt: new lina.LocalDateTime(2026, 1, 1),
      p: new lina.Period(0, 0, 1),
      du: new lina.Duration(1),
      z: new lina.TimeZone('UTC'),
      a: new Set([1]),
      o: new Map([['k', 1]]),
      x: null,
      skipped: undefined,
    }),
  }).text;
  assert.deepEqual(JSON.parse(text), {
    n: 'Number', s: 'String', b: 'Binary', dt: 'DateTime', d: 'Date', lt: 'LocalTime', t: 'Time',
    ldt: 'LocalDateTime', p: 'Period', du: 'Period', z: 'TimeZone', a: 'Array', o: 'Object', x: 'Null',
  });
  assert.equal(compile('payload', {}).evaluate({ payload: NaN }), 'NaN');
  assert.throws(() => script.run({ payload: () => 1 }), linaError({ code: 'LI090' }));
  const cycle = {};
  cycle.self = cycle;
  assert.throws(() => script.run({ payload: cycle }), linaError({ code: 'LI090' }));
});

test('value() keeps an input that looks like {data, mime} native', () => {
  const script = compile('%lina 0.1\noutput application/json\n---\npayload');
  const object = script.run({ payload: value({ data: '1', mime: 'application/json' }) });
  assert.deepEqual(JSON.parse(object.text), { data: '1', mime: 'application/json' });
  const array = script.run({ payload: value(['1', 'application/json']) });
  assert.deepEqual(JSON.parse(array.text), ['1', 'application/json']);
  // Without value(), they are inputs in a data format.
  assert.equal(script.run({ payload: { data: '1', mime: 'application/json' } }).text, '1');
  assert.equal(script.run({ payload: ['[1]', 'application/json'] }).text.replace(/\s/g, ''), '[1]');
  // evaluate treats every plain value as native.
  assert.deepEqual(script.evaluate({ payload: ['1', 'application/json'] }), ['1', 'application/json']);
  assert.equal(script.evaluate({ payload: input('[1]', 'application/json') })[0], 1);
});

test('evaluate returns JavaScript values whatever the output', () => {
  const script = compile(
    '%lina 0.1\noutput application/xml\n---\n{ root: { half: 10 / 4, third: 1 / 3, ' +
      'big: 2 pow 70, day: |2026-10-20| + |P1D|, at: |2026-10-20T10:00:00+02:00|, span: |PT90M| } }',
  );
  const result = script.evaluate();
  assert.equal(result.root.half, 2.5);
  assert.ok(result.root.third instanceof lina.Decimal);
  assert.match(result.root.third.toString(), /^0\.3333333333/);
  assert.equal(result.root.big, 2n ** 70n);
  assert.deepEqual(result.root.day, new lina.LocalDate(2026, 10, 21));
  assert.equal(result.root.day.toString(), '2026-10-21');
  assert.ok(result.root.at instanceof Date);
  assert.equal(result.root.at.toISOString(), '2026-10-20T08:00:00.000Z');
  assert.equal(result.root.span.toString(), 'PT1H30M');
});

test('application/java output gives a native value from run', () => {
  const script = compile('%lina 0.1\noutput application/java\n---\n{ ids: payload.orders.id, due: payload.due + |P1D| }');
  const result = script.run({ payload: { orders: [{ id: 'A' }, { id: 'B' }], due: new lina.LocalDate(2026, 10, 20) } });
  assert.equal(result.mime, 'application/java');
  assert.equal(result.bytes, null);
  assert.equal(result.text, null);
  assert.deepEqual(result.value, { ids: ['A', 'B'], due: new lina.LocalDate(2026, 10, 21) });
});

test('syntax errors have codes and locations', () => {
  assert.throws(
    () => compile('%lina 0.1\noutput application/json\n---\n{ a: }', { name: 'broken.lina' }),
    linaError({ code: 'LP001', kind: 'syntax', line: 4, column: 6, module: 'broken.lina', name: 'LinaError' }),
  );
  try {
    compile('%lina 0.1\n---\n{ a: }');
  } catch (error) {
    assert.match(error.rendered, /^error\[LP001\]/);
    assert.match(error.rendered, /\{ a: \}/);
    assert.match(error.stack, /LinaError/);
  }
});

test('compile and runtime errors have codes', () => {
  assert.throws(
    () => compile('%lina 0.1\nimport x from nope::Mod\n---\n1'),
    linaError({ code: 'LC013', kind: 'compile', line: 2, column: 1 }),
  );
  assert.throws(() => compile('%lina 0.1\n---\nnoSuchFunction(1)').run(), linaError({ code: 'LR004', kind: 'runtime', line: 3 }));
  const script = compile('%lina 0.1\noutput application/json\n---\n\npayload.x + 1');
  assert.throws(() => script.run({ payload: { x: 'a' } }), linaError({ code: 'LR001', kind: 'runtime', line: 5, column: 1 }));
  const failing = compile('%lina 0.1\nimport fail from lina::Runtime\n---\nfail("no")');
  assert.throws(() => failing.run(), linaError({ code: 'LR006', kind: 'runtime' }));
  assert.throws(() => compile('payload').run({ payload: ['{', 'application/json'] }), linaError({ code: 'LR007', kind: 'format' }));
  assert.throws(() => compile('payload').run({ payload: input('{}') }), linaError({ code: 'LR007' }));
  assert.throws(
    () => compile('payload').run({ payload: input('[{"a": 1}, {"a": tru}]', 'application/json') }),
    linaError({ code: 'LR007', dataPath: 'payload[1].a' }),
  );
  assert.throws(() => failing.run(), linaError({ dataPath: null }));
});

test('limits end the run with LR010', () => {
  const deep = compile('%lina 0.1\nvar f = (n) -> if (n == 0) 0 else 1 + f(n - 1)\n---\nf(1000)');
  assert.equal(deep.evaluate(), 1000);
  assert.throws(() => deep.evaluate({}, { maxCallDepth: 100 }), linaError({ code: 'LR010', kind: 'runtime' }));
  const many = compile('%lina 0.1\n---\nto(1, 10000) map $ + 1');
  assert.throws(() => many.run({}, { maxSteps: 100 }), linaError({ code: 'LR010' }));
  assert.throws(() => many.run({}, { maxCollectionLen: 100 }), linaError({ code: 'LR010' }));
  const long = compile('%lina 0.1\nimport repeat from lina::core::Strings\n---\nrepeat("x", 100000)');
  assert.throws(() => long.run({}, { maxStringBytes: 1000 }), linaError({ code: 'LR010' }));
  assert.throws(() => many.run({}, { maxSteps: -1 }), linaError({ code: 'LI091', kind: 'argument' }));
  const echo = compile('%lina 0.1\noutput application/json\n---\npayload');
  const nested = input('[[[1, 2, 3]]]', 'application/json');
  assert.equal(echo.run({ payload: nested }, { maxOutputBytes: 100 }).text.replace(/\s/g, ''), '[[[1,2,3]]]');
  assert.throws(() => echo.run({ payload: nested }, { maxOutputBytes: 5 }), linaError({ code: 'LR010' }));
  assert.throws(() => echo.run({ payload: nested }, { maxJsonDepth: 2 }), linaError({ code: 'LR007' }));
  const big = compile('%lina 0.1\noutput application/json\n---\nsizeOf((1 to 300000) map ((i) -> { i: i, text: "item $(i)" }))');
  assert.throws(() => big.run({}, { maxMemoryBytes: 16 * 1024 * 1024 }), linaError({ code: 'LR010' }));
  assert.equal(big.run({}, { maxMemoryBytes: 4 * 1024 ** 3 }).text, '300000');
});

test('a logged value stays within the limits', () => {
  const shared = compile('%lina 0.1\n---\nsizeOf(log((1 to 40) reduce (i, acc = "ab") -> [acc, acc]))');
  assert.throws(
    () => shared.run({}, { log: () => {}, maxStringBytes: 1024 }),
    linaError({ code: 'LR010' }),
  );
  // A run whose log goes nowhere does not write the value.
  assert.equal(shared.evaluate({}, { maxStringBytes: 1024 }), 2);
});

const SLOW = '%lina 0.1\nvar count = (n) -> if (n <= 0) 0 else count(n - 1)\n---\ncount(1000000000)';

test('a timeout ends the run with LR011', () => {
  const slow = compile(SLOW);
  const started = Date.now();
  assert.throws(() => slow.run({}, { timeoutMs: 50 }), linaError({ code: 'LR011', kind: 'runtime' }));
  assert.ok(Date.now() - started < 5000);
});

test('an abort signal cancels a run with LR011', async () => {
  const slow = compile(SLOW);
  const controller = new AbortController();
  const running = slow.runAsync({}, { signal: controller.signal });
  setTimeout(() => controller.abort(), 20);
  await assert.rejects(running, linaError({ code: 'LR011' }));
  assert.throws(() => slow.run({}, { signal: AbortSignal.abort() }), linaError({ code: 'LR011' }));
});

test('clock, time zone and random seed', () => {
  const script = compile('%lina 0.1\noutput application/json\n---\n{ now: now(), id: uuid(), n: random() }');
  const at = new Date(Date.UTC(2026, 9, 20, 12, 0, 0));
  const first = JSON.parse(script.run({}, { now: at, timeZone: 'Europe/Berlin', randomSeed: 7 }).text);
  const again = JSON.parse(script.run({}, { now: at.getTime(), timeZone: 'Europe/Berlin', randomSeed: 7n }).text);
  assert.equal(first.now, '2026-10-20T14:00:00+02:00');
  assert.deepEqual(again, first);
  const other = JSON.parse(script.run({}, { now: at, randomSeed: 8 }).text);
  assert.equal(other.now, '2026-10-20T12:00:00Z');
  assert.notEqual(other.id, first.id);
  assert.throws(() => script.run({}, { timeZone: 'Mars/Olympus' }), linaError({ code: 'LI091', kind: 'argument' }));
});

test('properties answer prop()', () => {
  const script = compile("%lina 0.1\nimport prop from lina::Runtime\noutput application/json\n---\n{ host: prop('api.host'), port: prop('api.port'), none: prop('missing') }");
  const text = script.run({}, { properties: { 'api.host': 'example.org', 'api.port': 8080 } }).text;
  assert.deepEqual(JSON.parse(text), { host: 'example.org', port: '8080', none: null });
});

test('log output goes to a function', () => {
  const script = compile('%lina 0.1\noutput application/json\n---\nlog("seen", { a: 1 }).a');
  const entries = [];
  assert.equal(script.run({}, { log: (entry) => entries.push(entry) }).text, '1');
  assert.equal(entries.length, 1);
  assert.equal(entries[0].prefix, 'seen');
  assert.equal(entries[0].level, 'info');
  assert.match(entries[0].text, /a: 1/);
  const failing = compile('%lina 0.1\nimport fail from lina::Runtime\n---\nlog("before", 1) + fail("after")');
  const logged = [];
  assert.throws(() => failing.run({}, { log: (entry) => logged.push(entry) }), linaError({ code: 'LR006' }));
  assert.equal(logged.length, 1);
});

function moduleRoot() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'lina-node-'));
  fs.mkdirSync(path.join(dir, 'lib'));
  fs.writeFileSync(path.join(dir, 'lib', 'Fees.lina'), '%lina 0.1\nvar rate = 0.5\nexport var fee = (amount) -> amount * rate\n');
  return dir;
}

test('imports modules from module roots', () => {
  const dir = moduleRoot();
  try {
    const source = '%lina 0.1\nimport fee from lib::Fees\noutput application/json\n---\nfee(payload.amount)';
    const script = compile(source, { moduleRoots: [dir] });
    assert.equal(script.run({ payload: { amount: 10 } }).text, '5');
    const engine = new lina.Engine({ moduleRoots: [dir] });
    assert.equal(engine.compile(source).evaluate({ payload: { amount: 4 } }), 2);
    assert.throws(() => compile(source), (error) => error instanceof LinaError && error.kind === 'compile');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('toBytes and load', () => {
  const dir = moduleRoot();
  const source = '%lina 0.1\nimport fee from lib::Fees\noutput application/json\n---\nfee(payload.amount)';
  const bytes = compile(source, { moduleRoots: [dir], name: 'main.lina' }).toBytes();
  fs.rmSync(dir, { recursive: true, force: true });
  assert.ok(Buffer.isBuffer(bytes));
  const loaded = lina.load(bytes);
  assert.equal(loaded.source, source);
  assert.equal(loaded.run({ payload: { amount: 10 } }).text, '5');
  const viaEngine = new lina.Engine().load(new Uint8Array(bytes));
  assert.equal(viaEngine.evaluate({ payload: { amount: 2 } }), 1);
  assert.throws(() => lina.load(Buffer.from('not a program')), linaError({ code: 'LI093', kind: 'io' }));
});

test('runAsync and evaluateAsync run on the thread pool', async () => {
  const script = compile('%lina 0.1\noutput application/json\n---\nsizeOf(payload)');
  const results = await Promise.all(
    [1, 2, 3, 4].map((n) => script.runAsync({ payload: [JSON.stringify(Array(n).fill(0)), 'application/json'] })),
  );
  assert.deepEqual(
    results.map((result) => result.text),
    ['1', '2', '3', '4'],
  );
  assert.equal(await script.evaluateAsync({ payload: [1, 2] }), 2);
  await assert.rejects(script.runAsync({ payload: [1, 2] }, { maxSteps: 1 }), linaError({ code: 'LR010' }));
  const entries = [];
  const logging = compile('%lina 0.1\n---\nlog("x", 1)');
  await logging.runAsync({}, { log: (entry) => entries.push(entry) });
  assert.equal(entries.length, 1);
});

test('bytes in the native value encoding pass as values', () => {
  const script = compile('%lina 0.1\noutput application/json\n---\npayload.a + 1');
  const bytes = lina.encodeValue({ a: 41 });
  assert.equal(script.run({ payload: input(bytes, lina.VALUE_MEDIA_TYPE) }).text, '42');
  assert.deepEqual(lina.decodeValue(bytes), { a: 41 });
  assert.throws(() => script.run({ payload: input(Buffer.from([99]), lina.VALUE_MEDIA_TYPE) }), linaError({ code: 'LR007' }));
});

/** Arrays and objects nested `levels` deep around null. */
function nested(levels) {
  let value = null;
  for (let i = 0; i < levels; i++) value = i % 2 ? { k: value } : [true, value];
  return value;
}

test('deep values cross the boundary', () => {
  const echo = compile('%lina 0.1\noutput application/java\n---\npayload');
  const deepest = nested(1000);
  assert.deepEqual(lina.encodeValue(echo.evaluate({ payload: deepest })), lina.encodeValue(deepest));
  assert.throws(() => echo.evaluate({ payload: nested(100000) }), /nests more than 1000 levels/);
  const deep = compile('%lina 0.1\noutput application/java\n---\n(1 to 5000) reduce (i, acc = [1]) -> [acc]');
  assert.throws(() => deep.evaluate(), linaError({ code: 'LR007' }));
  // 100,000 arrays of one item each, around null.
  const bytes = Buffer.alloc(100000 * 5 + 1);
  for (let i = 0; i < 100000; i++) bytes.set([8, 1, 0, 0, 0], i * 5);
  assert.throws(() => lina.decodeValue(bytes), /nests more than 1000 levels/);
});

test('deep values convert on a small stack', async () => {
  const { Worker } = require('node:worker_threads');
  const worker = new Worker(
    `
    const { parentPort, workerData } = require('node:worker_threads');
    const values = require(workerData);
    let value = null;
    for (let i = 0; i < 1000; i++) value = i % 2 ? { k: value } : [true, value];
    const bytes = values.encode(value);
    parentPort.postMessage(Buffer.compare(values.encode(values.decode(bytes)), bytes));
    `,
    { eval: true, workerData: path.join(__dirname, '..', 'lib', 'values.js'), resourceLimits: { stackSizeMb: 1 } },
  );
  const result = await new Promise((resolve, reject) => {
    worker.once('message', resolve);
    worker.once('error', reject);
  });
  assert.equal(result, 0);
  await worker.terminate();
});

test('binary outputs come back as bytes', () => {
  const script = compile('%lina 0.1\noutput application/xlsx\n---\n{ Sheet1: payload }');
  const result = script.run({ payload: [{ a: 1, b: 'x' }] });
  assert.equal(result.mime, 'application/xlsx');
  assert.equal(result.bytes.subarray(0, 2).toString('latin1'), 'PK');
  const back = compile('%lina 0.1\ninput payload application/xlsx\noutput application/json\n---\npayload.Sheet1[0].b');
  assert.equal(back.run({ payload: input(result.bytes) }).text, '"x"');
});

test('compilation limits and run privileges are per call', () => {
  const source = 'import * from lina::Runtime\n---\nsizeOf(props())';
  const engine = new lina.Engine();
  for (const compile of [lina.compile, engine.compile.bind(engine)]) {
    assert.throws(() => compile(source, { maxMemoryBytes: 1 }), linaError({ code: 'LR010' }));
    assert.throws(() => compile(source, { timeoutMs: -1 }), linaError({ code: 'LI091' }));
    const script = compile(source, { maxMemoryBytes: 0, timeoutMs: 0 });
    assert.throws(() => script.run({}, { untrusted: true }), /Properties/);
    assert.throws(() => script.evaluate({}, { untrusted: true }), /Properties/);
    assert.equal(script.evaluate(), 0);
  }
});
