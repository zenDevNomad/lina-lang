# Standard library reference

Generated from the builtin registry by `cargo run -p xtask -- stdlib-docs`; do not edit by hand. Every example is run by the test suite (`crates/lina/tests/builtin_examples.rs`).

Functions in `lina::Core` are available without an import. Other modules are imported with `import * from lina::core::Strings`, `import camelize from lina::core::Strings` or used qualified as `Strings::camelize`.

## `lina::Core`

77 functions.

### `++`

```lina
++(left: Array<S>, right: Array<T>): Array<S | T>
++(left: Object, right: Object): Object
++(left: String, right: String): String
++(left: Date, right: Time): DateTime
++(left: Date, right: LocalTime): LocalDateTime
++(left: Date, right: TimeZone): DateTime
++(left: LocalDateTime, right: TimeZone): DateTime
++(left: LocalTime, right: Date): LocalDateTime
++(left: LocalTime, right: TimeZone): Time
++(left: Time, right: Date): DateTime
++(left: TimeZone, right: LocalDateTime): DateTime
++(left: TimeZone, right: Date): DateTime
++(left: TimeZone, right: LocalTime): Time
++(left: Date | DateTime | LocalDateTime | Time | LocalTime | TimeZone, right: Date | DateTime | LocalDateTime | Time | LocalTime | TimeZone): DateTime | LocalDateTime | Time
```

Concatenates arrays, objects or strings.

Example: `[19.99, 5.5] ++ [12]` gives `[19.99, 5.5, 12]`.

Null first argument: fails. Effects: none. Streams: no.

### `--`

```lina
--(left: Array, right: Array): Array
--(left: Object, right: Object | Array<String | Key> | String | Key): Object
--(left: Null, right: Any): Null
```

Removes items or entries. From an array, the items equal to an item of the right one, as `==` compares; from an object, the members named by a String, a Key or an array of them (any other item fails), or the members equal to those of another object.

Example: `{sku: "A1", qty: 2, note: "gift"} -- ["note"]` gives `{sku: "A1", qty: 2}`.

Null first argument: propagates. Effects: none. Streams: no.

### `<<`

```lina
<<(items: Array<T>, item: E): Array<T | E>
```

Appends an item to an array.

Example: `["A1", "B2"] << "C3"` gives `["A1", "B2", "C3"]`.

Null first argument: fails. Effects: none. Streams: no.

### `>>`

```lina
>>(dateTime: DateTime | LocalDateTime, zone: TimeZone | String): DateTime
>>(item: T, array: Array<T>): Array<T>
```

Shifts a date-time to another zone, keeping the instant; or prepends an item to an array.

Example: `|2024-03-15T09:30:00Z| >> "Asia/Tokyo"` gives `|2024-03-15T18:30:00+09:00|`.

Null first argument: accepts. Effects: none. Streams: no.

### `abs`

```lina
abs(number: Number): Number
```

The absolute value.

Example: `abs(-42.5)` gives `42.5`.

Null first argument: fails. Effects: none. Streams: no.

### `avg`

```lina
avg(values: Array<Number>): Number
```

The average of the numbers: `0` plus each number in turn, divided by the count with `/`, so the result has the scale `/` gives.

Example: `avg([10, 20, 45])` gives `25`.

Null first argument: fails. Effects: none. Streams: as the end of a pipeline.

### `ceil`

```lina
ceil(number: Number): Number
```

Rounds up to an integer.

Example: `ceil(19.01)` gives `20`.

Null first argument: fails. Effects: none. Streams: no.

### `contains`

```lina
contains(text: String, toFind: String | Regex): Boolean
contains(items: Array, item: Any): Boolean
contains(text: Null, toFind: Any): false
```

True when the text contains the string or a regex match, or the array contains an item equal to the value by `==`.

Example: `"ORD-2024-0042" contains "2024"` gives `true`.

Null first argument: accepts. Effects: none. Streams: as the end of a pipeline.

### `daysBetween`

```lina
daysBetween(from: Date, to: Date): Number
```

Calendar days from one date to another.

Example: `daysBetween(|2024-03-01|, |2024-03-15|)` gives `14`.

Null first argument: fails. Effects: none. Streams: no.

### `distinctBy`

```lina
distinctBy(items: Array<T>, criteria: (item: T, index: Number) -> Any): Array<T>
distinctBy(object: { (K)?: V }, criteria: (value: V, key: K) -> Any): { (K)?: V }
distinctBy(value: Null, criteria: (item: Nothing, index: Nothing) -> Any): Null
```

Removes items whose criteria result repeats, compared with `==`.

Example: `[{id: 1}, {id: 2}, {id: 1}] distinctBy $.id` gives `[{id: 1}, {id: 2}]`.

Null first argument: propagates. Effects: none. Streams: no.

### `endsWith`

```lina
endsWith(text: String, suffix: String): Boolean
endsWith(text: Null, suffix: Any): false
```

True when the text ends with the suffix.

