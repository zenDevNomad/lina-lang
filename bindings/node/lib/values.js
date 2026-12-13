'use strict';

// JavaScript representations of Lina values that JavaScript has no type
// for, and the conversion of JavaScript values to and from Lina's native
// value encoding (`application/vnd.lina.value`, see docs/hosts.md).

const MAX_DEPTH = 1000;

const NULL = 0;
const FALSE = 1;
const TRUE = 2;
const INTEGER = 3;
const DOUBLE = 4;
const DECIMAL = 5;
const STRING = 6;
const BINARY = 7;
const ARRAY = 8;
const OBJECT = 9;
const DATE = 10;
const LOCAL_TIME = 11;
const TIME = 12;
const LOCAL_DATE_TIME = 13;
const DATE_TIME = 14;
const TIME_ZONE = 15;
const PERIOD = 16;
const DURATION = 17;

const I64_MIN = -(2n ** 63n);
const I64_MAX = 2n ** 63n - 1n;
const DECIMAL_TEXT = /^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/;

function pad(number, width) {
  const text = String(Math.abs(number)).padStart(width, '0');
  return number < 0 ? `-${text}` : text;
}

function dateText(year, month, day) {
  const y = year >= 0 && year <= 9999 ? pad(year, 4) : (year < 0 ? '-' : '+') + pad(Math.abs(year), 6);
  return `${y}-${pad(month, 2)}-${pad(day, 2)}`;
}

function timeText(hour, minute, second, nanosecond) {
  let text = `${pad(hour, 2)}:${pad(minute, 2)}:${pad(second, 2)}`;
  if (nanosecond) text += `.${pad(nanosecond, 9).replace(/0+$/, '')}`;
  return text;
}

function offsetText(seconds) {
  if (seconds === 0) return 'Z';
  const sign = seconds < 0 ? '-' : '+';
  const total = Math.abs(seconds);
  const rest = total % 60;
  const text = `${sign}${pad(Math.floor(total / 3600), 2)}:${pad(Math.floor(total / 60) % 60, 2)}`;
  return rest ? `${text}:${pad(rest, 2)}` : text;
}

function integer(value, name, min, max) {
  if (!Number.isInteger(value) || value < min || value > max) {
    throw new RangeError(`${name} must be a whole number from ${min} to ${max}, not ${value}`);
  }
  return value;
}

/** A decimal number that a JavaScript number cannot hold exactly, as text. */
class Decimal {
  constructor(text) {
    text = String(text);
    if (!DECIMAL_TEXT.test(text)) throw new RangeError(`\`${text}\` is not a decimal number`);
    this.text = text;
    Object.freeze(this);
  }
  toString() {
    return this.text;
  }
  toJSON() {
    return this.text;
  }
  /** The nearest JavaScript number. */
  toNumber() {
    return Number(this.text);
  }
  valueOf() {
    return Number(this.text);
  }
}

/** A Lina `Date`: a calendar date without time or zone. */
class LocalDate {
  constructor(year, month, day) {
    this.year = integer(year, 'year', -9999, 9999);
    this.month = integer(month, 'month', 1, 12);
    this.day = integer(day, 'day', 1, 31);
    Object.freeze(this);
  }
  toString() {
    return dateText(this.year, this.month, this.day);
  }
  toJSON() {
    return this.toString();
  }
}

/** A Lina `LocalTime`: a time of day without offset. */
class LocalTime {
  constructor(hour, minute, second = 0, nanosecond = 0) {
    this.hour = integer(hour, 'hour', 0, 23);
    this.minute = integer(minute, 'minute', 0, 59);
    this.second = integer(second, 'second', 0, 59);
    this.nanosecond = integer(nanosecond, 'nanosecond', 0, 999_999_999);
    Object.freeze(this);
  }
  toString() {
    return timeText(this.hour, this.minute, this.second, this.nanosecond);
  }
  toJSON() {
    return this.toString();
  }
}