Example: `endsWith("invoice.pdf", ".pdf")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `entriesOf`

```lina
entriesOf(object: Object): Array<{ key: Key, value: Any, attributes: Object }>
entriesOf(object: Null): Null
```

The entries of an object, with their keys and attributes.

Example: `entriesOf({sku: "A1", qty: 2})` gives `[{key: "sku", value: "A1", attributes: {}}, {key: "qty", value: 2, attributes: {}}]`.

Null first argument: propagates. Effects: none. Streams: no.

### `filter`

```lina
filter(items: Array<T>, criteria: (item: T, index: Number) -> Boolean): Array<T>
filter(text: String, criteria: (character: String, index: Number) -> Boolean): String
filter(value: Null, criteria: (item: Nothing, index: Nothing) -> Any): Null
```

Keeps the items for which the criteria returns true.

Example: `[5, 12, 30, 8] filter ($ > 10)` gives `[12, 30]`.

Null first argument: propagates. Effects: none. Streams: as a stage (`filter`).

### `filterObject`

```lina
filterObject(object: { (K)?: V }, criteria: (value: V, key: K, index: Number) -> Boolean): { (K)?: V }
filterObject(value: Null, criteria: (value: Nothing, key: Nothing, index: Nothing) -> Any): Null
```

Keeps the entries for which the criteria returns true.

Example: `{net: 100, tax: 0, fee: 3} filterObject ($ > 0)` gives `{net: 100, fee: 3}`.

Null first argument: propagates. Effects: none. Streams: no.

### `find`

```lina
find(text: String, matcher: String | Regex): Array<Number | Array<Number>>
find(items: Array, item: Any): Array<Number>
find(value: Null, item: Any): Array<Nothing>
```

Indexes of every occurrence.

Example: `"banana bread" find "an"` gives `[1, 3]`.

Null first argument: accepts. Effects: none. Streams: as the end of a pipeline.

### `flatMap`

```lina
flatMap(items: Array<T>, mapper: (item: T, index: Number) -> Array<R>): Array<R>
flatMap(value: Null, mapper: (item: Nothing, index: Nothing) -> Any): Null
```

Maps every item to an array and concatenates the results.

Example: `[[1, 2], [3]] flatMap (batch) -> batch map ($ * 10)` gives `[10, 20, 30]`.

Null first argument: propagates. Effects: none. Streams: as a stage (`flatMap`).

### `flatten`

```lina
flatten(items: Array<Array<T> | Q>): Array<T | Q>
flatten(items: Null): Null
```

Removes one level of nesting.

Example: `flatten([["A1", "B2"], ["C3"], []])` gives `["A1", "B2", "C3"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `floor`

```lina
floor(number: Number): Number
```

Rounds down to an integer.

Example: `floor(19.99)` gives `19`.

Null first argument: fails. Effects: none. Streams: no.

### `groupBy`

```lina
groupBy(items: Array<T>, criteria: (item: T, index: Number) -> Key): { (Key)?: Array<T> }
groupBy(text: String, criteria: (character: String, index: Number) -> Key): { (Key)?: String }
groupBy(object: { (K)?: V }, criteria: (value: V, key: K) -> Key): { (Key)?: { (K)?: V } }
groupBy(value: Null, criteria: (item: Nothing, index: Nothing) -> Any): Null
```

Groups items by the criteria's result.

Example: `["apple", "avocado", "banana"] groupBy $[0]` gives `{a: ["apple", "avocado"], b: ["banana"]}`.

Null first argument: propagates. Effects: none. Streams: no.

### `indexOf`

```lina
indexOf(text: String, toFind: String): Number
indexOf(items: Array, item: Any): Number
indexOf(value: Null, toFind: Any): -1
```

The first index of a substring, or of an item equal to the value by `==`, or -1.

Example: `indexOf(["A1", "B2", "C3"], "B2")` gives `1`.

Null first argument: accepts. Effects: none. Streams: no.

### `isBlank`

```lina
isBlank(text: String | Null): Boolean
```

True for null and for text that is empty or only whitespace, the characters `Strings::isWhitespace` accepts.

Example: `isBlank("   ")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isDecimal`

```lina
isDecimal(number: Number): Boolean
```

True when the number has a fractional part.

Example: `isDecimal(19.99)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isEmpty`

```lina
isEmpty(value: Any): Boolean
```

True for an empty array, object or string, and for null.

Example: `isEmpty([])` gives `true`.

Null first argument: accepts. Effects: none. Streams: as the end of a pipeline.

### `isEven`

```lina
isEven(number: Number): Boolean
```

True for even integers.

Example: `isEven(42)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isInteger`

```lina
isInteger(number: Number): Boolean
```

True when the number has no fractional part.

Example: `isInteger(42.0)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isLeapYear`

```lina
isLeapYear(date: Date | DateTime | LocalDateTime): Boolean
```

True when the date's year is a leap year.

Example: `isLeapYear(|2024-03-15|)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isOdd`

```lina
isOdd(number: Number): Boolean
```

True for numbers that are not even.

Example: `isOdd(7)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `joinBy`

```lina
joinBy(items: Array<Text>, separator: String): String
joinBy(items: Null, separator: Any): Null
```

Joins items with a separator.

Example: `["red", "green", "blue"] joinBy ", "` gives `"red, green, blue"`.

Null first argument: propagates. Effects: none. Streams: as the end of a pipeline.

### `keysOf`

```lina
keysOf(object: { (K)?: V }): Array<Key>
keysOf(object: Null): Null
```

The keys of an object.

Example: `keysOf({sku: "A1", qty: 2})` gives `["sku", "qty"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `lastIndexOf`

```lina
lastIndexOf(text: String, toFind: String): Number
lastIndexOf(items: Array, item: Any): Number
lastIndexOf(value: Null, toFind: Any): -1
```

The last index of a substring or item, or -1; the empty text is found at the end.

Example: `lastIndexOf("a/b/c.txt", "/")` gives `3`.

Null first argument: accepts. Effects: none. Streams: no.

### `log`

```lina
log(value: T): T
log(prefix: String, value: T): T
```

Logs a value and returns it.

Example: `log("order total", 42.5)`.

Null first argument: accepts. Effects: log. Streams: no.

### `logDebug`

```lina
logDebug(value: T): T
logDebug(prefix: String, value: T): T
```

Logs a value at the debug level and returns it.

Example: `logDebug("cart size", 3)`.

Null first argument: accepts. Effects: log. Streams: no.

### `logError`

```lina
logError(value: T): T
logError(prefix: String, value: T): T
```

Logs a value at the error level and returns it.

Example: `logError("failed order", "ORD-17")`.

Null first argument: accepts. Effects: log. Streams: no.

### `logInfo`

```lina
logInfo(value: T): T
logInfo(prefix: String, value: T): T
```

Logs a value at the info level and returns it.

Example: `logInfo("shipped", "ORD-18")`.

Null first argument: accepts. Effects: log. Streams: no.

### `logWarn`

```lina
logWarn(value: T): T
logWarn(prefix: String, value: T): T
```

Logs a value at the warning level and returns it.

Example: `logWarn("low stock", 2)`.

Null first argument: accepts. Effects: log. Streams: no.

### `logWith`

```lina
logWith(level: "Debug" | "Info" | "Warn" | "Error", prefix: String, value: T): T
```

Logs a value at the given level and returns it.

Example: `logWith("Info", "order", 1042)`.

Null first argument: fails. Effects: log. Streams: no.

### `lower`

```lina
lower(text: String): String
lower(text: Null): Null
```

Lowercase text.

Example: `lower("Hello LINA")` gives `"hello lina"`.

Null first argument: propagates. Effects: none. Streams: no.

### `map`

```lina
map(items: Array<T>, mapper: (item: T, index: Number) -> R): Array<R>
map(value: Null, mapper: (item: Nothing, index: Nothing) -> Any): Null
```

Transforms every item of an array.

Example: `[1, 2, 3] map (n, i) -> n * 10 + i` gives `[10, 21, 32]`.

Null first argument: propagates. Effects: none. Streams: as a stage (`map`).

### `mapObject`

```lina
mapObject(object: { (K)?: V }, mapper: (value: V, key: K, index: Number) -> Object): Object
mapObject(value: Null, mapper: (value: Nothing, key: Nothing, index: Nothing) -> Any): Null
```

Maps every entry of an object to an object and merges the results. The function must give an Object: `null` or an array fails.

Example: `{net: 10, tax: 2} mapObject (v, k) -> {(upper(k)): v}` gives `{NET: 10, TAX: 2}`.

Null first argument: propagates. Effects: none. Streams: no.

### `match`

```lina
match(text: String, matcher: Regex): Array<String>
match(text: Null, matcher: Any): Null
```

The whole match and its groups when the regex matches the whole text, else an empty array.

Example: `"ORD-1042" match /ORD-(\d+)/` gives `["ORD-1042", "1042"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `matches`

```lina
matches(text: String, matcher: Regex): Boolean
matches(text: Null, matcher: Any): false
```

True when the regex matches the whole text.

Example: `"A7-2024" matches /[A-Z]\d-\d{4}/` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `max`

```lina
max(values: Array<T <: Comparable>): T | Null
```

The largest item, compared as `<` does. Every item must have an order, also a single one: `max([null])` fails.

Example: `max([19.99, 5.5, 42])` gives `42`.

Null first argument: fails. Effects: none. Streams: no.

### `maxBy`

```lina
maxBy(items: Array<T>, criteria: (item: T, index: Number) -> Comparable): T | Null
```

The item with the largest criteria result, compared as `<` does; the criteria gets the item and its index, as `orderBy`'s does. Every criteria result must have an order, also that of a single item.

Example: `[{sku: "A1", qty: 2}, {sku: "B2", qty: 9}] maxBy $.qty` gives `{sku: "B2", qty: 9}`.

Null first argument: fails. Effects: none. Streams: as the end of a pipeline.

### `min`

```lina
min(values: Array<T <: Comparable>): T | Null
```

The smallest item, compared as `<` does. Every item must have an order, also a single one: `min([null])` fails.

Example: `min([19.99, 5.5, 42])` gives `5.5`.

Null first argument: fails. Effects: none. Streams: no.

### `minBy`

```lina
minBy(items: Array<T>, criteria: (item: T, index: Number) -> Comparable): T | Null
```

The item with the smallest criteria result, compared as `<` does; the criteria gets the item and its index, as `orderBy`'s does. Every criteria result must have an order, also that of a single item.

Example: `[{sku: "A1", qty: 2}, {sku: "B2", qty: 9}] minBy $.qty` gives `{sku: "A1", qty: 2}`.

Null first argument: fails. Effects: none. Streams: as the end of a pipeline.

### `mod`

```lina
mod(dividend: Number, divisor: Number): Number
```

The remainder, with the sign of the dividend.

Example: `-17 mod 5` gives `-2`.

Null first argument: fails. Effects: none. Streams: no.

### `namesOf`

```lina
namesOf(object: Object): Array<String>
namesOf(object: Null): Null
```

The key names of an object, without namespaces.

Example: `namesOf({sku: "A1", qty: 2})` gives `["sku", "qty"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `now`

```lina
now(): DateTime
```

The time the run started.

Example: `now() > |2024-01-01T00:00:00Z|`.

Null first argument: none. Effects: clock. Streams: no.

### `onNull`

```lina
onNull(value: T | Null, callback: () -> R): T | R
```

The callback's result when the value is null, else the value. The callback must be a function without parameters, also for a value that is not null: `onNull("a", 2)` and `onNull("a", (x) -> x)` fail with `TypeMismatch`. A constant after infix `onNull` is a compile error (`LC024`): write `x onNull () -> "n/a"`, or `x default "n/a"`.

Example: `onNull(null, () -> "n/a")` gives `"n/a"`.

Null first argument: accepts. Effects: none. Streams: no.

### `orderBy`

```lina
orderBy(items: Array<T>, criteria: (item: T, index: Number) -> Comparable): Array<T>
orderBy(object: { (K)?: V }, criteria: (value: V, key: K) -> Comparable): { (K)?: V }
orderBy(value: Null, criteria: (item: Nothing, index: Nothing) -> Any): Null
```

Sorts items by the criteria's result, in a stable order, comparing as `<` does. Every criteria result must have an order, also that of a single item: `[null] orderBy $` fails.

Example: `[{n: "Cy", age: 41}, {n: "Al", age: 29}] orderBy $.age` gives `[{n: "Al", age: 29}, {n: "Cy", age: 41}]`.

Null first argument: propagates. Effects: none. Streams: no.

### `pluck`

```lina
pluck(object: { (K)?: V }, mapper: (value: V, key: K, index: Number) -> R): Array<R>
pluck(value: Null, mapper: (value: Nothing, key: Nothing, index: Nothing) -> Any): Null
```

Maps every entry of an object to an array item.

Example: `{net: 10, tax: 2} pluck (v, k) -> "$(k)=$(v)"` gives `["net=10", "tax=2"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `pow`

```lina
pow(base: Number, power: Number): Number
```

Raises a number to a power: exactly for a non-negative integer power, in binary floating point for a fractional one (which may be negative); a negative integer power fails.

Example: `pow(2, 10)` gives `1024`.

Null first argument: fails. Effects: none. Streams: no.

### `random`

```lina
random(): Number
```

A pseudo-random number between 0 and 1.

Example: `random() < 1`.

Null first argument: none. Effects: random. Streams: no.

### `randomInt`

```lina
randomInt(upperBound: Number): Number
```

A pseudo-random integer from 0 below the bound, a whole number of at least 1; every integer below it is equally likely, whatever its size.

Example: `randomInt(6) < 6`.

Null first argument: fails. Effects: random. Streams: no.

### `read`

```lina
read(content: String | Binary, mime: String = "application/lina", properties: Object | Null = {}): Any
```

Parses text or binary content in a data format. Null properties stand for `{}`.

Example: `read("[19.99, 5.5]", "application/json")` gives `[19.99, 5.5]`.

Null first argument: fails. Effects: host. Streams: no.

### `readUrl`

```lina
readUrl(url: String, mime: String = "application/lina", properties: Object | Null = {}): Any
```

Reads and parses a resource the host allows. Null properties stand for `{}`.

Example: `readUrl("classpath://prices.json", "application/json")`.

Null first argument: fails. Effects: host. Streams: no.

### `reduce`

```lina
reduce(items: Array<T>, reducer: (item: T, accumulator: A) -> A): A
reduce(text: String, reducer: (item: String, accumulator: A) -> A): A
reduce(value: Null, reducer: (item: Nothing, accumulator: Nothing) -> Any): Null
```

Combines the items into one value.

Example: `[19.99, 5.01, 10] reduce (price, total = 0) -> total + price` gives `35`.

Null first argument: propagates. Effects: none. Streams: as the end of a pipeline.

### `replace`

```lina
replace(text: String, matcher: String | Regex): (replacement: String | ((Array<String>, Number) -> String)) -> String
replace(text: Null, matcher: Any): (replacement: String | ((Array<String>, Number) -> String)) -> Null
```

Used as `text replace matcher with replacement`; the replacement is text or a function of the match and its index.

Example: `"ORD-2024-0042" replace /\d+$/ with "0043"` gives `"ORD-2024-0043"`.

Null first argument: accepts. Effects: none. Streams: no.

### `round`

```lina
round(number: Number): Number
```

Rounds to the nearest integer; halves round away from zero.

Example: `round(2.5)` gives `3`.

Null first argument: fails. Effects: none. Streams: no.

### `scan`

```lina
scan(text: String, matcher: Regex): Array<Array<String>>
scan(text: Null, matcher: Any): Null
```

Every match, each with its groups.

Example: `"A1 B22 C3" scan /([A-Z])(\d+)/` gives `[["A1", "A", "1"], ["B22", "B", "22"], ["C3", "C", "3"]]`.

Null first argument: propagates. Effects: none. Streams: no.

### `sizeOf`

```lina
sizeOf(value: Array | Object | String | Binary): Number
sizeOf(value: Null): Null
```

The number of items, entries or characters.

Example: `sizeOf("Lina")` gives `4`.

Null first argument: propagates. Effects: none. Streams: as the end of a pipeline.

### `splitBy`

```lina
splitBy(text: String, separator: String | Regex): Array<String>
splitBy(text: Null, separator: Any): Null
```

Splits text at each separator; trailing empty parts are dropped.

Example: `"sku,qty,price" splitBy ","` gives `["sku", "qty", "price"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `sqrt`

```lina
sqrt(number: Number): Number
```

The square root, computed in binary floating point; a value outside the range of a double fails with numeric overflow.

Example: `sqrt(144)` gives `12`.

Null first argument: fails. Effects: none. Streams: no.

### `startsWith`

```lina
startsWith(text: String, prefix: String): Boolean
startsWith(text: Null, prefix: Any): false
```

True when the text starts with the prefix.

Example: `startsWith("ORD-1042", "ORD-")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `sum`

```lina
sum(values: Array<Number>): Number
```

The sum of the numbers, added left to right from the first; a sum has no source text, even of one number.

Example: `sum([19.99, 5.01, 10])` gives `35`.

Null first argument: fails. Effects: none. Streams: as the end of a pipeline.

### `then`

```lina
then(value: T, callback: (value: T) -> R): R
then(value: Null, callback: (value: Nothing) -> Any): Null
```

Calls the callback with the value; a null value gives null without calling it. The callback must take one argument, also for a null value: `then(null, null)` fails with `TypeMismatch`.

Example: `[19.99, 5.01] then (prices) -> sum(prices)` gives `25`.

Null first argument: propagates. Effects: none. Streams: no.

### `to`

```lina
to(from: Number, to: Number): Range
```

The numbers from `from` to `to` in steps of 1, inclusive, counting down when `to` is smaller; a fractional start keeps its fraction (`to(1.5, 3)` is `[1.5, 2.5]`).

Example: `to(1, 5)` gives `1 to 5`.

Null first argument: fails. Effects: none. Streams: no.

### `trim`

```lina
trim(text: String): String
trim(text: Null): Null
```

Removes leading and trailing whitespace: the characters `Strings::isWhitespace` accepts.

Example: `trim("  Ana Berg  ")` gives `"Ana Berg"`.

Null first argument: propagates. Effects: none. Streams: no.

### `typeOf`

```lina
typeOf(value: Any): Type
```

The type of a value.

Example: `typeOf(|2024-03-15|)` gives `Date`.

Null first argument: accepts. Effects: none. Streams: no.

### `unzip`

```lina
unzip(items: Array<Array<T>>): Array<Array<T>>
```

Splits pairs back into arrays, as many as the shortest item has. An item that is not an array fails.

Example: `unzip([["A1", 2], ["B2", 5]])` gives `[["A1", "B2"], [2, 5]]`.

Null first argument: fails. Effects: none. Streams: no.

### `upper`

```lina
upper(text: String): String
upper(text: Null): Null
```

Uppercase text.

Example: `upper("order shipped")` gives `"ORDER SHIPPED"`.

Null first argument: propagates. Effects: none. Streams: no.

### `uuid`

```lina
uuid(): String
```

A random version-4 UUID: 122 random bits. Without a seed from the host, earlier values of the run do not give away the next one.

Example: `sizeOf(uuid())`.

Null first argument: none. Effects: random. Streams: no.

### `valuesOf`

```lina
valuesOf(object: { (K)?: V }): Array
valuesOf(object: Null): Null
```

The values of an object.

Example: `valuesOf({sku: "A1", qty: 2})` gives `["A1", 2]`.

Null first argument: propagates. Effects: none. Streams: no.

### `with`

```lina
with(toBeReplaced: (replacement: T) -> R, replacer: T): R
```

Completes `replace` or `Values::update`: calls the function they return with the replacement, which takes what that function declares. `replace` takes text or a function of the match and its index, and fails with `TypeMismatch` for any other replacement, also for a null text; `update` takes any value.

Example: `"sku-a1" replace /[a-z]+/ with (m) -> upper(m[0])` gives `"SKU-A1"`.

Null first argument: fails. Effects: none. Streams: no.

### `write`

```lina
write(value: Any, mime: String = "application/lina", properties: Object | Null = {}): String | Binary
```

Writes a value in a data format. Null properties stand for `{}`.

Example: `write({sku: "A1", qty: 2}, "application/json", {indent: false})` gives `"{\"sku\":\"A1\",\"qty\":2}" as String {mimeType: "application/json"}`.

Null first argument: accepts. Effects: host. Streams: no.

### `xsiType`

```lina
xsiType(name: String, namespace: Namespace): Object
```

The `xsi:type` attribute naming a type in a namespace, for the XML writer.

Example: `do {
  ns inv http://shop.example/invoice
  ---
  xsiType("Invoice", inv)
}` gives `%lina 0.1
ns inv http://shop.example/invoice
---
do { ns xsi http://www.w3.org/2001/XMLSchema-instance --- {xsi#"type": "inv:Invoice" as String {nsPrefix: "inv", nsUri: "http://shop.example/invoice"}}}`.

Null first argument: fails. Effects: none. Streams: no.

### `zip`

```lina
zip(left: Array<T>, right: Array<R>): Array<Array<T | R>>
```

Pairs items by position, stopping at the shorter array.

Example: `zip(["A1", "B2", "C3"], [2, 5])` gives `[["A1", 2], ["B2", 5]]`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::Crypto`

5 functions.

### `HMACBinary`

```lina
HMACBinary(secret: Binary, content: Binary, algorithm: String = "HmacSHA1"): Binary
```

The HMAC of the content.

Example: `Crypto::HMACBinary("s3cret" as Binary, "order-42" as Binary, "HmacSHA256")` gives `"fYfhew/bbuq0gR32htCcTus6ebYIwaJx3k1HmLKLEG8=" as Binary {base: "64"}`.

Null first argument: fails. Effects: none. Streams: no.

### `HMACWith`

```lina
HMACWith(secret: Binary, content: Binary, algorithm: String = "HmacSHA1"): String
```

The HMAC of the content as lower-case hexadecimal text.

Example: `Crypto::HMACWith("s3cret" as Binary, "order-42" as Binary)` gives `"679f1f81a4ded67d1f643efdb42eccfcbb8645e3"`.

Null first argument: fails. Effects: none. Streams: no.

### `MD5`

```lina
MD5(content: Binary): String
```

The MD5 digest as lower-case hexadecimal text.

Example: `Crypto::MD5("order-1042" as Binary)` gives `"6c59b9f593912b12a43c39bbaadbb2ed"`.

Null first argument: fails. Effects: none. Streams: no.

### `SHA1`

```lina
SHA1(content: Binary): String
```

The SHA-1 digest as lower-case hexadecimal text.

Example: `Crypto::SHA1("order-1042" as Binary)` gives `"b183f8908ff16b3fbfd5d3c367d43d280071d6b8"`.

Null first argument: fails. Effects: none. Streams: no.

### `hashWith`

```lina
hashWith(content: Binary, algorithm: String = "SHA-1"): Binary
```

The digest of the bytes with a named algorithm (`MD5`, `SHA-256`, `SHA3-512`, …).

Example: `Crypto::hashWith("invoice-7" as Binary, "SHA-256")` gives `"Yb8DbtjGpqon873rhQrRbP3lesee5pQzVmAeu1zS6ok=" as Binary {base: "64"}`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::Prelude`

62 functions.

### `addBusinessDays`

```lina
addBusinessDays(value: Date | DateTime | LocalDateTime, days: Number): Date | DateTime | LocalDateTime
addBusinessDays(value: Null, days: Number): Null
```

Advances (or moves back when `days` is negative) by `days` Monday–Friday business days, skipping weekends.

Example: `addBusinessDays(|2026-06-05|, 1)` gives `|2026-06-08|`.

Null first argument: propagates. Effects: none. Streams: no.

### `addDays`

```lina
addDays(value: Date | DateTime | LocalDateTime, amount: Number): Date | DateTime | LocalDateTime
addDays(value: Null, amount: Any): Null
```

The date or date-time `amount` calendar days later (earlier when negative).

Example: `addDays(("2024-03-15" as Date), 20)` gives `|2024-04-04|`.

Null first argument: propagates. Effects: none. Streams: no.

### `addHours`

```lina
addHours(value: DateTime | LocalDateTime | Time | LocalTime, amount: Number): DateTime | LocalDateTime | Time | LocalTime
addHours(value: Null, amount: Any): Null
```

The date-time or time `amount` hours later (earlier when negative).

Example: `addHours(("2024-03-15T21:30:00" as LocalDateTime), 5)` gives `|2024-03-16T02:30:00|`.

Null first argument: propagates. Effects: none. Streams: no.

### `addMinutes`

```lina
addMinutes(value: DateTime | LocalDateTime | Time | LocalTime, amount: Number): DateTime | LocalDateTime | Time | LocalTime
addMinutes(value: Null, amount: Any): Null
```

The date-time or time `amount` minutes later (earlier when negative).

Example: `addMinutes(("09:30:00" as LocalTime), 45)` gives `|10:15:00|`.

Null first argument: propagates. Effects: none. Streams: no.

### `addSeconds`

```lina
addSeconds(value: DateTime | LocalDateTime | Time | LocalTime, amount: Number): DateTime | LocalDateTime | Time | LocalTime
addSeconds(value: Null, amount: Any): Null
```

The date-time or time `amount` seconds later (earlier when negative).

Example: `addSeconds(("2024-03-15T23:59:30" as LocalDateTime), 45)` gives `|2024-03-16T00:00:15|`.

Null first argument: propagates. Effects: none. Streams: no.

### `atEndOfDay`

```lina
atEndOfDay(value: DateTime | LocalDateTime): DateTime | LocalDateTime
```

The same date at 23:59:59.

Example: `atEndOfDay(("2024-03-15T09:30:00" as LocalDateTime))` gives `|2024-03-15T23:59:59|`.

Null first argument: fails. Effects: none. Streams: no.

### `atEndOfHour`

```lina
atEndOfHour(value: DateTime | LocalDateTime | Time | LocalTime): DateTime | LocalDateTime | Time | LocalTime
```

The same hour at 59 minutes and 59 seconds.

Example: `atEndOfHour(("09:30:00" as LocalTime))` gives `|09:59:59|`.

Null first argument: fails. Effects: none. Streams: no.

### `atEndOfMonth`

```lina
atEndOfMonth(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime
```

The last day of the month; date-times at 23:59:59.

Example: `atEndOfMonth(("2024-02-10" as Date))` gives `|2024-02-29|`.

Null first argument: fails. Effects: none. Streams: no.

### `atEndOfWeek`

```lina
atEndOfWeek(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime
```

The Saturday on or after the date, ending the week that `atBeginningOfWeek` starts; date-times at 23:59:59.

Example: `atEndOfWeek(("2024-03-13" as Date))` gives `|2024-03-16|`.

Null first argument: fails. Effects: none. Streams: no.

### `atEndOfYear`

```lina
atEndOfYear(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime
```

December 31st of the year; date-times at 23:59:59.

Example: `atEndOfYear(("2024-03-15" as Date))` gives `|2024-12-31|`.

Null first argument: fails. Effects: none. Streams: no.

### `avgBy`

```lina
avgBy(items: Array<T>, selector: (item: T) -> Number): Number | Null
avgBy(items: Null, selector: Any): Null
```

The arithmetic mean of `selector(item)` over `items`, or `null` for an empty array or `null`.

Example: `avgBy([{price: 10}, {price: 20}, {price: 30}], (item) -> item.price)` gives `20`.

Null first argument: propagates. Effects: none. Streams: no.

### `base64Decode`

```lina
base64Decode(base64: String): String
base64Decode(base64: Null): Null
```

The UTF-8 text whose base64 form is `base64`, skipping whitespace. Invalid base64 fails with `InvalidEncoding` (`LR002`), bytes that are not UTF-8 with `CoercionFailed` (`LR002`).

Example: `base64Decode("TGluYQ==")` gives `"Lina"`.

Null first argument: propagates. Effects: none. Streams: no.

### `base64Encode`

```lina
base64Encode(text: String): String
base64Encode(text: Null): Null
```

The base64 text of the UTF-8 bytes of `text`.

Example: `base64Encode("Lina")` gives `"TGluYQ=="`.

Null first argument: propagates. Effects: none. Streams: no.

### `businessDaysBetween`

```lina
businessDaysBetween(start: Date | DateTime | LocalDateTime, end: Date | DateTime | LocalDateTime): Number
businessDaysBetween(start: Null, end: Any): Null
```

The signed count of Monday–Friday business days between `start` (exclusive) and `end` (inclusive).

Example: `businessDaysBetween(|2026-06-05|, |2026-06-09|)` gives `2`.

Null first argument: propagates. Effects: none. Streams: no.

### `compact`

```lina
compact(items: Array<T>): Array<T>
compact(items: Null): Null
```

Removes `null` items from an array while keeping order.

Example: `compact([1, null, 2, null, 3])` gives `[1, 2, 3]`.

Null first argument: propagates. Effects: none. Streams: no.

### `dayOfWeek`

```lina
dayOfWeek(value: Date | DateTime | LocalDateTime): Number
```

The ISO day of the week: 1 for Monday to 7 for Sunday.

Example: `dayOfWeek(("2024-03-15" as Date))` gives `5`.

Null first argument: fails. Effects: none. Streams: no.

### `dayOfYear`

```lina
dayOfYear(value: Date | DateTime | LocalDateTime): Number
```

The day of the year, from 1.

Example: `dayOfYear(("2024-03-15" as Date))` gives `75`.

Null first argument: fails. Effects: none. Streams: no.

### `daysInMonth`

```lina
daysInMonth(value: Date | DateTime | LocalDateTime): Number
```

The number of days in the month of the date.

Example: `daysInMonth(("2024-02-10" as Date))` gives `29`.

Null first argument: fails. Effects: none. Streams: no.

### `deepMerge`

```lina
deepMerge(base: Object, override: Object): Object
deepMerge(base: Null, override: Object): Object
deepMerge(base: Object, override: Null): Object
deepMerge(base: Null, override: Null): Null
```

Merges `override` into `base` recursively. Entries match by local name, namespace URI and occurrence. Unmatched entries of `base` come first, then the entries of `override`. Two objects merge recursively. For other values `override` wins. A `null` side counts as empty.

Example: `deepMerge({ship: {city: "Graz", zip: "8010"}}, {ship: {zip: "8020"}})` gives `{ship: {city: "Graz", zip: "8020"}}`.

Null first argument: accepts. Effects: none. Streams: no.

### `difference`

```lina
difference(left: Array<T>, right: Array<T>): Array<T>
difference(left: Null, right: Any): Null
```

Distinct items in `left` that do not appear in `right` (by `==`), in `left`'s order.

Example: `difference([1, 2, 3, 2], [2, 4])` gives `[1, 3]`.

Null first argument: propagates. Effects: none. Streams: no.

### `distinct`

```lina
distinct(items: Array<T>): Array<T>
distinct(items: Null): Null
```

The items without repeats, by `==`, in order of first appearance.

Example: `distinct(["A1", "B2", "A1", "C3", "B2"])` gives `["A1", "B2", "C3"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `divideBy`

```lina
divideBy(items: Array<T>, amount: Number): Array<Array<T>>
divideBy(items: Object, amount: Number): Array<Object>
divideBy(items: Null, amount: Any): Null
```

`lina::core::Objects::divideBy` for an object, `lina::core::Arrays::divideBy` otherwise.

Example: `divideBy(["A1", "B2", "C3"], 2)` gives `[["A1", "B2"], ["C3"]]`.

Null first argument: propagates. Effects: none. Streams: no.

### `ensureArray`

```lina
ensureArray(value: Any): Array
```

Returns `[]` for `null`, `value` unchanged when it is already an `Array`, and `[value]` for any other value.

Example: `ensureArray({sku: "A1"})` gives `[{sku: "A1"}]`.

Null first argument: accepts. Effects: none. Streams: no.

### `flattenDeep`

```lina
flattenDeep(items: Array): Array
flattenDeep(items: Null): Null
```

Recursively flattens nested arrays of any depth into one flat array.

Example: `flattenDeep([1, [2, [3, [4]]], 5])` gives `[1, 2, 3, 4, 5]`.

Null first argument: propagates. Effects: none. Streams: no.

### `flattenObject`

```lina
flattenObject(object: Object, separator: String = "."): Object
flattenObject(object: Null, separator: String = "."): Null
```

Flattens nested objects into a single-level object whose keys are joined by `separator` (default `"."`).

Example: `flattenObject({user: {name: "Ada", addr: {city: "Graz"}}, active: true})` gives `{"user.name": "Ada", "user.addr.city": "Graz", active: true}`.

Null first argument: propagates. Effects: none. Streams: no.

### `formatDate`

```lina
formatDate(value: Date | DateTime | LocalDateTime, pattern: String): String
formatDate(value: Null, pattern: String): Null
```

The date formatted with a date pattern such as `dd.MM.yyyy`, as `value as String {format: pattern}` does. `XXX` writes a zero offset as `Z`; `ww` and `YYYY` count weeks from Sunday, week 1 holding 1 January, not ISO weeks.

Example: `formatDate(("2024-03-15" as Date), "dd.MM.yyyy")` gives `"15.03.2024"`.

Null first argument: propagates. Effects: none. Streams: no.

### `formatNumber`

```lina
formatNumber(value: Number, scale: Number, mode: String = "halfUp"): String
formatNumber(value: Null, scale: Number, mode: String = "halfUp"): Null
```

The number as plain text with exactly `scale` fraction digits, rounded with `mode` (`up`, `down`, `ceiling`, `floor`, `halfUp`, `halfDown` or `halfEven`).

Example: `formatNumber(19.5, 2)` gives `"19.50"`.

Null first argument: propagates. Effects: none. Streams: no.

### `frequencies`

```lina
frequencies(items: Array): Object
frequencies(items: Null): Null
```

Counts how many times each item occurs, returning an object keyed by item text in order of first appearance.

Example: `frequencies(["EUR", "USD", "EUR", "GBP", "EUR"])` gives `{EUR: 3, USD: 1, GBP: 1}`.

Null first argument: propagates. Effects: none. Streams: no.

### `fromEntries`

```lina
fromEntries(entries: Array<{ key: String | Key, value: Any }>): Object
fromEntries(entries: Null): Null
```

Builds an object from `{key, value}` entries, in order; repeated keys are kept, other fields are ignored, and an entry without a `value` gives `null`.

Example: `fromEntries([{key: "sku", value: "A1"}, {key: "qty", value: 2}])` gives `{sku: "A1", qty: 2}`.

Null first argument: propagates. Effects: none. Streams: no.

### `fromEpochMillis`

```lina
fromEpochMillis(millis: Number): DateTime
fromEpochMillis(millis: Null): Null
```

The UTC `DateTime` for a Unix timestamp in milliseconds.

Example: `fromEpochMillis(1767225600000)` gives `|2026-01-01T00:00:00Z|`.

Null first argument: propagates. Effects: none. Streams: no.

### `getPath`

```lina
getPath(value: Any, path: String | Array<String | Number>): Any
```

Reads a nested value along a dot-separated path string (e.g. `"user.items.0.sku"`) or an array of keys and indexes; returns `null` when any step is missing.

Example: `getPath({user: {tags: ["vip", "eu"]}}, "user.tags.1")` gives `"eu"`.

Null first argument: propagates. Effects: none. Streams: no.

### `hasPath`

```lina
hasPath(value: Any, path: String | Array<String | Number>): Boolean
```

True when every step of `path` exists in `value`, even if the leaf value itself is `null`.

Example: `hasPath({user: {note: null}}, "user.note")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `hoursBetween`

```lina
hoursBetween(from: DateTime | LocalDateTime, to: DateTime | LocalDateTime): Number
```

Whole hours from `from` to `to`, negative when `to` is earlier. A LocalDateTime counts as UTC.

Example: `hoursBetween(("2024-03-15T08:00:00" as LocalDateTime), ("2024-03-15T17:30:00" as LocalDateTime))` gives `9`.

Null first argument: fails. Effects: none. Streams: no.

### `inTimeZone`

```lina
inTimeZone(value: DateTime, zone: String | TimeZone): DateTime
inTimeZone(value: Null, zone: Any): Null
```

The same instant expressed in `zone` (an IANA zone such as `"Europe/Vienna"` or an offset such as `"+02:00"`).

Example: `inTimeZone("2026-06-01T12:00:00Z" as DateTime, "+02:00")` gives `|2026-06-01T14:00:00+02:00|`.

Null first argument: propagates. Effects: none. Streams: no.

### `indexBy`

```lina
indexBy(items: Array<T>, key: (item: T, index: Number) -> String): { _?: T }
indexBy(items: Null, key: Any): Null
```

An object of the items by `key(item, index)`, which must be text. Keys are in order of first appearance; for a repeated key the last item wins.

Example: `indexBy([{id: "A1", qty: 2}, {id: "B2", qty: 5}], (item) -> item.id)` gives `{A1: {id: "A1", qty: 2}, B2: {id: "B2", qty: 5}}`.

Null first argument: propagates. Effects: none. Streams: no.

### `intersection`

```lina
intersection(left: Array<T>, right: Array<T>): Array<T>
intersection(left: Null, right: Any): Null
```

Distinct items present in both `left` and `right` (by `==`), in `left`'s order.

Example: `intersection([1, 2, 3, 2], [2, 3, 4])` gives `[2, 3]`.

Null first argument: propagates. Effects: none. Streams: no.

### `invert`

```lina
invert(object: Object): Object
invert(object: Null): Null
```

Swaps each entry's key and scalar value (`{a: "x"}` becomes `{x: "a"}`).

Example: `invert({DE: "Germany", AT: "Austria"})` gives `{Germany: "DE", Austria: "AT"}`.

Null first argument: propagates. Effects: none. Streams: no.

### `isBusinessDay`

```lina
isBusinessDay(value: Date | DateTime | LocalDateTime): Boolean
isBusinessDay(value: Null): Null
```

True when `value` falls on Monday through Friday.

Example: `isBusinessDay(|2026-06-08|)` gives `true`.

Null first argument: propagates. Effects: none. Streams: no.

### `isWeekend`

```lina
isWeekend(value: Date | DateTime | LocalDateTime): Boolean
isWeekend(value: Null): Null
```

True when `value` falls on Saturday or Sunday.

Example: `isWeekend(|2026-06-06|)` gives `true`.

Null first argument: propagates. Effects: none. Streams: no.

### `mapKeysDeep`

```lina
mapKeysDeep(value: Any, mapper: (key: Key) -> String | Key): Any
```

Recursively transforms every object key at any depth (entering objects and arrays) with `mapper(key)`.

Example: `mapKeysDeep({user_id: 1, ship_to: {zip_code: "1010"}}, (k) -> camelize(k))` gives `{userId: 1, shipTo: {zipCode: "1010"}}`.

Null first argument: accepts. Effects: none. Streams: no.

### `mapValues`

```lina
mapValues(object: Object, mapper: (value: Any, key: Key, index: Number) -> Any): Object
mapValues(object: Null, mapper: Any): Null
```

The object with each value replaced by `mapper(value, key, index)`; keys stay as they are.

Example: `mapValues({net: 10, tax: 2}, (v) -> v * 100)` gives `{net: 1000, tax: 200}`.

Null first argument: propagates. Effects: none. Streams: no.

### `minutesBetween`

```lina
minutesBetween(from: DateTime | LocalDateTime, to: DateTime | LocalDateTime): Number
```

Whole minutes from `from` to `to`, negative when `to` is earlier. A LocalDateTime counts as UTC.

Example: `minutesBetween(("2024-03-15T08:00:00" as LocalDateTime), ("2024-03-15T09:45:00" as LocalDateTime))` gives `105`.

Null first argument: fails. Effects: none. Streams: no.

### `offsetSeconds`

```lina
offsetSeconds(value: DateTime | Time): Number
```

The UTC offset of the value in seconds.

Example: `offsetSeconds(("2024-03-15T09:30:00+01:00" as DateTime))` gives `3600`.

Null first argument: fails. Effects: none. Streams: no.

### `omit`

```lina
omit(object: Object, keys: Array<String>): Object
omit(object: Null, keys: Array<String>): Null
```

The entries whose key name is not in `keys`, in order.

Example: `omit({sku: "A1", qty: 2, internal: true}, ["internal"])` gives `{sku: "A1", qty: 2}`.

Null first argument: propagates. Effects: none. Streams: no.

### `pick`

```lina
pick(object: Object, keys: Array<String>): Object
pick(object: Null, keys: Array<String>): Null
```

The entries whose key name is in `keys`, in the object's order.

Example: `pick({sku: "A1", qty: 2, internal: true}, ["sku", "qty"])` gives `{sku: "A1", qty: 2}`.

Null first argument: propagates. Effects: none. Streams: no.

### `quarter`

```lina
quarter(value: Date | DateTime | LocalDateTime): Number
```

The quarter of the year, 1 to 4.

Example: `quarter(("2024-08-15" as Date))` gives `3`.

Null first argument: fails. Effects: none. Streams: no.

### `removeEmpty`

```lina
removeEmpty(value: Any, deep: Boolean = false): Any
```

Removes entries or items that are `null`, blank strings, empty arrays, or empty objects. When `deep` is `true`, prunes recursively from the leaves up.

Example: `removeEmpty({id: 1, name: "  ", tags: [], nested: {x: ""}}, true)` gives `{id: 1}`.

Null first argument: accepts. Effects: none. Streams: no.

### `removeNulls`

```lina
removeNulls(value: Any, deep: Boolean = false): Any
```

Removes `null` entries from an object and `null` items from an array. When `deep` is `true`, recurses into nested objects and arrays.

Example: `removeNulls({id: 1, note: null, meta: {tag: null, ok: true}}, true)` gives `{id: 1, meta: {ok: true}}`.

Null first argument: accepts. Effects: none. Streams: no.

### `renameKeys`

```lina
renameKeys(object: Object, mapping: Object): Object
renameKeys(object: Null, mapping: Object): Null
```

Renames entries of `object` whose key name appears in `mapping`, keeping entry order and untouched entries.

Example: `renameKeys({first_name: "Ada", age: 36}, {first_name: "firstName"})` gives `{firstName: "Ada", age: 36}`.

Null first argument: propagates. Effects: none. Streams: no.

### `scaleOf`

```lina
scaleOf(value: Number): Number
scaleOf(value: Null): Null
```

The number of digits after the decimal point, as written or computed: `1.2300` has scale 4, `5` scale 0.

Example: `scaleOf(19.950)` gives `3`.

Null first argument: propagates. Effects: none. Streams: no.

### `secondsBetween`

```lina
secondsBetween(from: DateTime | LocalDateTime, to: DateTime | LocalDateTime): Number
```

Whole seconds from `from` to `to`, negative when `to` is earlier. A LocalDateTime counts as UTC.

Example: `secondsBetween(("2024-03-15T09:00:00" as LocalDateTime), ("2024-03-15T09:02:30" as LocalDateTime))` gives `150`.

Null first argument: fails. Effects: none. Streams: no.

### `takeWhile`

```lina
takeWhile(items: Array<T>, condition: (item: T) -> Boolean): Array<T>
takeWhile(items: Object, condition: (value: Any, key: Key) -> Boolean): Object
takeWhile(items: Null, condition: (item: Nothing) -> Any): Null
```

`lina::core::Objects::takeWhile` for an object, `lina::core::Arrays::takeWhile` otherwise.

Example: `takeWhile([2, 4, 5, 6], (n) -> isEven(n))` gives `[2, 4]`.

Null first argument: propagates. Effects: none. Streams: no.

### `toBinary`

```lina
toBinary(number: Number): String
toBinary(text: String, encoding: String): Binary
toBinary(value: Null): Null
```

`lina::util::Coercions::toBinary` for a String, `lina::core::Numbers::toBinary` otherwise.

Example: `toBinary(10)` gives `"1010"`.

Null first argument: propagates. Effects: none. Streams: no.

### `toEpochMillis`

```lina
toEpochMillis(value: DateTime): Number
toEpochMillis(value: Null): Null
```

Milliseconds since the Unix epoch (`1970-01-01T00:00:00Z`).

Example: `toEpochMillis("2026-01-01T00:00:00Z" as DateTime)` gives `1767225600000`.

Null first argument: propagates. Effects: none. Streams: no.

### `toHex`

```lina
toHex(number: Number): String
toHex(content: Binary): String
toHex(value: Null): Null
```

`lina::core::Binaries::toHex` for a Binary, `lina::core::Numbers::toHex` otherwise.

Example: `toHex(255)` gives `"ff"`.

Null first argument: propagates. Effects: none. Streams: no.

### `toUtc`

```lina
toUtc(value: DateTime): DateTime
toUtc(value: Null): Null
```

The same instant expressed in UTC (`Z`).

Example: `toUtc("2026-06-01T14:00:00+02:00" as DateTime)` gives `|2026-06-01T12:00:00Z|`.

Null first argument: propagates. Effects: none. Streams: no.

### `union`

```lina
union(left: Array<T>, right: Array<T>): Array<T>
```

Distinct items from `left` followed by those from `right` (by `==`), in order of first appearance. A `null` side counts as empty.

Example: `union([1, 2], [2, 3, 4])` gives `[1, 2, 3, 4]`.

Null first argument: accepts. Effects: none. Streams: no.

### `urlDecode`

```lina
urlDecode(text: String): String
```

Percent-decoded text, as `lina::core::URL::decodeURIComponent` does.

Example: `urlDecode("blue%20mug%26cup")` gives `"blue mug&cup"`.

Null first argument: fails. Effects: none. Streams: no.

### `urlEncode`

```lina
urlEncode(text: String): String
```

`text` percent-encoded as a URI component, as `lina::core::URL::encodeURIComponent` does.

Example: `urlEncode("blue mug & cup")` gives `"blue%20mug%20%26%20cup"`.

Null first argument: fails. Effects: none. Streams: no.

### `withOffset`

```lina
withOffset(value: DateTime | LocalDateTime, zone: String | TimeZone): DateTime
```

The same instant seen in another zone, as `value >> zone` does.

Example: `withOffset(("2024-03-15T09:30:00Z" as DateTime), "+05:30")` gives `|2024-03-15T15:00:00+05:30|`.

Null first argument: fails. Effects: none. Streams: no.

### `withScale`

```lina
withScale(value: Number, scale: Number, mode: String = "halfUp"): Number
withScale(value: Null, scale: Number, mode: String = "halfUp"): Null
```

The number rounded to `scale` fraction digits with `mode`. Trailing zeros are not kept: `withScale(19.995, 2)` is `20`.

Example: `withScale(2.345, 2)` gives `2.35`.

Null first argument: propagates. Effects: none. Streams: no.

### `zipToObject`

```lina
zipToObject(keys: Array<String>, values: Array<T>): Object
zipToObject(keys: Null, values: Any): Null
```

Builds an object by pairing each key in `keys` with the item at the same index in `values` (stopping at the shorter array).

Example: `zipToObject(["sku", "qty"], ["A1", 3])` gives `{sku: "A1", qty: 3}`.

Null first argument: propagates. Effects: none. Streams: no.

## `lina::Runtime`

16 functions.

### `dataFormatsDescriptor`

```lina
dataFormatsDescriptor(): Array<DataFormatDescriptor>
```

The data formats the host reads and writes, with their MIME types and properties.

Example: `sizeOf(Runtime::dataFormatsDescriptor()) > 0`.

Null first argument: none. Effects: host. Streams: no.

### `eval`

```lina
eval(fileToExecute: String, fs: Object, readerInputs: Object | Null = {}, inputValues: Object | Null = {}, configuration: Object | Null = {}): TryResult
```

Evaluates another script. Functions passed through `inputValues` or returned in `result.value` keep the variables, types and inputs of the script that defined them. Requires a privilege the host grants. A null `readerInputs`, `inputValues` or `configuration` stands for `{}`. A reader input is `{value: Binary, mimeType: String, properties?: Object}`; `configuration.timeOut` bounds the script's run in whole milliseconds. Other fields fail.

Example: `Runtime::eval("main.lina", {"main.lina": "6 * 7"})`.

Null first argument: fails. Effects: host. Streams: no.

### `evalUrl`

```lina
evalUrl(url: String, readerInputs: Object | Null = {}, inputValues: Object | Null = {}, configuration: Object | Null = {}): TryResult
```

Evaluates the script at a URL, as `readUrl` reads it. Requires the privileges the host grants for resources and execution. A null `readerInputs`, `inputValues` or `configuration` stands for `{}`. A reader input is `{value: Binary, mimeType: String, properties?: Object}`; `configuration.timeOut` bounds the script's run in whole milliseconds. Other fields fail.

Example: `Runtime::evalUrl("classpath://scripts/total.lina")`.

Null first argument: fails. Effects: host. Streams: no.

### `fail`

```lina
fail(message: String = ""): Nothing
```

Fails with the message.

Example: `Runtime::try(() -> Runtime::fail("order not found")).success` gives `false`.

Null first argument: fails. Effects: none. Streams: no.

### `failIf`

```lina
failIf(value: T, evaluator: (value: T) -> Boolean, message: String = "the check failed"): T
```

Fails with the message when the evaluator returns true for the value; otherwise returns the value.

Example: `Runtime::failIf(3, (qty) -> qty < 0, "negative quantity")` gives `3`.

Null first argument: accepts. Effects: none. Streams: no.

### `location`

```lina
location(value: Any): Location
```

Where the value was created in the script: `{start, end, locationString, text, sourceIdentifier}`: `text` is what the function `locationString` gives, and the field `locationString` the line with carets under the value.

Example: `Runtime::location("A1")`.

Null first argument: accepts. Effects: none. Streams: no.

### `locationString`

```lina
locationString(value: Any): String
```

The source line where the value was created, trimmed; for a value written over several lines, the first line, `...` and the last.

Example: `Runtime::locationString([19.99, 5])`.

Null first argument: accepts. Effects: none. Streams: no.

### `orElse`

```lina
orElse(previous: TryResult<T>, orElse: () -> R): T | R
```

The result of a successful `try`; otherwise the fallback's value. The fallback must be a function without parameters, also when the `try` succeeded: `Runtime::orElse(r, 0)` fails with `TypeMismatch`, and `try(f) orElse 0` is a compile error (`LC024`): write `try(f) orElse () -> 0`.

Example: `Runtime::orElse(Runtime::try(() -> "12a" as Number), () -> 0)` gives `0`.

Null first argument: fails. Effects: none. Streams: no.

### `orElseTry`

```lina
orElseTry(previous: TryResult<T>, orElse: () -> R): TryResult<T | R>
```

A successful `try` as it is; otherwise `try` of the fallback. The fallback must be a function without parameters, also when the `try` succeeded: `try(f) orElseTry 0` is a compile error (`LC024`).

Example: `Runtime::orElseTry(Runtime::try(() -> "x" as Number), () -> 7)` gives `{success: true, result: 7}`.

Null first argument: fails. Effects: none. Streams: no.

### `prop`

```lina
prop(propertyName: String): String | Null
```

A property the host provides, or null.

Example: `Runtime::prop("app.region")`.

Null first argument: fails. Effects: host. Streams: no.

### `props`

```lina
props(): Object
```

The properties the host lists.

Example: `Runtime::props()`.

Null first argument: none. Effects: host. Streams: no.

### `run`

```lina
run(fileToExecute: String, fs: Object, readerInputs: Object | Null = {}, inputValues: Object | Null = {}, configuration: Object | Null = {}): TryResult
```

Runs another script and writes its output. Requires a privilege the host grants. A null `readerInputs`, `inputValues` or `configuration` stands for `{}`. A reader input is `{value: Binary, mimeType: String, properties?: Object}`; `configuration.timeOut` bounds the script's run in whole milliseconds. Other fields fail.

Example: `Runtime::run("main.lina", {"main.lina": "{total: 6 * 7}"})`.

Null first argument: fails. Effects: host. Streams: no.

### `runUrl`

```lina
runUrl(url: String, readerInputs: Object | Null = {}, inputValues: Object | Null = {}, configuration: Object | Null = {}): TryResult
```

Runs the script at a URL and writes its output, as `run` does. Requires the privileges the host grants for resources and execution. A null `readerInputs`, `inputValues` or `configuration` stands for `{}`. A reader input is `{value: Binary, mimeType: String, properties?: Object}`; `configuration.timeOut` bounds the script's run in whole milliseconds. Other fields fail.

Example: `Runtime::runUrl("classpath://scripts/total.lina")`.

Null first argument: fails. Effects: host. Streams: no.

### `try`

```lina
try(delegate: () -> T): TryResult<T>
```

Calls the function and returns `{success: true, result}`, or `{success: false, error}` when it fails.

Example: `Runtime::try(() -> "42.50" as Number)` gives `{success: true, result: 42.5}`.

Null first argument: fails. Effects: none. Streams: no.

### `version`

```lina
version(): String
```

The language level this release of Lina implements.

Example: `Runtime::version()`.

Null first argument: none. Effects: none. Streams: no.

### `wait`

```lina
wait(value: T, timeout: Number): T
```

Returns the value after waiting the given milliseconds, a whole number not below zero (bounded by the run's time limit).

Example: `Runtime::wait("ready", 10)`.

Null first argument: accepts. Effects: wait. Streams: no.

## `lina::System`

2 functions.

### `envVar`

```lina
envVar(variableName: String): String | Null
```

An environment variable, or null when it is not set. The host must grant access.

Example: `System::envVar("HOME")`.

Null first argument: fails. Effects: host. Streams: no.

### `envVars`

```lina
envVars(): Object
```

All environment variables. The host must grant access.

Example: `sizeOf(System::envVars()) >= 0`.

Null first argument: none. Effects: host. Streams: no.

## `lina::Test`

5 functions.

### `assert`

```lina
assert(condition: Boolean, message: String = ""): true
```

Returns true when the condition holds, and fails with the message otherwise.

Example: `Test.assert(sizeOf([1, 2]) == 2)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `assertEquals`

```lina
assertEquals(actual: Any, expected: Any, message: String = ""): true
```

Returns true when the values are equal as `==` compares them, and fails showing both otherwise. The message must be a String also when the assertion holds.

Example: `Test.assertEquals(upper("ok"), "OK")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `assertFails`

```lina
assertFails(delegate: () -> Any, contains: String = ""): String
```

Calls the function, which must fail with a message containing the text; returns the message. A function that needs arguments fails with `TypeMismatch` instead of being called.

Example: `Test.assertFails(() -> 1 / 0, "zero")` gives `"division by zero"`.

Null first argument: fails. Effects: none. Streams: no.

### `assertNotEquals`

```lina
assertNotEquals(actual: Any, unexpected: Any, message: String = ""): true
```

Returns true when the values differ, and fails otherwise. The message must be a String also when the assertion holds.

Example: `Test.assertNotEquals(1, 2)` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `test`

```lina
test(name: String, body: () -> Any): {name: String, passed: Boolean, message: String | Null}
```

Runs the body and reports it as a test: passed unless the body fails. A body that needs arguments fails with `TypeMismatch` instead of being reported as a failed test.

Example: `Test.test("adds", () -> Test.assertEquals(1 + 1, 2))` gives `{name: "adds", passed: true, message: null}`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::core::Arrays`

19 functions.

### `countBy`

```lina
countBy(array: Array<T>, matchingFunction: (item: T) -> Boolean): Number
countBy(array: Null, matchingFunction: (item: Nothing) -> Any): Null
```

Counts the items for which the function returns true.

Example: `Arrays::countBy([5, 12, 30, 8], (price) -> price > 10)` gives `2`.

Null first argument: propagates. Effects: none. Streams: as the end of a pipeline.

### `divideBy`

```lina
divideBy(items: Array<T>, amount: Number): Array<Array<T>>
divideBy(items: Null, amount: Any): Null
```

Splits an array into consecutive chunks of `amount` items; the last may be shorter. `amount` must be a whole number of at least 1.

Example: `Arrays::divideBy(["A1", "B2", "C3", "D4", "E5"], 2)` gives `[["A1", "B2"], ["C3", "D4"], ["E5"]]`.

Null first argument: propagates. Effects: none. Streams: no.

### `drop`

```lina
drop(array: Array<T>, n: Number): Array<T>
drop(array: Null, n: Any): Null
```

Removes the first `n` items; `n` must be a whole number.

Example: `Arrays::drop(["A1", "B2", "C3", "D4"], 2)` gives `["C3", "D4"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `dropWhile`

```lina
dropWhile(array: Array<T>, condition: (item: T) -> Boolean): Array<T>
dropWhile(array: Null, condition: (item: Nothing) -> Any): Null
```

Removes leading items while the condition holds.

Example: `Arrays::dropWhile([1, 2, 7, 3], (n) -> n < 5)` gives `[7, 3]`.

Null first argument: propagates. Effects: none. Streams: no.

### `every`

```lina
every(list: Array<T>, condition: (item: T) -> Boolean): Boolean
every(list: Null, condition: (item: Nothing) -> Any): Boolean
```

True when the condition holds for every item; true for an empty array or null.

Example: `Arrays::every([12, 30, 18], (qty) -> qty > 10)` gives `true`.

Null first argument: accepts. Effects: none. Streams: as the end of a pipeline.

### `firstWith`

```lina
firstWith(array: Array<T>, condition: (item: T, index: Number) -> Boolean): T | Null
firstWith(array: Null, condition: (item: Nothing, index: Nothing) -> Any): Null
```

The first item for which the condition holds, or null.

Example: `Arrays::firstWith([{id: 1, ok: false}, {id: 2, ok: true}], (o, i) -> o.ok)` gives `{id: 2, ok: true}`.

Null first argument: propagates. Effects: none. Streams: as the end of a pipeline.

### `indexOf`

```lina
indexOf(array: Array<T>, toFind: T): Number
```

The index of the first item equal to the value by `==`, or -1.

Example: `Arrays::indexOf(["A1", "B2", "C3"], "C3")` gives `2`.

Null first argument: fails. Effects: none. Streams: no.

### `indexWhere`

```lina
indexWhere(array: Array<T>, condition: (item: T) -> Boolean): Number
indexWhere(array: Null, condition: (item: Nothing) -> Any): Null
```

The index of the first item for which the condition holds, or -1.

Example: `Arrays::indexWhere([4, 9, 16], (n) -> n > 5)` gives `1`.

Null first argument: propagates. Effects: none. Streams: no.

### `join`

```lina
join(left: Array<L>, right: Array<R>, leftCriteria: (leftValue: L) -> Any, rightCriteria: (rightValue: R) -> Any): Array<{ l: L, r: R }>
```

Pairs every left item with every right item whose criteria value is equal by `==`, of the same type (DateTimes at the same instant are equal); a criteria value must be a String, Number, Boolean or date. Each item is an Object, or a value selected by a key with attributes, such as the XML element `<truck plate="HH-1"/>`, which reads as `null` that carries the attribute; any other item fails with `TypeMismatch`.

Example: `Arrays::join([{id: "1", n: "Ana"}], [{uid: "1", total: 9}], (u) -> u.id, (o) -> o.uid)` gives `[{l: {id: "1", n: "Ana"}, r: {uid: "1", total: 9}}]`.

Null first argument: fails. Effects: none. Streams: no.

### `leftJoin`

```lina
leftJoin(left: Array<L>, right: Array<R>, leftCriteria: (leftValue: L) -> Any, rightCriteria: (rightValue: R) -> Any): Array<{ l: L, r?: R }>
```

Like `join`, but keeps left items without a match as `{ l }`. Each item is an Object, or a value selected by a key with attributes, such as the XML element `<truck plate="HH-1"/>`, which reads as `null` that carries the attribute; any other item fails with `TypeMismatch`.

Example: `Arrays::leftJoin([{id: "1"}, {id: "2"}], [{uid: "1", total: 9}], (u) -> u.id, (o) -> o.uid)` gives `[{l: {id: "1"}, r: {uid: "1", total: 9}}, {l: {id: "2"}}]`.

Null first argument: fails. Effects: none. Streams: no.

### `outerJoin`

```lina
outerJoin(left: Array<L>, right: Array<R>, leftCriteria: (leftValue: L) -> Any, rightCriteria: (rightValue: R) -> Any): Array<{ l?: L, r?: R }>
```

Like `leftJoin`, followed by every unmatched right item as `{ r }`. Each item is an Object, or a value selected by a key with attributes, such as the XML element `<truck plate="HH-1"/>`, which reads as `null` that carries the attribute; any other item fails with `TypeMismatch`.

Example: `Arrays::outerJoin([{id: "1"}], [{uid: "1"}, {uid: "3"}], (u) -> u.id, (o) -> o.uid)` gives `[{l: {id: "1"}, r: {uid: "1"}}, {r: {uid: "3"}}]`.

Null first argument: fails. Effects: none. Streams: no.

### `partition`

```lina
partition(array: Array<T>, condition: (item: T) -> Boolean): { success: Array<T>, failure: Array<T> }
partition(array: Null, condition: (item: Nothing) -> Any): Null
```

Separates the items for which the condition holds from the others.

Example: `Arrays::partition([3, 8, 1, 10], (n) -> isEven(n))` gives `{success: [8, 10], failure: [3, 1]}`.

Null first argument: propagates. Effects: none. Streams: no.

### `slice`

```lina
slice(array: Array<T>, from: Number, until: Number): Array<T>
slice(array: Null, from: Any, until: Any): Null
```

The items from index `from` up to, but not including, index `until`; the bounds must be whole numbers and are limited to the array.

Example: `Arrays::slice(["A1", "B2", "C3", "D4"], 1, 3)` gives `["B2", "C3"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `some`

```lina
some(list: Array<T>, condition: (item: T) -> Boolean): Boolean
some(list: Null, condition: (item: Nothing) -> Any): Boolean
```

True when the condition holds for at least one item; false for an empty array or null.

Example: `Arrays::some([2, 4, 7], (n) -> isOdd(n))` gives `true`.

Null first argument: accepts. Effects: none. Streams: as the end of a pipeline.

### `splitAt`

```lina
splitAt(array: Array<T>, n: Number): { l: Array<T>, r: Array<T> }
splitAt(array: Null, n: Any): Null
```

Splits an array into the items before index `n` and the rest; `n` must be a whole number.

Example: `Arrays::splitAt(["A1", "B2", "C3"], 1)` gives `{l: ["A1"], r: ["B2", "C3"]}`.

Null first argument: propagates. Effects: none. Streams: no.

### `splitWhere`

```lina
splitWhere(array: Array<T>, condition: (item: T) -> Boolean): { l: Array<T>, r: Array<T> }
splitWhere(array: Null, condition: (item: Nothing) -> Any): Null
```

Splits an array before the first item for which the condition holds; without such an item, every item is in `l`.

Example: `Arrays::splitWhere([1, 2, 9, 3], (n) -> n > 5)` gives `{l: [1, 2], r: [9, 3]}`.

Null first argument: propagates. Effects: none. Streams: no.

### `sumBy`

```lina
sumBy(array: Array<T>, numberSelector: (item: T) -> Number): Number
sumBy(array: Null, numberSelector: (item: Nothing) -> Any): Null
```

Adds up the numbers the selector returns for the items.

Example: `Arrays::sumBy([{price: 19.99}, {price: 5.01}], (line) -> line.price)` gives `25`.

Null first argument: propagates. Effects: none. Streams: as the end of a pipeline.

### `take`

```lina
take(array: Array<T>, n: Number): Array<T>
take(array: Null, n: Any): Null
```

The first `n` items; `n` must be a whole number.

Example: `Arrays::take(["A1", "B2", "C3"], 2)` gives `["A1", "B2"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `takeWhile`

```lina
takeWhile(array: Array<T>, condition: (item: T) -> Boolean): Array<T>
takeWhile(array: Null, condition: (item: Nothing) -> Any): Null
```

The leading items for which the condition holds.

Example: `Arrays::takeWhile([1, 2, 7, 3], (n) -> n < 5)` gives `[1, 2]`.

Null first argument: propagates. Effects: none. Streams: no.

## `lina::core::Binaries`

7 functions.

### `concatWith`

```lina
concatWith(source: Binary, with: Binary): Binary
concatWith(source: Binary, with: Null): Binary
concatWith(source: Null, with: Binary): Binary
```

The bytes of both binaries, one after the other.

Example: `Binaries::concatWith(Binaries::fromHex("CAFE"), Binaries::fromHex("F00D"))` gives `"yv7wDQ==" as Binary {base: "64"}`.

Null first argument: accepts. Effects: none. Streams: no.

### `fromBase64`

```lina
fromBase64(base64String: String): Binary
```

The bytes of base64 text. Whitespace (as `Strings::isWhitespace` defines it) is skipped and padding is optional. Unused bits in the last group must be zero.

Example: `Binaries::fromBase64("TGluYQ==")` gives `"TGluYQ==" as Binary {base: "64"}`.

Null first argument: fails. Effects: none. Streams: no.

### `fromHex`

```lina
fromHex(hexString: String): Binary
```

The bytes of hexadecimal text, in either case.

Example: `Binaries::fromHex("4c696e61")` gives `"4C696E61" as Binary {base: "16"}`.

Null first argument: fails. Effects: none. Streams: no.

### `readLinesWith`

```lina
readLinesWith(content: Binary, charset: String): Array<String>
```

Decodes the bytes and splits them into lines at `\n`, `\r\n` or `\r`.

Example: `Binaries::readLinesWith("sku,qty\nA1,2" as Binary, "UTF-8")` gives `["sku,qty", "A1,2"]`.

Null first argument: fails. Effects: none. Streams: no.

### `toBase64`

```lina
toBase64(content: Binary): String
```

Base64 text for the bytes, with padding.

Example: `Binaries::toBase64("Lina" as Binary)` gives `"TGluYQ=="`.

Null first argument: fails. Effects: none. Streams: no.

### `toHex`

```lina
toHex(content: Binary): String
```

Upper-case hexadecimal text for the bytes.

Example: `Binaries::toHex("Lina" as Binary)` gives `"4C696E61" as String {base: "16"}`.

Null first argument: fails. Effects: none. Streams: no.

### `writeLinesWith`

```lina
writeLinesWith(content: Array<String>, charset: String): Binary
```

Encodes each line followed by `\n`.

Example: `Binaries::writeLinesWith(["sku,qty", "A1,2"], "UTF-8")` gives `"c2t1LHF0eQpBMSwyCg==" as Binary {base: "64"}`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::core::Dates`

13 functions.

### `atBeginningOfDay`

```lina
atBeginningOfDay(dateTime: DateTime | LocalDateTime): DateTime | LocalDateTime
```

The same date at midnight.

Example: `Dates::atBeginningOfDay(|2024-03-15T17:45:10|)` gives `|2024-03-15T00:00:00|`.

Null first argument: fails. Effects: none. Streams: no.

### `atBeginningOfHour`

```lina
atBeginningOfHour(value: DateTime | LocalDateTime | LocalTime | Time): DateTime | LocalDateTime | LocalTime | Time
```

The same hour with minutes and seconds set to zero.

Example: `Dates::atBeginningOfHour(|2024-03-15T17:45:10|)` gives `|2024-03-15T17:00:00|`.

Null first argument: fails. Effects: none. Streams: no.

### `atBeginningOfMonth`

```lina
atBeginningOfMonth(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime
```

The first day of the month, at midnight.

Example: `Dates::atBeginningOfMonth(|2024-03-15|)` gives `|2024-03-01|`.

Null first argument: fails. Effects: none. Streams: no.

### `atBeginningOfWeek`

```lina
atBeginningOfWeek(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime
```

The Sunday on or before the date, at midnight.

Example: `Dates::atBeginningOfWeek(|2024-03-15|)` gives `|2024-03-10|`.

Null first argument: fails. Effects: none. Streams: no.

### `atBeginningOfYear`

```lina
atBeginningOfYear(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime
```

January 1st of the year, at midnight.

Example: `Dates::atBeginningOfYear(|2024-03-15|)` gives `|2024-01-01|`.

Null first argument: fails. Effects: none. Streams: no.

### `date`

```lina
date(parts: DateFactory): Date
```

A Date from its parts.

Example: `Dates::date({year: 2024, month: 3, day: 15})` gives `|2024-03-15|`.

Null first argument: fails. Effects: none. Streams: no.

### `dateTime`

```lina
dateTime(parts: { day: Number, hour: Number, minutes: Number, month: Number, seconds: Number, timeZone: TimeZone, year: Number }): DateTime
```

A DateTime from its parts; fractional seconds are kept to the nanosecond. The zone is a TimeZone, an offset such as `|+01:00|` or a region such as `"Europe/Berlin" as TimeZone`; a String that names one is not converted and fails with `TypeMismatch`.

Example: `Dates::dateTime({year: 2024, month: 3, day: 15, hour: 9, minutes: 30, seconds: 0, timeZone: |+01:00|})` gives `|2024-03-15T09:30:00+01:00|`.

Null first argument: fails. Effects: none. Streams: no.

### `localDateTime`

```lina
localDateTime(parts: { day: Number, hour: Number, minutes: Number, month: Number, seconds: Number, year: Number }): LocalDateTime
```

A LocalDateTime from its parts, each a whole number but the seconds, for a date that exists in a year from -9999 to 9999; fractional seconds are kept to the nanosecond, and finer ones fail.

Example: `Dates::localDateTime({year: 2024, month: 3, day: 15, hour: 9, minutes: 30, seconds: 0})` gives `|2024-03-15T09:30:00|`.

Null first argument: fails. Effects: none. Streams: no.

### `localTime`

```lina
localTime(parts: LocalTimeFactory): LocalTime
```

A LocalTime from its parts; fractional seconds are kept to the nanosecond.

Example: `Dates::localTime({hour: 9, minutes: 30, seconds: 15})` gives `|09:30:15|`.

Null first argument: fails. Effects: none. Streams: no.

### `time`

```lina
time(parts: { hour: Number, minutes: Number, seconds: Number, timeZone: TimeZone }): Time
```

A Time from its parts; fractional seconds are kept to the nanosecond. The zone is a TimeZone with a fixed offset, such as `|+01:00|`; a String that names one is not converted and fails with `TypeMismatch`.

Example: `Dates::time({hour: 9, minutes: 30, seconds: 0, timeZone: |-05:00|})` gives `|09:30:00-05:00|`.

Null first argument: fails. Effects: none. Streams: no.

### `today`

```lina
today(): Date
```

Today's date.

Example: `Dates::today() > |2024-01-01|`.

Null first argument: none. Effects: clock. Streams: no.

### `tomorrow`

```lina
tomorrow(): Date
```

Tomorrow's date.

Example: `Dates::tomorrow() > Dates::today()`.

Null first argument: none. Effects: clock. Streams: no.

### `yesterday`

```lina
yesterday(): Date
```

Yesterday's date.

Example: `Dates::yesterday() < Dates::today()`.

Null first argument: none. Effects: clock. Streams: no.

## `lina::core::Numbers`

10 functions.

### `clamp`

```lina
clamp(value: Number, min: Number, max: Number): Number
clamp(value: Null, min: Number, max: Number): Null
```

Constrains `value` to the inclusive range `[min, max]`. Fails if `min > max`.

Example: `clamp(150, 0, 100)` gives `100`.

Null first argument: propagates. Effects: none. Streams: no.

### `fromBinary`

```lina
fromBinary(binaryText: String): Number
fromBinary(binaryText: Null): Null
```

Reads a binary integer such as `"101"`.

Example: `Numbers::fromBinary("1011")` gives `11`.

Null first argument: propagates. Effects: none. Streams: no.

### `fromHex`

```lina
fromHex(hexText: String): Number
fromHex(hexText: Null): Null
```

Reads a hexadecimal integer such as `"ff"`, in either case.

Example: `Numbers::fromHex("FF")` gives `255`.

Null first argument: propagates. Effects: none. Streams: no.

### `fromRadixNumber`

```lina
fromRadixNumber(numberText: String, radix: Number): Number
```

Reads an integer written in the given radix (2 to 36).

Example: `Numbers::fromRadixNumber("zz", 36)` gives `1295`.

Null first argument: fails. Effects: none. Streams: no.

### `median`

```lina
median(items: Array<Number>): Number | Null
median(items: Null): Null
```

The median of a numeric array, or `null` when empty or `null`.

Example: `median([10, 2, 8, 4])` gives `6`.

Null first argument: propagates. Effects: none. Streams: no.

### `roundTo`

```lina
roundTo(value: Number, decimals: Number): Number
roundTo(value: Null, decimals: Number): Null
```

Rounds `value` half-up to `decimals` decimal places (non-negative whole number).

Example: `roundTo(3.14159, 2)` gives `3.14`.

Null first argument: propagates. Effects: none. Streams: no.

### `safeDivide`

```lina
safeDivide(numerator: Number, denominator: Number, fallback: Number = 0): Number
safeDivide(numerator: Null, denominator: Number, fallback: Number = 0): Null
```

Divides `numerator` by `denominator`, returning `fallback` (default `0`) instead of failing when `denominator` is zero.

Example: `safeDivide(100, 0, -1)` gives `-1`.

Null first argument: propagates. Effects: none. Streams: no.

### `toBinary`

```lina
toBinary(number: Number): String
toBinary(number: Null): Null
```

Writes an integer in binary.

Example: `Numbers::toBinary(10)` gives `"1010"`.

Null first argument: propagates. Effects: none. Streams: no.

### `toHex`

```lina
toHex(number: Number): String
toHex(number: Null): Null
```

Writes an integer in lowercase hexadecimal.

Example: `Numbers::toHex(255)` gives `"ff"`.

Null first argument: propagates. Effects: none. Streams: no.

### `toRadixNumber`

```lina
toRadixNumber(number: Number, radix: Number): String
```

Writes an integer in the given radix (2 to 36).

Example: `Numbers::toRadixNumber(255, 8)` gives `"377"`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::core::Objects`

9 functions.

### `divideBy`

```lina
divideBy(items: Object, amount: Number): Array<Object>
```

Splits an object into consecutive objects of `amount` entries; the last may have fewer. `amount` must be a whole number of at least 1.

Example: `Objects::divideBy({a: 1, b: 2, c: 3}, 2)` gives `[{a: 1, b: 2}, {c: 3}]`.

Null first argument: fails. Effects: none. Streams: no.

### `entrySet`

```lina
entrySet(obj: Object): Array<{ key: Key, value: Any, attributes: Object }>
```

The entries of an object, each with its key, value and key attributes.

Example: `Objects::entrySet({sku: "A1", qty: 2})` gives `[{key: "sku", value: "A1", attributes: {}}, {key: "qty", value: 2, attributes: {}}]`.

Null first argument: fails. Effects: none. Streams: no.

### `everyEntry`

```lina
everyEntry(object: Object, condition: (value: Any, key: Key) -> Boolean): Boolean
everyEntry(object: Null, condition: (value: Nothing, key: Nothing) -> Boolean): Boolean
```

True when the condition holds for every entry; true for an empty object or null.

Example: `Objects::everyEntry({net: 10, tax: 2}, (v, k) -> v > 0)` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `keySet`

```lina
keySet(obj: { (K)?: V }): Array<Key>
```

The keys of an object, with their namespaces and attributes.

Example: `Objects::keySet({sku: "A1", qty: 2})` gives `["sku", "qty"]`.

Null first argument: fails. Effects: none. Streams: no.

### `mergeWith`

```lina
mergeWith(source: Object, with: Object): Object
mergeWith(source: Null, with: Object): Object
mergeWith(source: Object, with: Null): Object
```

The source entries whose keys `with` lacks, followed by all entries of `with`.

Example: `Objects::mergeWith({sku: "A1", qty: 1}, {qty: 3, gift: true})` gives `{sku: "A1", qty: 3, gift: true}`.

Null first argument: accepts. Effects: none. Streams: no.

### `nameSet`

```lina
nameSet(obj: Object): Array<String>
```

The key names of an object, without namespaces.

Example: `Objects::nameSet({sku: "A1", qty: 2})` gives `["sku", "qty"]`.

Null first argument: fails. Effects: none. Streams: no.

### `someEntry`

```lina
someEntry(obj: Object, condition: (value: Any, key: Key) -> Boolean): Boolean
someEntry(obj: Null, condition: (value: Nothing, key: Nothing) -> Boolean): Boolean
```

True when the condition holds for at least one entry; false for an empty object or null.

Example: `Objects::someEntry({net: 10, tax: 0}, (v, k) -> v == 0)` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `takeWhile`

```lina
takeWhile(obj: Object, condition: (value: Any, key: Key) -> Boolean): Object
```

The leading entries for which the condition holds.

Example: `Objects::takeWhile({a: 1, b: 2, c: 9, d: 1}, (v, k) -> v < 5)` gives `{a: 1, b: 2}`.

Null first argument: fails. Effects: none. Streams: no.

### `valueSet`

```lina
valueSet(obj: { (K)?: V }): Array<Any>
```

The values of an object.

Example: `Objects::valueSet({sku: "A1", qty: 2})` gives `["A1", 2]`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::core::Periods`

9 functions.

### `between`

```lina
between(endDateExclusive: Date, startDateInclusive: Date): Period
```

The years, months and days from the second date to the first.

Example: `Periods::between(|2024-12-25|, |2024-03-15|)` gives `|P9M10D|`.

Null first argument: fails. Effects: none. Streams: no.

### `days`

```lina
days(nDays: Number): Period
```

A period of days; a fractional count gives an hour-based duration, which fails when it is finer than a nanosecond.

Example: `|2024-03-15| + Periods::days(10)` gives `|2024-03-25|`.

Null first argument: fails. Effects: none. Streams: no.

### `duration`

```lina
duration(duration: { days?: Number, hours?: Number, minutes?: Number, seconds?: Number }): Period
```

A time-based duration from its parts; the parts are summed, and a part finer than a nanosecond fails.

Example: `Periods::duration({hours: 1, minutes: 30})` gives `|PT1H30M|`.

Null first argument: fails. Effects: none. Streams: no.

### `hours`

```lina
hours(nHours: Number): Period
```

A duration of hours; one finer than a nanosecond fails.

Example: `|2024-03-15T09:30:00| + Periods::hours(5)` gives `|2024-03-15T14:30:00|`.

Null first argument: fails. Effects: none. Streams: no.

### `minutes`

```lina
minutes(nMinutes: Number): Period
```

A duration of minutes; one finer than a nanosecond fails.

Example: `|09:30:00| + Periods::minutes(45)` gives `|10:15:00|`.

Null first argument: fails. Effects: none. Streams: no.

### `months`

```lina
months(nMonths: Number): Period
```

A period of whole months.

Example: `|2024-01-31| + Periods::months(1)` gives `|2024-02-29|`.

Null first argument: fails. Effects: none. Streams: no.

### `period`

```lina
period(period: { years?: Number, months?: Number, days?: Number }): Period
```

A date-based period from its parts.

Example: `Periods::period({years: 1, months: 2, days: 3})` gives `|P1Y2M3D|`.

Null first argument: fails. Effects: none. Streams: no.

### `seconds`

```lina
seconds(nSeconds: Number): Period
```

A duration of seconds; one finer than a nanosecond fails.

Example: `|23:59:30| + Periods::seconds(45)` gives `|00:00:15|`.

Null first argument: fails. Effects: none. Streams: no.

### `years`

```lina
years(nYears: Number): Period
```

A period of whole years.

Example: `|2024-02-29| + Periods::years(1)` gives `|2025-02-28|`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::core::Strings`

56 functions.

### `appendIfMissing`

```lina
appendIfMissing(text: String, suffix: String): String
appendIfMissing(text: Null, suffix: String): Null
```

Adds the suffix unless the text already ends with it.

Example: `Strings::appendIfMissing("report", ".csv")` gives `"report.csv"`.

Null first argument: propagates. Effects: none. Streams: no.

### `camelize`

```lina
camelize(text: String): String
camelize(text: Null): Null
```

Removes underscores, upper-casing the character after each run, and lower-cases the first character.

Example: `Strings::camelize("order_line_id")` gives `"orderLineId"`.

Null first argument: propagates. Effects: none. Streams: no.

### `capitalize`

```lina
capitalize(text: String): String
capitalize(text: Null): Null
```

Splits the text into lower-case words like `underscore`, joins them with spaces and capitalizes each word, in any script.

Example: `Strings::capitalize("shippingAddress")` gives `"Shipping Address"`.

Null first argument: propagates. Effects: none. Streams: no.

### `charCode`

```lina
charCode(text: String): Number
charCode(text: Null): Null
```

The Unicode code point of the first character.

Example: `Strings::charCode("Lina")` gives `76`.

Null first argument: propagates. Effects: none. Streams: no.

### `charCodeAt`

```lina
charCodeAt(content: String, position: Number): Number
charCodeAt(content: Null, position: Any): Null
```

The code point of the character at a position; a negative position counts from the end.

Example: `Strings::charCodeAt("Lina", 1)` gives `105`.

Null first argument: propagates. Effects: none. Streams: no.

### `collapse`

```lina
collapse(text: String): Array<String>
collapse(text: Null): Null
```

Splits the text into runs of the same character; empty text has none.

Example: `Strings::collapse("aaabccc")` gives `["aaa", "b", "ccc"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `containsIgnoreCase`

```lina
containsIgnoreCase(text: String | Null, needle: String): Boolean
```

True when `text` contains `needle` ignoring Unicode case; `false` when `text` is `null`.

Example: `containsIgnoreCase("Lina Engine", "engine")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `countCharactersBy`

```lina
countCharactersBy(text: String, predicate: (character: String) -> Boolean): Number
countCharactersBy(text: Null, predicate: (character: Nothing) -> Any): Null
```

Counts the characters the predicate accepts.

Example: `Strings::countCharactersBy("A1B22C", (c) -> Strings::isNumeric(c))` gives `3`.

Null first argument: propagates. Effects: none. Streams: no.

### `countMatches`

```lina
countMatches(text: String, pattern: String): Number
countMatches(text: String, pattern: Regex): Number
countMatches(text: Null, pattern: Any): Null
```

Counts the non-overlapping occurrences of a string or matches of a regex.

Example: `Strings::countMatches("to be or not to be", "be")` gives `2`.

Null first argument: propagates. Effects: none. Streams: no.

### `dasherize`

```lina
dasherize(text: String): String
dasherize(text: Null): Null
```

Like `underscore`, with dashes instead of underscores.

Example: `Strings::dasherize("orderLineId")` gives `"order-line-id"`.

Null first argument: propagates. Effects: none. Streams: no.

### `defaultIfBlank`

```lina
defaultIfBlank(text: String | Null, fallback: String): String
```

Returns `fallback` when `text` is `null` or contains only whitespace, else returns `text` unchanged.

Example: `defaultIfBlank("   ", "N/A")` gives `"N/A"`.

Null first argument: accepts. Effects: none. Streams: no.

### `equalsIgnoreCase`

```lina
equalsIgnoreCase(left: String | Null, right: String | Null): Boolean
```

True when both texts are equal ignoring Unicode case, or when both are `null`.

Example: `equalsIgnoreCase("Order", "ORDER")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `everyCharacter`

```lina
everyCharacter(text: String, condition: (character: String) -> Boolean): Boolean
everyCharacter(text: Null, condition: (character: Nothing) -> Boolean): true
```

True when the condition holds for every character; true for empty text and null.

Example: `Strings::everyCharacter("4711", (c) -> Strings::isNumeric(c))` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `first`

```lina
first(text: String, amount: Number): String
first(text: Null, amount: Any): Null
```

The first characters of the text, at most `amount` of them; `amount` is a whole number.

Example: `Strings::first("Lina runtime", 4)` gives `"Lina"`.

Null first argument: propagates. Effects: none. Streams: no.

### `fromCharCode`

```lina
fromCharCode(charCode: Number): String
fromCharCode(charCode: Null): Null
```

The character for a Unicode code point.

Example: `Strings::fromCharCode(76)` gives `"L"`.

Null first argument: propagates. Effects: none. Streams: no.

### `hammingDistance`

```lina
hammingDistance(a: String, b: String): Number | Null
```

The number of positions where two texts of the same length differ; null when the lengths differ.

Example: `Strings::hammingDistance("parcel", "pardon")` gives `3`.

Null first argument: fails. Effects: none. Streams: no.

### `isAlpha`

```lina
isAlpha(text: String): Boolean
isAlpha(text: Null): false
```

True when the text is not empty and has only letters.

Example: `Strings::isAlpha("Lina")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isAlphanumeric`

```lina
isAlphanumeric(text: String): Boolean
isAlphanumeric(text: Null): false
```

True when the text is not empty and has only letters and decimal digits.

Example: `Strings::isAlphanumeric("Order42")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isLowerCase`

```lina
isLowerCase(text: String): Boolean
isLowerCase(text: Null): false
```

True when the text is not empty and every character is lower case.

Example: `Strings::isLowerCase("shipped")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isNumeric`

```lina
isNumeric(text: String): Boolean
isNumeric(text: Null): false
```

True for a nonempty string of Unicode decimal digits. Parsing a Number requires ASCII digits.

Example: `Strings::isNumeric("2024")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isUpperCase`

```lina
isUpperCase(text: String): Boolean
isUpperCase(text: Null): false
```

True when the text is not empty and every character is upper case.

Example: `Strings::isUpperCase("EUR")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isWhitespace`

```lina
isWhitespace(text: String): Boolean
isWhitespace(text: Null): false
```

True when every character is whitespace; true for empty text. Whitespace is the Unicode space, line and paragraph separators except the no-break spaces U+00A0, U+2007 and U+202F, plus U+0009 to U+000D and U+001C to U+001F; `trim`, `isBlank`, `words` and every other function that speaks of whitespace use this set.

Example: `Strings::isWhitespace("  \t ")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `last`

```lina
last(text: String, amount: Number): String
last(text: Null, amount: Any): Null
```

The last characters of the text, at most `amount` of them; `amount` is a whole number.

Example: `Strings::last("ORD-1042", 4)` gives `"1042"`.

Null first argument: propagates. Effects: none. Streams: no.

### `leftPad`

```lina
leftPad(text: String, size: Number, padText: String = " "): String
leftPad(text: Null, size: Any, padText: Any = " "): Null
```

Prepends the pad text once per character the text is shorter than `size`.

Example: `Strings::leftPad("42", 6, "0")` gives `"000042"`.

Null first argument: propagates. Effects: none. Streams: no.

### `levenshteinDistance`

```lina
levenshteinDistance(a: String, b: String): Number
```

The minimum number of single-character insertions, deletions and substitutions that turn one text into the other.

Example: `Strings::levenshteinDistance("color", "colour")` gives `1`.

Null first argument: fails. Effects: none. Streams: no.

### `lines`

```lina
lines(text: String): Array<String>
lines(text: Null): Null
```

Splits the text at `\n`, `\r\n` and `\r`, dropping trailing empty lines, so empty text gives no lines.

Example: `Strings::lines("sku\r\nA1\nB2")` gives `["sku", "A1", "B2"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `mapString`

```lina
mapString(text: String, mapper: (character: String, index: Number) -> String): String
mapString(text: Null, mapper: (character: Nothing, index: Nothing) -> Any): Null
```

Replaces each character with the mapper's result.

Example: `Strings::mapString("a1b2", (c, i) -> if (isEven(i)) upper(c) else c)` gives `"A1B2"`.

Null first argument: propagates. Effects: none. Streams: no.

### `normalizeWhitespace`

```lina
normalizeWhitespace(text: String): String
normalizeWhitespace(text: Null): Null
```

Trims leading and trailing whitespace and collapses every internal run of whitespace into a single ASCII space.

Example: `normalizeWhitespace("  hello\t\n  world   ")` gives `"hello world"`.

Null first argument: propagates. Effects: none. Streams: no.

### `ordinalize`

```lina
ordinalize(num: Number): String
ordinalize(num: Null): Null
```

A whole number as an English ordinal, such as `1st`, `22nd` or `-3rd`.

Example: `Strings::ordinalize(23)` gives `"23rd"`.

Null first argument: propagates. Effects: none. Streams: no.

### `pluralize`

```lina
pluralize(text: String): String
pluralize(text: Null): Null
```

The English plural of the last word.

Example: `Strings::pluralize("address")` gives `"addresses"`.

Null first argument: propagates. Effects: none. Streams: no.

### `prependIfMissing`

```lina
prependIfMissing(text: String, prefix: String): String
prependIfMissing(text: Null, prefix: String): Null
```

Adds the prefix unless the text already starts with it.

Example: `Strings::prependIfMissing("1042", "ORD-")` gives `"ORD-1042"`.

Null first argument: propagates. Effects: none. Streams: no.

### `remove`

```lina
remove(text: String, toRemove: String): String
remove(text: Null, toRemove: Any): Null
```

Removes every occurrence of a string.

Example: `Strings::remove("12-34-56", "-")` gives `"123456"`.

Null first argument: propagates. Effects: none. Streams: no.

### `repeat`

```lina
repeat(text: String, times: Number): String
repeat(text: Null, times: Any): Null
```

The text repeated the given whole number of times.

Example: `Strings::repeat("ab", 3)` gives `"ababab"`.

Null first argument: propagates. Effects: none. Streams: no.

### `replaceAll`

```lina
replaceAll(text: String, target: String, replacement: String): String
replaceAll(text: Null, target: String, replacement: String): Null
```

Replaces every occurrence of a string, taken literally.

Example: `Strings::replaceAll("1.299.00", ".", ",")` gives `"1,299,00"`.

Null first argument: propagates. Effects: none. Streams: no.

### `reverse`

```lina
reverse(text: String): String
reverse(text: Null): Null
```

The characters in reverse order.

Example: `Strings::reverse("stressed")` gives `"desserts"`.

Null first argument: propagates. Effects: none. Streams: no.

### `rightPad`

```lina
rightPad(text: String, size: Number, padChar: String = " "): String
rightPad(text: Null, size: Any, padText: Any = " "): Null
```

Appends the pad text once per character the text is shorter than `size`.

Example: `Strings::rightPad("A1", 5, ".")` gives `"A1..."`.

Null first argument: propagates. Effects: none. Streams: no.

### `singularize`

```lina
singularize(text: String): String
singularize(text: Null): Null
```

The English singular of the last word.

Example: `Strings::singularize("categories")` gives `"category"`.

Null first argument: propagates. Effects: none. Streams: no.

### `slugify`

```lina
slugify(text: String): String
slugify(text: Null): Null
```

Turns `text` into a lowercase URL-safe slug: folds common Latin diacritics, replaces non-alphanumeric runs with `-`, and trims leading or trailing hyphens.

Example: `slugify("Über Order #42!")` gives `"uber-order-42"`.

Null first argument: propagates. Effects: none. Streams: no.

### `someCharacter`

```lina
someCharacter(text: String, condition: (character: String) -> Boolean): Boolean
someCharacter(text: Null, condition: (character: Nothing) -> Any): false
```

True when the condition holds for at least one character.

Example: `Strings::someCharacter("pass word", (c) -> c == " ")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `substring`

```lina
substring(text: String, from: Number, until: Number): String
substring(text: Null, from: Any, until: Any): Null
```

The characters from index `from` up to, not including, `until`; out-of-range indexes are clamped.

Example: `Strings::substring("ORD-1042", 4, 8)` gives `"1042"`.

Null first argument: propagates. Effects: none. Streams: no.

### `substringAfter`

```lina
substringAfter(text: String, separator: String): String
substringAfter(text: Null, separator: String): Null
```

The text after the first occurrence of the separator, or empty text.

Example: `Strings::substringAfter("user@shop.example", "@")` gives `"shop.example"`.

Null first argument: propagates. Effects: none. Streams: no.

### `substringAfterLast`

```lina
substringAfterLast(text: String, separator: String): String
substringAfterLast(text: Null, separator: String): Null
```

The text after the last occurrence of the separator, or empty text.

Example: `Strings::substringAfterLast("archive.tar.gz", ".")` gives `"gz"`.

Null first argument: propagates. Effects: none. Streams: no.

### `substringBefore`

```lina
substringBefore(text: String, separator: String): String
substringBefore(text: Null, separator: String): Null
```

The text before the first occurrence of the separator, or empty text.

Example: `Strings::substringBefore("user@shop.example", "@")` gives `"user"`.

Null first argument: propagates. Effects: none. Streams: no.

### `substringBeforeLast`

```lina
substringBeforeLast(text: String, separator: String): String
substringBeforeLast(text: Null, separator: String): Null
```

The text before the last occurrence of the separator, or empty text.

Example: `Strings::substringBeforeLast("archive.tar.gz", ".")` gives `"archive.tar"`.

Null first argument: propagates. Effects: none. Streams: no.

### `substringBy`

```lina
substringBy(text: String, predicate: (character: String, index: Number) -> Boolean): Array<String>
substringBy(text: Null, predicate: (character: Nothing, index: Nothing) -> Any): Null
```

Splits the text at every character the predicate accepts, dropping those characters.

Example: `Strings::substringBy("a1b2c", (c, i) -> Strings::isNumeric(c))` gives `["a", "b", "c"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `substringEvery`

```lina
substringEvery(text: String, amount: Number): Array<String>
substringEvery(text: Null, amount: Any): Null
```

Splits the text into pieces of `amount` characters, a whole number of at least 1; the last piece may be shorter.

Example: `Strings::substringEvery("ABCDEFG", 3)` gives `["ABC", "DEF", "G"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `toConstantCase`

```lina
toConstantCase(text: String): String
toConstantCase(text: Null): Null
```

Splits `text` into words and joins them in `UPPER_SNAKE_CASE`.

Example: `toConstantCase("orderLineId")` gives `"ORDER_LINE_ID"`.

Null first argument: propagates. Effects: none. Streams: no.

### `toPascalCase`

```lina
toPascalCase(text: String): String
toPascalCase(text: Null): Null
```

Splits `text` into words and joins them in UpperCamelCase (`PascalCase`).

Example: `toPascalCase("order_line-id")` gives `"OrderLineId"`.

Null first argument: propagates. Effects: none. Streams: no.

### `toTitleCase`

```lina
toTitleCase(text: String): String
toTitleCase(text: Null): Null
```

Splits `text` into words, capitalizes the first letter of each word, and joins them with spaces.

Example: `toTitleCase("order_line-summary")` gives `"Order Line Summary"`.

Null first argument: propagates. Effects: none. Streams: no.

### `truncate`

```lina
truncate(text: String, maxLength: Number, suffix: String = "..."): String
truncate(text: Null, maxLength: Number, suffix: String = "..."): Null
```

Shortens `text` to at most `maxLength` characters, ending with `suffix` (default `"..."`) when truncated.

Example: `truncate("Hello, Lina runtime", 12)` gives `"Hello, Li..."`.

Null first argument: propagates. Effects: none. Streams: no.

### `underscore`

```lina
underscore(text: String): String
underscore(text: Null): Null
```

Lower-cases the text and separates its words with underscores, splitting camel case, dashes and whitespace.

Example: `Strings::underscore("orderLine-ID total")` gives `"order_line_id_total"`.

Null first argument: propagates. Effects: none. Streams: no.

### `unwrap`

```lina
unwrap(text: String, wrapper: String): String
unwrap(text: Null, wrapper: String): Null
```

Drops the wrapper from both ends when the text starts and ends with it, the two not overlapping; an empty wrapper changes nothing.

Example: `Strings::unwrap("'A1'", "'")` gives `"A1"`.

Null first argument: propagates. Effects: none. Streams: no.

### `withMaxSize`

```lina
withMaxSize(text: String, maxLength: Number): String
withMaxSize(text: Null, maxLength: Number): Null
```

Truncates the text to at most `maxLength` characters; 0 gives empty text.

Example: `Strings::withMaxSize("Lina runtime", 4)` gives `"Lina"`.

Null first argument: propagates. Effects: none. Streams: no.

### `words`

```lina
words(text: String): Array<String>
words(text: Null): Null
```

Splits the text at runs of whitespace.

Example: `Strings::words("  fast   clean room ")` gives `["fast", "clean", "room"]`.

Null first argument: propagates. Effects: none. Streams: no.

### `wrapIfMissing`

```lina
wrapIfMissing(text: String, wrapper: String): String
wrapIfMissing(text: Null, wrapper: String): Null
```

Adds the wrapper at the start where it is missing, then at the end where the result lacks it: `wrapIfMissing("", "/")` is `"/"`.

Example: `Strings::wrapIfMissing("/orders", "/")` gives `"/orders/"`.

Null first argument: propagates. Effects: none. Streams: no.

### `wrapWith`

```lina
wrapWith(text: String, wrapper: String): String
wrapWith(text: Null, wrapper: Any): Null
```

Puts the wrapper before and after the text.

Example: `Strings::wrapWith("A1", "*")` gives `"*A1*"`.

Null first argument: propagates. Effects: none. Streams: no.

## `lina::core::Types`

37 functions.

### `arrayItem`

```lina
arrayItem(t: Type): Type
```

The item type of an array type.

Example: `do { type Skus = Array<String> --- Types::arrayItem(Skus) }` gives `String`.

Null first argument: fails. Effects: none. Streams: no.

### `baseTypeOf`

```lina
baseTypeOf(t: Type): Type
```

The type an alias stands for, without its name and metadata.

Example: `do { type Sku = String --- Types::baseTypeOf(Sku) }` gives `String`.

Null first argument: fails. Effects: none. Streams: no.

### `functionParamTypes`

```lina
functionParamTypes(t: Type): Array<FunctionParam>
```

The parameters of a function type: `paramType`, `name` and `optional`.

Example: `do { type Fee = (amount: Number, rate?: Number) -> Number --- Types::functionParamTypes(Fee) }` gives `[{paramType: Number, name: "amount", optional: false}, {paramType: Number, name: "rate", optional: true}]`.

Null first argument: fails. Effects: none. Streams: no.

### `functionReturnType`

```lina
functionReturnType(t: Type): Type | Null
```

The return type of a function type, or null when none is declared.

Example: `do { type Fee = (amount: Number) -> String --- Types::functionReturnType(Fee) }` gives `String`.

Null first argument: fails. Effects: none. Streams: no.

### `intersectionItems`

```lina
intersectionItems(t: Type): Array<Type>
```

The members of an intersection type; parentheses only group, so a nested intersection gives its own members, while an alias stays one member.

Example: `do { type Line = {sku: String} & {qty: Number} --- Types::intersectionItems(Line) map ((t) -> t as String) }` gives `["Object", "Object"]`.

Null first argument: fails. Effects: none. Streams: no.

### `isAnyType`

```lina
isAnyType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isAnyType(Any)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isArrayType`

```lina
isArrayType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `do { type Skus = Array<String> --- Types::isArrayType(Skus) }` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isBinaryType`

```lina
isBinaryType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isBinaryType(Binary)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isBooleanType`

```lina
isBooleanType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isBooleanType(Boolean)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isDateTimeType`

```lina
isDateTimeType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isDateTimeType(DateTime)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isDateType`

```lina
isDateType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isDateType(Date)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isFunctionType`

```lina
isFunctionType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `do { type Fee = (Number) -> Number --- Types::isFunctionType(Fee) }` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isIntersectionType`

```lina
isIntersectionType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `do { type Line = {sku: String} & {qty: Number} --- Types::isIntersectionType(Line) }` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isKeyType`

```lina
isKeyType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isKeyType(Key)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isLiteralType`

```lina
isLiteralType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `do { type Paid = "paid" --- Types::isLiteralType(Paid) }` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isLocalDateTimeType`

```lina
isLocalDateTimeType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isLocalDateTimeType(LocalDateTime)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isLocalTimeType`

```lina
isLocalTimeType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isLocalTimeType(LocalTime)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isNamespaceType`

```lina
isNamespaceType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isNamespaceType(Namespace)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isNothingType`

```lina
isNothingType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isNothingType(Nothing)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isNullType`

```lina
isNullType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isNullType(Null)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isNumberType`

```lina
isNumberType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `do { type Price = Number --- Types::isNumberType(Price) }` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isObjectType`

```lina
isObjectType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isObjectType(typeOf({sku: "A1"}))` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isPeriodType`

```lina
isPeriodType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isPeriodType(Period)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isRangeType`

```lina
isRangeType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isRangeType(Range)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isReferenceType`

```lina
isReferenceType(t: Type): Boolean
```

True when the type refers to another declared type.

Example: `do { type Sku = String type Skus = Array<Sku> --- Types::isReferenceType(Types::arrayItem(Skus)) }` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isRegexType`

```lina
isRegexType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isRegexType(Regex)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isStringType`

```lina
isStringType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isStringType(String)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isTimeType`

```lina
isTimeType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isTimeType(Time)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isTimeZoneType`

```lina
isTimeZoneType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isTimeZoneType(TimeZone)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isTypeType`

```lina
isTypeType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isTypeType(Type)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isUnionType`

```lina
isUnionType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `do { type OrderId = String | Number --- Types::isUnionType(OrderId) }` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isUriType`

```lina
isUriType(t: Type): Boolean
```

True when the type, after following aliases, is of that kind.

Example: `Types::isUriType(Uri)` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `literalValueOf`

```lina
literalValueOf(t: Type): String | Number | Boolean
```

The value of a literal type.

Example: `do { type Paid = "paid" --- Types::literalValueOf(Paid) }` gives `"paid"`.

Null first argument: fails. Effects: none. Streams: no.

### `metadataOf`

```lina
metadataOf(t: Type): Object
```

The metadata attached to a type.

Example: `Types::metadataOf(typeOf("A1" <~ {label: "sku"}))` gives `{label: "sku"}`.

Null first argument: fails. Effects: none. Streams: no.

### `nameOf`

```lina
nameOf(t: Type): String
```

The name of a type: an alias's own name, or how the type is written.

Example: `do { type OrderId = String --- Types::nameOf(OrderId) }` gives `"OrderId"`.

Null first argument: fails. Effects: none. Streams: no.

### `objectFields`

```lina
objectFields(t: Type): Array<Field>
```

The declared fields of an object type: `key`, `required`, `repeated` and `value`.

Example: `do { type Line = {sku: String, qty?: Number} --- Types::objectFields(Line) }` gives `[{key: {name: {localName: "sku", namespace: null}, attributes: []}, required: true, repeated: false, value: String}, {key: {name: {localName: "qty", namespace: null}, attributes: []}, required: false, repeated: false, value: Number}]`.

Null first argument: fails. Effects: none. Streams: no.

### `unionItems`

```lina
unionItems(t: Type): Array<Type>
```

The members of a union type; parentheses only group, so `(String | Number) | Boolean` has three members, while an alias stays one member.

Example: `do { type OrderId = String | Number --- Types::unionItems(OrderId) }` gives `[String, Number]`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::core::URL`

8 functions.

### `compose`

```lina
compose(parts: Array<String>, interpolation: Array<String>): String
```

Joins the text parts with each value percent-encoded as a URI component: compose(["/orders/", "/lines"], [id]) puts the encoded id between the two parts. There is one part more than values; any other count fails with `CoercionFailed`.

Example: `URL::compose(["https://shop.example/search?q=", ""], ["blue mug"])` gives `"https://shop.example/search?q=blue%20mug"`.

Null first argument: fails. Effects: none. Streams: no.

### `decodeURI`

```lina
decodeURI(text: String): String
```

Decodes every percent escape, and `+` as a space.

Example: `URL::decodeURI("https://shop.example/blue%20mug")` gives `"https://shop.example/blue mug"`.

Null first argument: fails. Effects: none. Streams: no.

### `decodeURIComponent`

```lina
decodeURIComponent(text: String): String
```

Decodes every percent escape, and `+` as a space.

Example: `URL::decodeURIComponent("blue%20mug%26cup")` gives `"blue mug&cup"`.

Null first argument: fails. Effects: none. Streams: no.

### `encodeURI`

```lina
encodeURI(text: String): String
```

Percent-encodes a URI, keeping reserved characters except `+`.

Example: `URL::encodeURI("https://shop.example/search?q=blue mug")` gives `"https://shop.example/search?q=blue%20mug"`.

Null first argument: fails. Effects: none. Streams: no.

### `encodeURIComponent`

```lina
encodeURIComponent(text: String): String
```

Percent-encodes everything except letters, digits and `-_.!~*'()`.

Example: `URL::encodeURIComponent("blue mug & cup")` gives `"blue%20mug%20%26%20cup"`.

Null first argument: fails. Effects: none. Streams: no.

### `parseQueryString`

```lina
parseQueryString(query: String): Object
parseQueryString(query: Null): Null
```

Parses a URL query string (with or without a leading `?`) into an object, percent-decoding keys and values (`+` becomes space). Repeated keys are preserved in order.

Example: `URL::parseQueryString("?q=blue%20mug&page=2")` gives `{q: "blue mug", page: "2"}`.

Null first argument: propagates. Effects: none. Streams: no.

### `parseURI`

```lina
parseURI(uri: String): URI
```

The parts of a URI: scheme, authority, user, host, port, path, query and fragment, decoded. A URI that does not parse, or whose escapes do not decode to UTF-8, gives only `isValid: false` and `raw`.

Example: `URL::parseURI("https://shop.example:8443/orders?id=42#lines")` gives `{isValid: true, raw: "https://shop.example:8443/orders?id=42#lines", host: "shop.example", authority: "shop.example:8443", fragment: "lines", path: "/orders", port: 8443, query: "id=42", scheme: "https", isAbsolute: true, isOpaque: false}`.

Null first argument: fails. Effects: none. Streams: no.

### `toQueryString`

```lina
toQueryString(params: Object): String
toQueryString(params: Null): Null
```

Encodes an object's entries as a URL query string (`key=value&...`), percent-encoding keys and values. Array values repeat the key for each non-null item; `null` entries are omitted.

Example: `URL::toQueryString({q: "blue mug", page: 2, tag: ["sale", "new"]})` gives `"q=blue%20mug&page=2&tag=sale&tag=new"`.

Null first argument: propagates. Effects: none. Streams: no.

## `lina::module::Mime`

3 functions.

### `fromString`

```lina
fromString(mimeType: String): Result<MimeType, MimeTypeError>
```

Parses a media type such as `text/csv; charset=UTF-8` into `{success, result}` or `{success: false, error}`. The type, subtype and parameter names are lower-cased; a quoted value loses its quotes and backslash escapes. A parameter without `=` or a name fails, and so does a quoted value that is not closed or that text follows; an empty parameter, as after a trailing `;`, is skipped.

Example: `Mime::fromString("text/csv; charset=UTF-8")` gives `{success: true, result: {"type": "text", subtype: "csv", parameters: {charset: "UTF-8"}}}`.

Null first argument: fails. Effects: none. Streams: no.

### `isHandledBy`

```lina
isHandledBy(handledMimeType: MimeType, mimeType: MimeType): Boolean
```

Whether a handler for the first media type accepts the second. `*` matches any type or subtype; names compare ignoring ASCII case, and parameters are ignored.

Example: `Mime::isHandledBy({"type": "text", subtype: "*", parameters: {}}, {"type": "text", subtype: "csv", parameters: {}})` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `toString`

```lina
toString(mimeType: MimeType): String
```

Writes a media type, quoting a parameter value that is empty or holds a space, a separator, a control or a character outside ASCII. Missing or null `parameters` are none; other values that are not an object fail. A type, subtype or parameter name that is not a token (RFC 2045), and a parameter value with a control character other than a tab, fail with `InvalidArgument`: a line break would start another header.

Example: `Mime::toString({"type": "application", subtype: "json", parameters: {charset: "UTF-8"}})` gives `"application/json;charset=UTF-8"`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::module::Multipart`

4 functions.

### `field`

```lina
field(name: String, value: Any, mime: String = "", fileName: String = ""): MultipartPart
field(opts: {|name: String, value: Any, mime?: String, fileName?: String|}): MultipartPart
```

A form-data part. An empty mime or file name leaves out its header; the options object takes only the fields of the signature.

Example: `Multipart::field("sku", "A1")` gives `{headers: {"Content-Disposition": {name: "sku"}}, content: "A1"}`.

Null first argument: fails. Effects: none. Streams: no.

### `file`

```lina
file(fieldName: String, path: String, mime: String = "application/octet-stream", fileName?: String): MultipartPart
file(opts: {|name: String, path: String, mime?: String, fileName?: String|}): MultipartPart
```

A form-data part with the content of a resource on the module path; the file name defaults to the path's last segment. The options object takes only the fields of the signature.

Example: `Multipart::file("invoice", "invoice.pdf", "application/pdf")`.

Null first argument: fails. Effects: host. Streams: no.

### `form`

```lina
form(parts: Array<MultipartPart>): Multipart
```

A multipart value with the parts, keyed by their Content-Disposition name.

Example: `Multipart::form([Multipart::field("sku", "A1"), Multipart::field("qty", "2")])` gives `{parts: {sku: {headers: {"Content-Disposition": {name: "sku"}}, content: "A1"}, qty: {headers: {"Content-Disposition": {name: "qty"}}, content: "2"}}}`.

Null first argument: fails. Effects: none. Streams: no.

### `generateBoundary`

```lina
generateBoundary(len: Number = 70): String
```

A random boundary of `len` letters, digits, `_` and `-`; `len` must be from 1 to 70.

Example: `sizeOf(Multipart::generateBoundary(24))`.

Null first argument: fails. Effects: random. Streams: no.

## `lina::util::Coercions`

20 functions.

### `toArray`

```lina
toArray(text: String): Array<String>
```

The characters of a string, one string each.

Example: `Coercions::toArray("A1B")` gives `["A", "1", "B"]`.

Null first argument: fails. Effects: none. Streams: no.

### `toBinary`

```lina
toBinary(text: String, encoding: String): Binary
```

Encodes a string.

Example: `Coercions::toBinary("Lina", "UTF-8")` gives `"TGluYQ==" as Binary {base: "64", encoding: "UTF-8"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toBoolean`

```lina
toBoolean(text: String): Boolean
```

`true` or `false`, ignoring case.

Example: `Coercions::toBoolean("TRUE")` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `toDate`

```lina
toDate(text: String, format: String | Null = null, locale: String | Null = null): Date
```

Parses a Date.

Example: `Coercions::toDate("15.03.2024", "dd.MM.yyyy")` gives `|2024-03-15| as Date {format: "dd.MM.yyyy"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toDateOrNull`

```lina
toDateOrNull(text: String, formatters: Array<Formatter>): Date | Null
```

Parses a Date with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.

Example: `Coercions::toDateOrNull("15/03/2024", [{format: "yyyy-MM-dd"}, {format: "dd/MM/yyyy"}])` gives `|2024-03-15| as Date {format: "dd/MM/yyyy"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toDateTime`

```lina
toDateTime(value: String | Number, formatOrUnit: String | Null = null, locale: String | Null = null): DateTime
```

Parses a DateTime or reads an epoch number.

Example: `Coercions::toDateTime(1710495000)` gives `|2024-03-15T09:30:00Z|`.

Null first argument: fails. Effects: none. Streams: no.

### `toDateTimeOrNull`

```lina
toDateTimeOrNull(text: String, formatters: Array<Formatter>): DateTime | Null
```

Parses a DateTime with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.

Example: `Coercions::toDateTimeOrNull("2024-03-15 09:30 +0100", [{format: "yyyy-MM-dd HH:mm Z"}])` gives `|2024-03-15T09:30:00+01:00| as DateTime {format: "yyyy-MM-dd HH:mm Z"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toLocalDateTime`

```lina
toLocalDateTime(text: String, format: String | Null = null, locale: String | Null = null): LocalDateTime
```

Parses a LocalDateTime.

Example: `Coercions::toLocalDateTime("2024-03-15 09:30", "yyyy-MM-dd HH:mm")` gives `|2024-03-15T09:30:00| as LocalDateTime {format: "yyyy-MM-dd HH:mm"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toLocalDateTimeOrNull`

```lina
toLocalDateTimeOrNull(text: String, formatters: Array<Formatter>): LocalDateTime | Null
```

Parses a LocalDateTime with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.

Example: `Coercions::toLocalDateTimeOrNull("15/03/2024 09:30", [{format: "dd/MM/yyyy HH:mm"}])` gives `|2024-03-15T09:30:00| as LocalDateTime {format: "dd/MM/yyyy HH:mm"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toLocalTime`

```lina
toLocalTime(text: String, format: String | Null = null, locale: String | Null = null): LocalTime
```

Parses a LocalTime.

Example: `Coercions::toLocalTime("09.30", "HH.mm")` gives `|09:30:00| as LocalTime {format: "HH.mm"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toLocalTimeOrNull`

```lina
toLocalTimeOrNull(text: String, formatters: Array<Formatter>): LocalTime | Null
```

Parses a LocalTime with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.

Example: `Coercions::toLocalTimeOrNull("0930", [{format: "HHmm"}])` gives `|09:30:00| as LocalTime {format: "HHmm"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toNumber`

```lina
toNumber(value: String | Key | DateTime | Period, formatOrUnit: String | Null = null, locale: String | Null = null): Number
```

Parses a number, or converts a DateTime (epoch seconds, rounded down) or a Period (truncated toward zero).

Example: `Coercions::toNumber("42.50")` gives `42.5`.

Null first argument: fails. Effects: none. Streams: no.

### `toNumberOrNull`

```lina
toNumberOrNull(text: String, formatters: Array<Formatter>): Number | Null
```

Parses a number with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.

Example: `Coercions::toNumberOrNull("n/a", [{format: "#0.00"}])` gives `null`.

Null first argument: fails. Effects: none. Streams: no.

### `toPeriod`

```lina
toPeriod(text: String): Period
```

Parses an ISO period or duration.

Example: `Coercions::toPeriod("P1Y2M10D")` gives `|P1Y2M10D|`.

Null first argument: fails. Effects: none. Streams: no.

### `toRegex`

```lina
toRegex(text: String): Regex
```

Compiles a regular expression.

Example: `Coercions::toRegex("ORD-\\d+")` gives `/ORD-\d+/`.

Null first argument: fails. Effects: none. Streams: no.

### `toString`

```lina
toString(arr: Array<String>): String
toString(binary: Binary, encoding: String): String
toString(date: Date | DateTime | LocalDateTime | LocalTime | Time, format: String | Null = null, locale: String | Null = null): String
toString(number: Number, format: String | Null = null, locale: String | Null = null, roundMode: String | Null = null): String
toString(data: TimeZone | Uri | Boolean | Period | Regex | Key): String
```

Writes a value as text, optionally with a pattern.

Example: `Coercions::toString(|2024-03-15|, "dd.MM.yyyy")` gives `"15.03.2024" as String {format: "dd.MM.yyyy"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toTime`

```lina
toTime(text: String, format: String | Null = null, locale: String | Null = null): Time
```

Parses a Time.

Example: `Coercions::toTime("09:30:00+01:00")` gives `|09:30:00+01:00|`.

Null first argument: fails. Effects: none. Streams: no.

### `toTimeOrNull`

```lina
toTimeOrNull(text: String, formatters: Array<Formatter>): Time | Null
```

Parses a Time with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.

Example: `Coercions::toTimeOrNull("0930+0100", [{format: "HHmmZ"}])` gives `|09:30:00+01:00| as Time {format: "HHmmZ"}`.

Null first argument: fails. Effects: none. Streams: no.

### `toTimeZone`

```lina
toTimeZone(value: String | DateTime | Time): TimeZone
```

The zone that text names, a zone id or an offset; or the offset of a DateTime or Time, as `as TimeZone` gives it.

Example: `Coercions::toTimeZone("+05:30")` gives `|+05:30|`.

Null first argument: fails. Effects: none. Streams: no.

### `toUri`

```lina
toUri(text: String): Uri
```

Checks that the text is a valid URI.

Example: `Coercions::toUri("https://shop.example/orders/42")` gives `"https://shop.example/orders/42"`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::util::Diff`

1 functions.

### `diff`

```lina
diff(actual: Any, expected: Any, diffConfig: { unordered?: Boolean } | Null = {unordered: false}, path: String = "(root)"): Diff
```

Compares two values and lists where they differ. Objects must have their entries in the same order unless `unordered` is true; array items always compare by position. A null `diffConfig` stands for the default; a field other than `unordered` fails.

Example: `Diff::diff({sku: "A1", qty: 2}, {sku: "A1", qty: 3})` gives `{matches: false, diffs: [{expected: "3", actual: "2", path: "(root).qty"}]}`.

Null first argument: accepts. Effects: none. Streams: no.

## `lina::util::Math`

10 functions and 2 constants.

### `acos`

```lina
acos(angle: Number): Number | NaN
```

The arc cosine, in radians; null outside -1..1.

Example: `Math::acos(1)` gives `0`.

Null first argument: fails. Effects: none. Streams: no.

### `asin`

```lina
asin(angle: Number): Number | NaN
```

The arc sine, in radians; null outside -1..1.

Example: `Math::asin(0)` gives `0`.

Null first argument: fails. Effects: none. Streams: no.

### `atan`

```lina
atan(angle: Number): Number
```

The arc tangent, in radians.

Example: `Math::atan(0)` gives `0`.

Null first argument: fails. Effects: none. Streams: no.

### `cos`

```lina
cos(angle: Number): Number
```

The cosine of an angle in radians.

Example: `Math::cos(0)` gives `1`.

Null first argument: fails. Effects: none. Streams: no.

### `log10`

```lina
log10(a: Number): Number | NaN
```

The base-10 logarithm; null for zero and negatives.

Example: `Math::log10(1000)` gives `3`.

Null first argument: fails. Effects: none. Streams: no.

### `logn`

```lina
logn(a: Number): Number | NaN
```

The natural logarithm; null for zero and negatives.

Example: `Math::logn(1)` gives `0`.

Null first argument: fails. Effects: none. Streams: no.

### `sin`

```lina
sin(angle: Number): Number
```

The sine of an angle in radians.

Example: `Math::sin(0)` gives `0`.

Null first argument: fails. Effects: none. Streams: no.

### `tan`

```lina
tan(angle: Number): Number
```

The tangent of an angle in radians.

Example: `Math::tan(0)` gives `0`.

Null first argument: fails. Effects: none. Streams: no.

### `toDegrees`

```lina
toDegrees(angrad: Number): Number
```

Converts radians to degrees, in decimal arithmetic: `angrad × 180 / π`, rounded to 34 significant digits as `/` rounds.

Example: `Math::toDegrees(1)` gives `57.29577951308232087679815481410517`.

Null first argument: fails. Effects: none. Streams: no.

### `toRadians`

```lina
toRadians(angdeg: Number): Number
```

Converts degrees to radians, in decimal arithmetic: `angdeg × π / 180`, rounded to 34 significant digits as `/` rounds.

Example: `Math::toRadians(180)` gives `3.141592653589793238462643383279503`.

Null first argument: fails. Effects: none. Streams: no.

### `E`

```lina
E: Number
```

Euler's number e, the base of the natural logarithm, to 34 significant digits, the precision of `/`.

Example: `Math::E` gives `2.718281828459045235360287471352662`.

Kind: constant.

### `PI`

```lina
PI: Number
```

π, the ratio of a circle's circumference to its diameter, to 34 significant digits, the precision of `/`.

Example: `Math::PI` gives `3.141592653589793238462643383279503`.

Kind: constant.

## `lina::util::Timer`

4 functions.

### `currentMilliseconds`

```lina
currentMilliseconds(): Number
```

Milliseconds since the Unix epoch, read from the system clock.

Example: `Timer::currentMilliseconds() > 0`.

Null first argument: none. Effects: clock. Streams: no.

### `duration`

```lina
duration(valueToMeasure: () -> T): {time: Number, result: T}
```

Calls the function and reports its result and how many milliseconds it took.

Example: `Timer::duration(() -> sum([19.99, 5.01])).result`.

Null first argument: fails. Effects: clock. Streams: no.

### `time`

```lina
time(valueToMeasure: () -> T): {start: DateTime, result: T, end: DateTime}
```

Calls the function and reports its result with the times it started and ended.

Example: `Timer::time(() -> upper("lina")).result`.

Null first argument: fails. Effects: clock. Streams: no.

### `toMilliseconds`

```lina
toMilliseconds(date: DateTime): Number
```

Milliseconds since the Unix epoch for a date-time, rounded down. A LocalDateTime fails with `TypeMismatch`, since it names no instant: give it a zone first, `t >> "Europe/Berlin"`.

Example: `Timer::toMilliseconds(|2024-03-15T00:00:00Z|)` gives `1710460800000 as Number {unit: "milliseconds"}`.

Null first argument: fails. Effects: none. Streams: no.

## `lina::util::Tree`

9 functions.

### `asExpressionString`

```lina
asExpressionString(path: Path): String
```

The selector expression for a path, such as `.order.lines[0].@sku`; a key that is no identifier is quoted, as in `."unit price"`, and a namespace is written as its prefix, as in `.inv#total`.

Example: `Tree::asExpressionString([{kind: "Object", selector: "order", namespace: null}, {kind: "Array", selector: 1, namespace: null}])` gives `".order[1]"`.

Null first argument: fails. Effects: none. Streams: no.

### `filterArrayLeafs`

```lina
filterArrayLeafs(value: Any, criteria: (value: Any, path: Path) -> Boolean): Any
```

Removes array items whose leaf value fails the criteria.

Example: `Tree::filterArrayLeafs({prices: [5, 0, 12]}, (v, p) -> v != 0)` gives `{prices: [5, 12]}`.

Null first argument: accepts. Effects: none. Streams: no.

### `filterObjectLeafs`

```lina
filterObjectLeafs(value: Any, criteria: (value: Any, path: Path) -> Boolean): Any
```

Removes object entries and attributes whose leaf value fails the criteria.

Example: `Tree::filterObjectLeafs({sku: "A1", note: ""}, (v, p) -> v != "")` gives `{sku: "A1"}`.

Null first argument: accepts. Effects: none. Streams: no.

### `filterTree`

```lina
filterTree(value: Any, criteria: (value: Any, path: Path) -> Boolean): Any
```

Removes every node, container or leaf, for which the criteria is false. The root always stays.

Example: `Tree::filterTree({sku: "A1", qty: 0, tags: ["new"]}, (v, p) -> v != 0)` gives `{sku: "A1", tags: ["new"]}`.

Null first argument: accepts. Effects: none. Streams: no.

### `isArrayType`

```lina
isArrayType(path: Path): Boolean
```

True when the path ends at an array item.

Example: `Tree::isArrayType([{kind: "Object", selector: "lines", namespace: null}, {kind: "Array", selector: 0, namespace: null}])` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isAttributeType`

```lina
isAttributeType(path: Path): Boolean
```

True when the path ends at an attribute.

Example: `Tree::isAttributeType([{kind: "Object", selector: "price", namespace: null}, {kind: "Attribute", selector: "currency", namespace: null}])` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `isObjectType`

```lina
isObjectType(path: Path): Boolean
```

True when the path ends at an object entry.

Example: `Tree::isObjectType([{kind: "Object", selector: "sku", namespace: null}])` gives `true`.

Null first argument: fails. Effects: none. Streams: no.

### `mapLeafValues`

```lina
mapLeafValues(value: Any, callback: (value: Any, path: Path) -> Any): Any
```

Maps every leaf value, including attribute values, keeping the structure.

Example: `Tree::mapLeafValues({sku: "a1", tags: ["new"]}, (v, p) -> upper(v))` gives `{sku: "A1", tags: ["NEW"]}`.

Null first argument: accepts. Effects: none. Streams: no.

### `nodeExists`

```lina
nodeExists(value: Any, criteria: (value: Any, path: Path) -> Boolean): Boolean
```

True when the criteria holds for some node below the root, or for a scalar root.

Example: `Tree::nodeExists({order: {status: "paid"}}, (v, p) -> v == "paid")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

## `lina::util::Validate`

8 functions.

### `isEmail`

```lina
isEmail(text: String | Null): Boolean
```

True when `text` is a valid email address (`local@domain.tld`). Returns `false` for `null` or blank text.

Example: `Validate::isEmail("ada@example.org")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isIpv4`

```lina
isIpv4(text: String | Null): Boolean
```

True when `text` is a dotted-quad IPv4 address with four octets from `0` to `255` and no leading zeros.

Example: `Validate::isIpv4("192.168.1.42")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isJson`

```lina
isJson(text: String | Null): Boolean
```

True when `text` is a valid RFC 8259 JSON document.

Example: `Validate::isJson("{\"id\":1,\"ok\":true}")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isLuhn`

```lina
isLuhn(text: String | Null): Boolean
```

True when `text` passes the Luhn checksum (12 to 19 ASCII digits; spaces and hyphens are ignored).

Example: `Validate::isLuhn("4532 0151 1283 0366")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isPhoneE164`

```lina
isPhoneE164(text: String | Null): Boolean
```

True when `text` matches E.164 international phone format (`+` followed by 7 to 15 digits, starting with 1-9).

Example: `Validate::isPhoneE164("+4315550199")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isUrl`

```lina
isUrl(text: String | Null): Boolean
```

True when `text` is a valid `http` or `https` URL with a non-empty host.

Example: `Validate::isUrl("https://lina.example/orders?page=1")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `isUuid`

```lina
isUuid(text: String | Null): Boolean
```

True when `text` is a canonical 36-character UUID (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`), case-insensitively.

Example: `Validate::isUuid("550e8400-e29b-41d4-a716-446655440000")` gives `true`.

Null first argument: accepts. Effects: none. Streams: no.

### `missingFields`

```lina
missingFields(object: Object | Null, required: Array<String>): Array<String>
```

The names in `required` that are missing from `object` or whose value is `null`, in the order listed. For a `null` object, every required name is returned.

Example: `Validate::missingFields({id: "A1", email: null}, ["id", "email", "total"])` gives `["email", "total"]`.

Null first argument: accepts. Effects: none. Streams: no.

## `lina::util::Values`

9 functions.

### `attr`

```lina
attr(name: String): PathElement
attr(namespace: Namespace | Null, name: String): PathElement
```

A path element selecting an attribute.

Example: `Values::attr("currency")` gives `{kind: "Attribute", namespace: null, selector: "currency"}`.

Null first argument: fails. Effects: none. Streams: no.

### `field`

```lina
field(name: String): PathElement
field(namespace: Namespace | Null, name: String): PathElement
```

A path element selecting an object entry.

Example: `Values::field("price")` gives `{kind: "Object", namespace: null, selector: "price"}`.

Null first argument: fails. Effects: none. Streams: no.

### `index`

```lina
index(index: Number): PathElement
```

A path element selecting an array item; the index is a whole number, negative counting from the end.

Example: `Values::index(2)` gives `{kind: "Array", namespace: null, selector: 2}`.

Null first argument: fails. Effects: none. Streams: no.

### `mask`

```lina
mask(value: Any, selector: String | Number | PathElement): (newValue: Any | (oldValue: Any, path: Path) -> Any) -> Any
```

Replaces every leaf whose last path element matches the selector: `value mask selector with newValue`. A Key selects the field of its name; an index that is no whole number, and any other selector, fail.

Example: `Values::mask({card: "4111 1111", name: "Ana"}, "card") with "****"` gives `{card: "****", name: "Ana"}`.

Null first argument: accepts. Effects: none. Streams: no.

### `maskFields`

```lina
maskFields(value: Any, fields: Array<String>, replacement: Any = "***"): Any
```

Recursively masks every object entry at any depth whose key name is listed in `fields`. `replacement` may be a literal value (default `"***"`) or a function `(oldValue) -> newValue`.

Example: `Values::maskFields({user: "Ada", auth: {password: "s3cr3t", token: "abc"}}, ["password", "token"])` gives `{user: "Ada", auth: {password: "***", token: "***"}}`.

Null first argument: accepts. Effects: none. Streams: no.

### `maskFirst`

```lina
maskFirst(text: String, keep: Number, maskChar: String = "*"): String
maskFirst(text: Null, keep: Number, maskChar: String = "*"): Null
```

Keeps the first `keep` characters of `text` and masks every remaining character with `maskChar`.

Example: `Values::maskFirst("secret123", 2)` gives `"se*******"`.

Null first argument: propagates. Effects: none. Streams: no.

### `maskLast`

```lina
maskLast(text: String, keep: Number, maskChar: String = "*"): String
maskLast(text: Null, keep: Number, maskChar: String = "*"): Null
```

Keeps the last `keep` characters of `text` and masks every preceding character with `maskChar`.

Example: `Values::maskLast("4111111111114242", 4)` gives `"************4242"`.

Null first argument: propagates. Effects: none. Streams: no.

### `maskMiddle`

```lina
maskMiddle(text: String, keepStart: Number, keepEnd: Number, maskChar: String = "*"): String
maskMiddle(text: Null, keepStart: Number, keepEnd: Number, maskChar: String = "*"): Null
```

Keeps `keepStart` leading and `keepEnd` trailing characters of `text` and masks everything between them with `maskChar`.

Example: `Values::maskMiddle("ada@example.com", 2, 4)` gives `"ad*********.com"`.

Null first argument: propagates. Effects: none. Streams: no.

### `update`

```lina
update(value: Object | Array | Null, path: String | Number | PathElement | Array<String | Number | PathElement>): (newValue: Any | (oldValue: Any, index: Number) -> Any) -> Any
```

Replaces the value at a path: `value update path with newValue`. A negative index counts from the end; a field step replaces every entry of that name and applies to each item of an array; a field or index that is not there leaves the value unchanged. A Key selects the field of its name; an index that is no whole number, and any other selector, fail.

Example: `Values::update({sku: "A1", qty: 1}, "qty") with 3` gives `{sku: "A1", qty: 3}`.

Null first argument: accepts. Effects: none. Streams: no.