/** A Lina `Time`: a time of day with a UTC offset in seconds. */
class OffsetTime {
  constructor(hour, minute, second = 0, nanosecond = 0, offsetSeconds = 0) {
    this.hour = integer(hour, 'hour', 0, 23);
    this.minute = integer(minute, 'minute', 0, 59);
    this.second = integer(second, 'second', 0, 59);
    this.nanosecond = integer(nanosecond, 'nanosecond', 0, 999_999_999);
    this.offsetSeconds = integer(offsetSeconds, 'offsetSeconds', -93_599, 93_599);
    Object.freeze(this);
  }
  toString() {
    return timeText(this.hour, this.minute, this.second, this.nanosecond) + offsetText(this.offsetSeconds);
  }
  toJSON() {
    return this.toString();
  }
}

/** A Lina `LocalDateTime`: a date and time without offset or zone. */
class LocalDateTime {
  constructor(year, month, day, hour = 0, minute = 0, second = 0, nanosecond = 0) {
    this.year = integer(year, 'year', -9999, 9999);
    this.month = integer(month, 'month', 1, 12);
    this.day = integer(day, 'day', 1, 31);
    this.hour = integer(hour, 'hour', 0, 23);
    this.minute = integer(minute, 'minute', 0, 59);
    this.second = integer(second, 'second', 0, 59);
    this.nanosecond = integer(nanosecond, 'nanosecond', 0, 999_999_999);
    Object.freeze(this);
  }
  toString() {
    return `${dateText(this.year, this.month, this.day)}T${timeText(this.hour, this.minute, this.second, this.nanosecond)}`;
  }
  toJSON() {
    return this.toString();
  }
}

/** A Lina `TimeZone`: an IANA name such as `Europe/Berlin`, or an offset such as `+02:00`. */
class TimeZone {
  constructor(id) {
    this.id = String(id);
    Object.freeze(this);
  }
  toString() {
    return this.id;
  }
  toJSON() {
    return this.id;
  }
}

/** A Lina date-based `Period` such as `|P1Y2M3D|`. */
class Period {
  constructor(years = 0, months = 0, days = 0) {
    this.years = integer(years, 'years', -(2 ** 31), 2 ** 31 - 1);
    this.months = integer(months, 'months', -(2 ** 31), 2 ** 31 - 1);
    this.days = integer(days, 'days', -(2 ** 31), 2 ** 31 - 1);
    Object.freeze(this);
  }
  toString() {
    if (!this.years && !this.months && !this.days) return 'P0D';
    return `P${this.years ? `${this.years}Y` : ''}${this.months ? `${this.months}M` : ''}${this.days ? `${this.days}D` : ''}`;
  }
  toJSON() {
    return this.toString();
  }
}

/** A Lina time-based `Period` such as `|PT1H30M|`: seconds and nanoseconds (0 to 999,999,999). */
class Duration {
  constructor(seconds = 0, nanoseconds = 0) {
    if (typeof seconds === 'bigint') {
      if (seconds < I64_MIN || seconds > I64_MAX) throw new RangeError('seconds is out of range');
      if (seconds >= BigInt(Number.MIN_SAFE_INTEGER) && seconds <= BigInt(Number.MAX_SAFE_INTEGER)) {
        seconds = Number(seconds);
      }
    } else {
      integer(seconds, 'seconds', Number.MIN_SAFE_INTEGER, Number.MAX_SAFE_INTEGER);
    }
    this.seconds = seconds;
    this.nanoseconds = integer(nanoseconds, 'nanoseconds', 0, 999_999_999);
    Object.freeze(this);
  }
  toString() {
    let seconds = BigInt(this.seconds);
    let nanos = this.nanoseconds;
    if (seconds === 0n && nanos === 0) return 'PT0S';
    const negative = seconds < 0n;
    if (negative && nanos) {
      seconds += 1n;
      nanos = 1_000_000_000 - nanos;
    }
    const abs = negative ? -seconds : seconds;
    const hours = abs / 3600n;
    const minutes = (abs / 60n) % 60n;
    const secs = abs % 60n;
    const sign = negative ? '-' : '';
    let text = 'PT';
    if (hours) text += `${sign}${hours}H`;
    if (minutes) text += `${sign}${minutes}M`;
    if (secs || nanos) {
      text += `${sign}${secs}${nanos ? `.${pad(nanos, 9).replace(/0+$/, '')}` : ''}S`;
    }
    return text;
  }
  toJSON() {
    return this.toString();
  }
}

/** Grows as values are written. */
class Writer {
  constructor() {
    this.buffer = Buffer.allocUnsafe(256);
    this.at = 0;
  }
  reserve(len) {
    if (this.at + len <= this.buffer.length) return;
    let size = this.buffer.length * 2;
    while (size < this.at + len) size *= 2;
    const grown = Buffer.allocUnsafe(size);
    this.buffer.copy(grown, 0, 0, this.at);
    this.buffer = grown;
  }
  u8(value) {
    this.reserve(1);
    this.buffer[this.at++] = value;
  }
  u32(value) {
    if (value > 0xffff_ffff) throw new RangeError(`${value} items or bytes are too many for a Lina value`);
    this.reserve(4);
    this.at = this.buffer.writeUInt32LE(value, this.at);
  }
  i32(value) {
    this.reserve(4);
    this.at = this.buffer.writeInt32LE(value, this.at);
  }
  i64(value) {
    this.reserve(8);
    this.at = this.buffer.writeBigInt64LE(value, this.at);
  }
  f64(value) {
    this.reserve(8);
    this.at = this.buffer.writeDoubleLE(value, this.at);
  }
  text(value) {
    const len = Buffer.byteLength(value, 'utf8');
    this.u32(len);
    this.reserve(len);
    this.at += this.buffer.write(value, this.at, len, 'utf8');
  }
  bytes(value) {
    this.u32(value.length);
    this.reserve(value.length);
    this.buffer.set(value, this.at);
    this.at += value.length;
  }
  date(year, month, day) {
    this.i32(year);
    this.u8(month);
    this.u8(day);
  }
  time(hour, minute, second, nanosecond) {
    this.u8(hour);
    this.u8(minute);
    this.u8(second);
    this.reserve(4);
    this.at = this.buffer.writeUInt32LE(nanosecond, this.at);
  }
  result() {
    return this.buffer.subarray(0, this.at);
  }
}

/**
 * A JavaScript value in Lina's native value encoding. The arrays and
 * objects being written are kept on a stack of their own, innermost last,
 * so a deep value needs no deeper call stack than a flat one.
 */
function encode(value) {
  const w = new Writer();
  const ancestors = new Set();
  const stack = [];
  let next = value;
  let pending = true;
  for (;;) {
    if (pending) {
      pending = false;
      const open = writeValue(w, next, ancestors, stack.length);
      if (open) stack.push(open);
    }
    const top = stack[stack.length - 1];
    if (!top) return w.result();
    if (top.index < top.members.length) {
      const member = top.members[top.index++];
      if (top.keyed) {
        w.text(member[0]);
        next = member[1];
      } else {
        next = member;
      }
      pending = true;
    } else {
      stack.pop();
      ancestors.delete(top.value);
    }
  }
}

/**
 * Writes a value; for an array or object, its tag and count, and returns
 * it with the members to write next (`[key, item]` pairs for objects).
 */
function writeValue(w, value, ancestors, depth) {
  while (value instanceof Number || value instanceof String || value instanceof Boolean) {
    value = value.valueOf();
  }
  if (value === null || value === undefined) return w.u8(NULL);
  switch (typeof value) {
    case 'boolean':
      return w.u8(value ? TRUE : FALSE);
    case 'number':
      if (Number.isSafeInteger(value) && !Object.is(value, -0)) {
        w.u8(INTEGER);
        return w.i64(BigInt(value));
      }
      w.u8(DOUBLE);
      return w.f64(value);
    case 'bigint':
      if (value >= I64_MIN && value <= I64_MAX) {
        w.u8(INTEGER);
        return w.i64(value);
      }
      w.u8(DECIMAL);
      return w.text(value.toString());
    case 'string':
      w.u8(STRING);
      return w.text(value);
    case 'object':
      break;
    default:
      throw new TypeError(`a ${typeof value} has no Lina value`);
  }
  if (value instanceof Decimal) {
    w.u8(DECIMAL);
    return w.text(value.text);
  }
  if (value instanceof Uint8Array) {
    w.u8(BINARY);
    return w.bytes(value);
  }
  if (value instanceof ArrayBuffer) {
    w.u8(BINARY);
    return w.bytes(new Uint8Array(value));
  }
  if (value instanceof Date) {
    const ms = value.getTime();
    if (Number.isNaN(ms)) throw new TypeError('an invalid Date has no Lina value');
    w.u8(DATE_TIME);
    w.date(value.getUTCFullYear(), value.getUTCMonth() + 1, value.getUTCDate());
    w.time(value.getUTCHours(), value.getUTCMinutes(), value.getUTCSeconds(), value.getUTCMilliseconds() * 1_000_000);
    w.i32(0);
    return w.text('');
  }
  if (value instanceof LocalDate) {
    w.u8(DATE);
    return w.date(value.year, value.month, value.day);
  }
  if (value instanceof LocalTime) {
    w.u8(LOCAL_TIME);
    return w.time(value.hour, value.minute, value.second, value.nanosecond);
  }
  if (value instanceof OffsetTime) {
    w.u8(TIME);
    w.time(value.hour, value.minute, value.second, value.nanosecond);
    return w.i32(value.offsetSeconds);
  }
  if (value instanceof LocalDateTime) {
    w.u8(LOCAL_DATE_TIME);
    w.date(value.year, value.month, value.day);
    return w.time(value.hour, value.minute, value.second, value.nanosecond);
  }
  if (value instanceof TimeZone) {
    w.u8(TIME_ZONE);
    return w.text(value.id);
  }
  if (value instanceof Period) {
    w.u8(PERIOD);
    w.i32(value.years);
    w.i32(value.months);
    return w.i32(value.days);
  }
  if (value instanceof Duration) {
    w.u8(DURATION);
    w.i64(BigInt(value.seconds));
    return w.i32(value.nanoseconds);
  }
  if (depth >= MAX_DEPTH) throw new RangeError(`the value nests more than ${MAX_DEPTH} levels deep`);
  if (ancestors.has(value)) throw new TypeError('the value contains itself');
  ancestors.add(value);
  if (Array.isArray(value) || value instanceof Set) {
    const items = Array.isArray(value) ? value : [...value];
    w.u8(ARRAY);
    w.u32(items.length);
    return { value, members: items, keyed: false, index: 0 };
  }
  const entries =
    value instanceof Map
      ? [...value].map(([key, item]) => [String(key), item])
      : Object.keys(value)
          .filter((key) => value[key] !== undefined)
          .map((key) => [key, value[key]]);
  w.u8(OBJECT);
  w.u32(entries.length);
  return { value, members: entries, keyed: true, index: 0 };
}

/** Digits without leading or trailing zeros and the power of ten of the last one. */
function canonical(text) {
  const match = /^([+-]?)(\d*)\.?(\d*)(?:[eE]([+-]?\d+))?$/.exec(text);
  if (!match) return text;
  const [, sign, whole, fraction, exponent] = match;
  let digits = (whole + fraction).replace(/^0+/, '');
  if (!digits) return '0';
  let power = Number(exponent || 0) - fraction.length;
  const trimmed = digits.replace(/0+$/, '');
  power += digits.length - trimmed.length;
  digits = trimmed;
  return `${sign === '-' ? '-' : ''}${digits}e${power}`;
}

/**
 * A decimal as JavaScript sees it: a whole number as a number when it is
 * safe, else a bigint; any other number as a number when the number prints
 * as the same value, else a Decimal.
 */
function decimal(text) {
  if (/^[+-]?\d+$/.test(text)) return smallest(BigInt(text));
  const number = Number(text);
  if (Number.isFinite(number) && canonical(String(number)) === canonical(text)) return number;
  return new Decimal(text);
}

/** Reads Lina's native value encoding. */
/**
 * A value in Lina's native value encoding as JavaScript values. The arrays
 * and objects being filled are kept on a stack of their own.
 */
function decode(buffer) {
  const r = { buffer, at: 0 };
  const stack = [];
  for (;;) {
    const top = stack[stack.length - 1];
    if (top && top.object) top.key = text(r);
    if (stack.length > MAX_DEPTH) throw new RangeError(`the value nests more than ${MAX_DEPTH} levels deep`);
    let value = read(r);
    if (value instanceof Filling) {
      if (value.left > 0) {
        stack.push(value);
        continue;
      }
      value = value.value();
    }
    // The value completes the containers whose last member it is.
    for (;;) {
      const container = stack[stack.length - 1];
      if (!container) return value;
      container.add(value);
      if (container.left > 0) break;
      stack.pop();
      value = container.value();
    }
  }
}

/** An array or object being read, with the members it has left. */
class Filling {
  constructor(count, object) {
    this.left = count;
    this.object = object;
    this.items = object ? {} : new Array(count);
    this.index = 0;
    this.key = '';
  }

  add(item) {
    this.left--;
    if (!this.object) {
      this.items[this.index++] = item;
    } else if (this.key === '__proto__') {
      Object.defineProperty(this.items, this.key, { value: item, enumerable: true, writable: true, configurable: true });
    } else {
      this.items[this.key] = item;
    }
  }

  value() {
    return this.items;
  }
}

function take(r, len) {
  if (r.at + len > r.buffer.length) throw new RangeError('the native value ends early');
  const at = r.at;
  r.at += len;
  return at;
}
const u8 = (r) => r.buffer[take(r, 1)];
const u32 = (r) => r.buffer.readUInt32LE(take(r, 4));
const i32 = (r) => r.buffer.readInt32LE(take(r, 4));
const i64 = (r) => r.buffer.readBigInt64LE(take(r, 8));
function text(r) {
  const len = u32(r);
  const at = take(r, len);
  return r.buffer.toString('utf8', at, at + len);
}
function smallest(big) {
  return big >= BigInt(Number.MIN_SAFE_INTEGER) && big <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(big) : big;
}
function civil(r) {
  const year = i32(r);
  const month = u8(r);
  const day = u8(r);
  const hour = u8(r);
  const minute = u8(r);
  const second = u8(r);
  const nanosecond = u32(r);
  return { year, month, day, hour, minute, second, nanosecond };
}

/** Reads a tag and its payload; for an array or object, a `Filling` for its members. */
function read(r) {
  switch (u8(r)) {
    case NULL:
      return null;
    case FALSE:
      return false;
    case TRUE:
      return true;
    case INTEGER:
      return smallest(i64(r));
    case DOUBLE:
      return r.buffer.readDoubleLE(take(r, 8));
    case DECIMAL:
      return decimal(text(r));
    case STRING:
      return text(r);
    case BINARY: {
      const len = u32(r);
      const at = take(r, len);
      return Buffer.from(r.buffer.subarray(at, at + len));
    }
    case ARRAY:
      return new Filling(u32(r), false);
    case OBJECT:
      return new Filling(u32(r), true);
    case DATE: {
      const year = i32(r);
      const month = u8(r);
      return new LocalDate(year, month, u8(r));
    }
    case LOCAL_TIME: {
      const hour = u8(r);
      const minute = u8(r);
      const second = u8(r);
      return new LocalTime(hour, minute, second, u32(r));
    }
    case TIME: {
      const hour = u8(r);
      const minute = u8(r);
      const second = u8(r);
      const nanosecond = u32(r);
      return new OffsetTime(hour, minute, second, nanosecond, i32(r));
    }
    case LOCAL_DATE_TIME: {
      const c = civil(r);
      return new LocalDateTime(c.year, c.month, c.day, c.hour, c.minute, c.second, c.nanosecond);
    }
    case DATE_TIME: {
      const c = civil(r);
      const offset = i32(r);
      text(r); // The zone: a JavaScript Date keeps only the instant.
      const date = new Date(0);
      date.setUTCFullYear(c.year, c.month - 1, c.day);
      date.setUTCHours(c.hour, c.minute, c.second, Math.floor(c.nanosecond / 1_000_000));
      return new Date(date.getTime() - offset * 1000);
    }
    case TIME_ZONE:
      return new TimeZone(text(r));
    case PERIOD: {
      const years = i32(r);
      const months = i32(r);
      return new Period(years, months, i32(r));
    }
    case DURATION: {
      const seconds = i64(r);
      return new Duration(seconds, i32(r));
    }
    default:
      throw new RangeError(`unknown native value tag at byte ${r.at - 1}`);
  }
}

module.exports = {
  Decimal,
  LocalDate,
  LocalTime,
  OffsetTime,
  LocalDateTime,
  TimeZone,
  Period,
  Duration,
  encode,
  decode,
};
