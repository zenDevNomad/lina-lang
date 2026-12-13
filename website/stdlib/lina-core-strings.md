---
module: lina::core::Strings
---

The module works on text: padding and wrapping, slicing, splitting,
character tests, case conversion and English inflection.

Functions count text in characters (Unicode scalar values), and the
functions that take a callback hand it one character at a time. A letter
with an accent, such as `é` or `ü`, is one character when it is written as
a single character, and so is a character of most scripts, such as `東`,
and an emoji: `"😀"` has the length 1. An accent written as a separate
combining mark counts as its own character.

Indexes, counts and sizes are whole numbers: a fractional one, such as
`first("abc", 1.5)`, is an error rather than being rounded.

Numbers, booleans and dates given where text is expected are written as
text first, so `reverse(123)` gives `"321"`. Most functions return `null`
for a `null` text.

# Functions

## `appendIfMissing`

Returns the text with `suffix` added at the end, unless the text already
ends with it. The comparison is exact and case-sensitive, so `"report.CSV"`
gets a second extension. An empty suffix leaves the text as it is.

A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to complete. |
| `suffix` | The text that must end it. |

### Examples

The extension is added only to the file name that lacks it.

```lina
["report", "summary.csv"] map (name) -> appendIfMissing(name, ".csv")
```

```json output
[
  "report.csv",
  "summary.csv"
]
```

The comparison is case-sensitive.

```lina
appendIfMissing("report.CSV", ".csv")
```

```json output
"report.CSV.csv"
```

A number must be written as text first.

```lina
appendIfMissing(19 as String, "%")
```

```json output
"19%"
```

## `camelize`

Returns the text in camel case. Each run of underscores is removed and the
character after it is upper-cased; then the first character is
lower-cased. The other characters keep their case, so `"Order_ID"` becomes
`"orderID"`. Underscores at the start or end disappear.

Only underscores separate words: spaces and dashes are kept as they are.
Accented letters are upper- and lower-cased like other letters. A `null`
text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text with words separated by underscores. |

### Examples

A field name in snake case becomes camel case.

```lina
camelize("invoice_due_date")
```

```json output
"invoiceDueDate"
```

The rest of each word keeps its case, and surrounding underscores are dropped.

```lina
[camelize("Order_ID"), camelize("__line_total_")]
```

```json output
[
  "orderID",
  "lineTotal"
]
```

Accented letters change case too.

```lina
camelize("über_größe")
```

```json output
"überGröße"
```

## `capitalize`

Returns the text as capitalized words separated by spaces. The text is
first split into lower-case words as `underscore` does: at underscores,
dashes, whitespace and camel-case boundaries. Then the first letter of
each word is upper-cased.

A `null` text gives `null`, and empty text gives empty text.

Letters of every script count as letters, so `capitalize("müller")` is
`"Müller"` and `capitalize("élan vital")` is `"Élan Vital"`. An apostrophe
inside a word does not end it: `"it's"` becomes `"It's"`. A first letter
whose capital is two letters takes the title case: `capitalize("ßtraße")`
is `"Sstraße"`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to turn into words. |

### Examples

A camel-case field name becomes a label.

```lina
capitalize("shippingAddress")
```

```json output
"Shipping Address"
```

Underscores, dashes and upper-case abbreviations all separate words; the
abbreviation is lower-cased first.

```lina
["invoice_due_date", "order-date", "ORDER_ID"] map (key) -> capitalize(key)
```

```json output
[
  "Invoice Due Date",
  "Order Date",
  "Order Id"
]
```

## `charCode`

Returns the Unicode code point of the first character of the text, as a
number. For an emoji it returns the full code point; `charCodeAt` reads
the character at any position.

Empty text is an error. A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text whose first character is read. |

### Examples

The code point of the first letter.

```lina
charCode("Lina")
```

```json output
76
```

Accented letters and emoji give their full code point.

```lina
[charCode("Émile"), charCode("😀")]
```

```json output
[
  201,
  128512
]
```

Empty text has no first character.

```lina
charCode("")
```

```text error
error[LR001]: the text is empty, so it has no first character
```

## `charCodeAt`

Returns the code point of the character at `position`, as a number.
Positions start at 0; a negative position counts from the end, so `-1` is
the last character. A position outside the text, or a fractional one, is
an error. An emoji is one character and gives its whole code point. A
`null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `content` | The text to read. |
| `position` | The index of the character, from 0; negative counts from the end. |

### Examples

The unit at index 1.

```lina
charCodeAt("Lina", 1)
```

```json output
105
```

A negative position counts from the end; here it reads the check digit.

```lina
charCodeAt("SKU-4711-9", -1)
```

```json output
57
```

An emoji takes one position and gives its whole code point.

```lina
[charCodeAt("a😀b", 1), charCodeAt("a😀b", 2)]
```

```json output
[
  128512,
  98
]
```

## `collapse`

Splits the text into runs of the same character and returns them as an
array of strings, in order. Characters are compared exactly, so `"a"` and
`"A"` form separate runs.

Empty text gives an array with one empty string. A `null` text gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to split. |

### Examples

Repeated characters stay together.

```lina
collapse("aaabccc")
```

```json output
[
  "aaa",
  "b",
  "ccc"
]
```

The runs can be measured, for example to find repeated digits in a code.

```lina
collapse("A1100022") map (run) -> sizeOf(run)
```

```json output
[
  1,
  2,
  3,
  2
]
```

Empty text has no runs.

```lina
collapse("")
```

```json output
[]
```

## `countCharactersBy`

Returns the number of characters for which `predicate` returns `true`. The
predicate receives each character as a one-character string. It must
return a Boolean; the string `"true"` is not one and fails.

The predicate takes one parameter. An emoji is passed as one character. A
`null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text whose characters are counted. |
| `predicate` | The test for each character. |

### Examples

Count the digits in a SKU.

```lina
countCharactersBy("A1B22C", (c) -> isNumeric(c))
```

```json output
3
```

Letters with umlauts and `ß` are letters.

```lina
countCharactersBy("Grüße, Jörg!", (c) -> isAlpha(c))
```

```json output
9
```

## `countMatches`

Returns the number of non-overlapping occurrences of `pattern` in the
text. A string pattern is matched literally and case-sensitively; a regex
pattern counts its matches. Matches are counted from the left, so `"aa"`
occurs twice in `"aaaaa"`, not four times.

An empty string pattern counts the characters of the text. A `null` text
gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to search. |
| `pattern` | The string or regex to count. |

### Examples

Count a word.

```lina
countMatches("to be or not to be", "be")
```

```json output
2
```

With a regex, count the numbers in a list of quantities.

```lina
countMatches("A1-B22-C333", /\d+/)
```

```json output
3
```

Occurrences do not overlap.

```lina
countMatches("aaaaa", "aa")
```

```json output
2
```

## `dasherize`

Returns the text in lower case with its words separated by dashes. It
splits words exactly as `underscore` does, at underscores, dashes,
whitespace and camel-case boundaries, and joins them with `-` instead of
`_`.

Camel-case boundaries are found between letters of any script. A `null`
text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to convert. |

### Examples

A camel-case name becomes a URL slug.

```lina
dasherize("orderLineId")
```

```json output
"order-line-id"
```

An upper-case abbreviation stays one word, and spaces become dashes.

```lina
dasherize("HTTPServer status")
```

```json output
"http-server-status"
```

## `everyCharacter`

Returns `true` when `condition` returns `true` for every character of the
text, and `false` as soon as one character fails. The condition receives
each character as a one-character string and takes one parameter.

Empty text and `null` both give `true`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |
| `condition` | The test for each character. |

### Examples

Check that a postal code has only digits.

```lina
everyCharacter("4711", (c) -> isNumeric(c))
```

```json output
true
```

One failing character is enough.

```lina
everyCharacter("SKU-42", (c) -> isAlphanumeric(c))
```

```json output
false
```

Empty text passes any condition.

```lina
everyCharacter("", (c) -> false)
```

```json output
true
```

## `first`

Returns the first `amount` characters of the text, or the whole text when
it is shorter. Zero or a negative amount gives empty text, and a
fractional amount is an error.

The count is in characters, so an emoji takes one. A `null` text gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to take from. |
| `amount` | The number of characters to keep. |

### Examples

Take the country prefix of an IBAN.

```lina
first("DE89370400440532013000", 2)
```

```json output
"DE"
```

A text shorter than `amount` is returned whole.

```lina
first("EUR", 10)
```

```json output
"EUR"
```

An emoji counts as one character.

```lina
first("😀 sale", 2)
```

```json output
"😀 "
```

## `fromCharCode`

Returns the character for a Unicode code point, as a one-character string.
It is the inverse of `charCode` and accepts any code point from 0 to
1114111 (`0x10FFFF`). A fractional code is an error.

A code outside that range is an error, and so is a surrogate code point,
between 55296 and 57343, which is not a character on its own. A `null`
code gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `charCode` | The code point. |

### Examples

An ASCII code.

```lina
fromCharCode(76)
```

```json output
"L"
```

Code points outside ASCII, including emoji.

```lina
[fromCharCode(233), fromCharCode(8364), fromCharCode(128230)]
```

```json output
[
  "é",
  "€",
  "📦"
]
```

A negative code is not a code point.

```lina
fromCharCode(-1)
```

```text error
error[LR001]: -1 is not a Unicode code point
```

## `hammingDistance`

Returns the number of positions at which two texts of the same length
have different characters. When the lengths differ, it returns `null`.
Characters are compared exactly, so case matters.

Both texts must be strings: `null` for either one is an error. Lengths are
measured in characters, so an emoji is one position.

### Parameters

| Name | Description |
| --- | --- |
| `a` | The first text. |
| `b` | The second text. |

### Examples

Two words that differ in three places.

```lina
hammingDistance("parcel", "pardon")
```

```json output
3
```

Texts of different lengths have no Hamming distance.

```lina
hammingDistance("A1B2", "A1B23")
```

```json output
null
```

An accented letter differs from the plain one.

```lina
hammingDistance("café", "cafe")
```

```json output
1
```

## `isAlpha`

Returns `true` when the text is not empty and every character is a
letter. Letters of every script count, such as `ü`, `ß`, `東` or `ж`.
Spaces, digits, punctuation and combining accents do not, and neither do
emoji.

Empty text and `null` give `false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |

### Examples

A name with only letters.

```lina
isAlpha("Lina")
```

```json output
true
```

Letters outside ASCII count; a space does not.

```lina
[isAlpha("Müller"), isAlpha("東京"), isAlpha("Jean Luc")]
```

```json output
[
  true,
  true,
  false
]
```

Empty text has no letters.

```lina
isAlpha("")
```

```json output
false
```

## `isAlphanumeric`

Returns `true` when the text is not empty and every character is a letter
or a decimal digit. Letters and digits of every script count. Spaces,
dashes and other punctuation do not.

Empty text and `null` give `false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |

### Examples

An order reference with letters and digits.

```lina
isAlphanumeric("Order42")
```

```json output
true
```

A dash fails the test; an `ß` passes.

```lina
[isAlphanumeric("SKU-42"), isAlphanumeric("Straße42")]
```

```json output
[
  false,
  true
]
```

## `isLowerCase`

Returns `true` when the text is not empty and every character is a
lower-case letter. Spaces, digits and punctuation are not lower case, so
`"order 1"` fails. Letters of scripts without case, such as Chinese or
Japanese, are not lower case either.

Accented lower-case letters and `ß` pass. Empty text and `null` give
`false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |

### Examples

A status in lower case.

```lina
isLowerCase("shipped")
```

```json output
true
```

Accented letters count; a space or a digit fails the test.

```lina
[isLowerCase("straße"), isLowerCase("order 1")]
```

```json output
[
  true,
  false
]
```

Letters without case are neither lower nor upper case.

```lina
[isLowerCase("東京"), isUpperCase("東京")]
```

```json output
[
  false,
  false
]
```

## `isNumeric`

Returns `true` when the text is not empty and every character is a decimal
digit. Signs, decimal points and spaces are not digits, so `"12.5"` and
`"-3"` give `false`. Use it to test for whole numbers without a sign, not
to test whether text parses as a number.

Decimal digits of other scripts count too, such as the Arabic-Indic `٣` or
the full-width `１`; superscripts such as `²` do not. Empty text and `null`
give `false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |

### Examples

A year.

```lina
isNumeric("2024")
```

```json output
true
```

A decimal point or a sign fails the test.

```lina
["12.5", "-3", "0042"] map (s) -> isNumeric(s)
```

```json output
[
  false,
  false,
  true
]
```

Digits of other scripts count.

```lina
isNumeric("٣٤")
```

```json output
true
```

## `isUpperCase`

Returns `true` when the text is not empty and every character is an
upper-case letter. Spaces, digits and punctuation are not upper case, so
`"EUR-1"` fails. Letters of scripts without case are not upper case
either.

Accented capitals such as `Ä` pass. Empty text and `null` give `false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |

### Examples

A currency code.

```lina
isUpperCase("EUR")
```

```json output
true
```

Accented capitals count; a dash or digit fails the test.

```lina
[isUpperCase("ÄÖÜ"), isUpperCase("EUR-1")]
```

```json output
[
  true,
  false
]
```

## `isWhitespace`

Returns `true` when every character is whitespace: spaces, tabs, line
breaks and the other Unicode space characters, such as the ideographic
space. Non-breaking spaces (U+00A0, U+2007, U+202F) are not whitespace.

Empty text gives `true`; `null` gives `false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |

### Examples

Spaces and a tab.

```lina
isWhitespace("  \t ")
```

```json output
true
```

Empty text counts as blank, `null` does not.

```lina
[isWhitespace(""), isWhitespace(null)]
```

```json output
[
  true,
  false
]
```

A non-breaking space is not whitespace.

```lina
isWhitespace(" ")
```

```json output
false
```

## `last`

Returns the last `amount` characters of the text, or the whole text when
it is shorter. Zero or a negative amount gives empty text, and a
fractional amount is an error.

The count is in characters, so an emoji takes one. A `null` text gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to take from. |
| `amount` | The number of characters to keep. |

### Examples

The number part of an order reference.

```lina
last("ORD-1042", 4)
```

```json output
"1042"
```

Mask a card number except for its last four digits.

```lina
"**** " ++ last("4111111111111111", 4)
```

```json output
"**** 1111"
```

A fractional amount is an error.

```lina
last("customer", 2.1)
```

```text error
error[LR001]: the amount must be a whole number, got 2.1
```

## `leftPad`

Returns the text with `padText` put in front of it once for every
character it is shorter than `size`. Without `padText`, it pads with
spaces. Text already `size` characters long or longer is returned
unchanged; it is never cut.

The pad text is repeated per missing character, not cut to fit, so a pad
text of two characters makes the result longer than `size`. An empty pad
text leaves the text as it is. Lengths are counted in characters, so an
emoji counts as one, and a fractional `size` is an error. A `null` text
gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to pad. |
| `size` | The length to reach. |
| `padText` | The text to put in front for each missing character. Defaults to a space. |

### Examples

Zero-pad an invoice number to six digits.

```lina
leftPad("42", 6, "0")
```

```json output
"000042"
```

Without a pad text, the text is padded with spaces. A longer text is not cut.

```lina
[leftPad("42", 6), leftPad("1234567", 6, "0")]
```

```json output
[
  "    42",
  "1234567"
]
```

A pad text of several characters is repeated once per missing character.

```lina
leftPad("42", 5, "ab")
```

```json output
"ababab42"
```

## `levenshteinDistance`

Returns the edit distance between two texts: the smallest number of
single-character insertions, deletions and substitutions that turn `a`
into `b`. Equal texts have the distance 0. Characters are compared
exactly, so case matters.

Both texts must be strings: `null` for either one is an error. An emoji is
one character.

### Parameters

| Name | Description |
| --- | --- |
| `a` | The first text. |
| `b` | The second text. |

### Examples

One inserted letter.

```lina
levenshteinDistance("color", "colour")
```

```json output
1
```

Find the closest known city for a misspelled one.

```lina
["Vienna", "Venice", "Verona"] minBy (city) -> levenshteinDistance(city, "Viena")
```

```json output
"Vienna"
```

The distance to empty text is the length.

```lina
levenshteinDistance("", "SKU")
```

```json output
3
```

## `lines`

Splits the text into lines and returns them as an array. A line ends at
`\n`, `\r\n` or `\r`; the line breaks are not part of the result. Empty
lines in the middle and at the start are kept, but empty lines at the end
are dropped.

Empty text gives no lines. Other line separators,
such as U+2028, do not split. A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to split. |

### Examples

Windows and Unix line breaks may be mixed.

```lina
lines("sku\r\nA1\nB2")
```

```json output
[
  "sku",
  "A1",
  "B2"
]
```

A blank line in the middle is kept; trailing blank lines are dropped.

```lina
lines("A1\n\nB2\n\n")
```

```json output
[
  "A1",
  "",
  "B2"
]
```

## `mapString`

Returns the text with each character replaced by the result of `mapper`.
The mapper receives the character, as a one-character string, and its
index from 0. Its results are joined, and an empty string removes the
character. A result that is not text, such as a number, is an error: write
it as text with `"$(n)"` or `as String`.

A mapper that does not need the index may take the character alone:
`(c) -> upper(c)`. An emoji is passed as one character. A `null` text
gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to map. |
| `mapper` | The function that gives the replacement for each character. |

### Examples

Upper-case every other character.

```lina
mapString("a1b2", (c, i) -> if (isEven(i)) upper(c) else c)
```

```json output
"A1B2"
```

Mask all digits of a phone number except the last two.

```lina
var phone = "+43 660 1234567"
---
mapString(phone, (c, i) -> if (isNumeric(c) && i < sizeOf(phone) - 2) "x" else c)
```

```json output
"+xx xxx xxxxx67"
```

An empty result removes the character.

```lina
mapString("12-34-56", (c, i) -> if (c == "-") "" else c)
```

```json output
"123456"
```

## `ordinalize`

Returns the number with its English ordinal suffix: `st`, `nd`, `rd` or
`th`. Numbers ending in 11, 12 and 13 take `th`. A negative number takes
the suffix of its digits (`-1st`, `-2nd`, `-11th`). Any whole number is
written out exactly, however large (`ordinalize(1e21)` is
`"1000000000000000000000th"`); a number with a fraction, such as `2.5`, is
an error. Text is not a number: write `"3" as Number`.

A `null` number gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `num` | The number to write as an ordinal. |

### Examples

The ordinal of 23.

```lina
ordinalize(23)
```

```json output
"23rd"
```

The teens take `th`.

```lina
[1, 2, 3, 4, 11, 12, 13, 21, 112] map (n) -> ordinalize(n)
```

```json output
[
  "1st",
  "2nd",
  "3rd",
  "4th",
  "11th",
  "12th",
  "13th",
  "21st",
  "112th"
]
```

A number with a fraction has no ordinal.

```lina
ordinalize(2.7)
```

```text error
`ordinalize` takes a whole number, got 2.7
```

## `pluralize`

Returns the English plural of the last word of the text. It knows the
regular suffixes (`address` to `addresses`, `category` to `categories`, `knife` to
`knives`), common irregular nouns (`person` to `people`, `child` to
`children`) and nouns without a plural (`fish`, `sheep`, `information`).
Only the end of the text changes, so a phrase or a snake-case name keeps
its other words.

The last word is the run of letters at the end of the text, after any
trailing whitespace, which is kept; in a camel-case name it starts at the
last capital (`salesPerson` gives `salesPeople`). The result keeps the
word's case: a word in capitals stays in capitals (`"BOX"` gives `"BOXES"`,
`"CHILD"` gives `"CHILDREN"`), and a capital first letter stays capital.
Words outside English are treated by the same rules. Text that does not
end in a letter, and empty text, stay as they are; a `null` text gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The word or phrase to make plural. |

### Examples

A regular plural.

```lina
pluralize("address")
```

```json output
"addresses"
```

Irregular nouns and nouns without a plural.

```lina
["person", "child", "fish", "category", "status"] map (w) -> pluralize(w)
```

```json output
[
  "people",
  "children",
  "fish",
  "categories",
  "statuses"
]
```

Only the last word changes.

```lina
[pluralize("line item"), pluralize("shipping_address")]
```

```json output
[
  "line items",
  "shipping_addresses"
]
```

## `prependIfMissing`

Returns the text with `prefix` added at the start, unless the text already
starts with it. The comparison is exact and case-sensitive. An empty
prefix leaves the text as it is.

A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to complete. |
| `prefix` | The text that must start it. |

### Examples

Order numbers with and without their prefix end up the same.

```lina
["1042", "ORD-1043"] map (id) -> prependIfMissing(id, "ORD-")
```

```json output
[
  "ORD-1042",
  "ORD-1043"
]
```

The comparison is case-sensitive.

```lina
prependIfMissing("ord-1042", "ORD-")
```

```json output
"ORD-ord-1042"
```

## `remove`

Returns the text with every occurrence of `toRemove` removed. The text to
remove is matched literally and case-sensitively, from the left, without
overlaps. An empty `toRemove` leaves the text as it is.

A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to clean. |
| `toRemove` | The text to remove. |

### Examples

Remove the dashes from a bank sort code.

```lina
remove("12-34-56", "-")
```

```json output
"123456"
```

Matching is case-sensitive.

```lina
remove("Net 30 NET", "NET")
```

```json output
"Net 30 "
```

## `repeat`

Returns the text repeated `times` times, joined without a separator. Zero
or a negative number gives empty text, and a fractional number is an
error.

A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to repeat. |
| `times` | How many copies to join. |

### Examples

Three copies.

```lina
repeat("ab", 3)
```

```json output
"ababab"
```

Build a separator line for a text report.

```lina
repeat("=", 12)
```

```json output
"============"
```

Zero or a negative count gives empty text.

```lina
[repeat("ab", 0), repeat("ab", -2)]
```

```json output
[
  "",
  ""
]
```

## `replaceAll`

Returns the text with every occurrence of `target` replaced by
`replacement`. Both are taken literally: `.` matches a dot, and `$` in the
replacement is a plain dollar sign. Occurrences are found from the left
and do not overlap.

An empty `target` matches between every two characters and at both ends,
so the replacement is put around each character. A `null` text gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to change. |
| `target` | The text to find. |
| `replacement` | The text to put in its place. |

### Examples

A dot is not a pattern.

```lina
replaceAll("1.299.00", ".", ",")
```

```json output
"1,299,00"
```

Replace a letter outside ASCII.

```lina
replaceAll("Straße", "ß", "ss")
```

```json output
"Strasse"
```

Occurrences do not overlap.

```lina
replaceAll("aaa", "aa", "b")
```

```json output
"ba"
```

## `reverse`

Returns the text with its characters in reverse order. Precomposed
accented letters such as `ñ` stay intact.

Reversal works on characters: an emoji stays whole, and a combining accent
moves onto the letter that preceded it in the original. A `null` text
gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to reverse. |

### Examples

A palindrome check.

```lina
reverse("stressed")
```

```json output
"desserts"
```

Accented letters written as one character stay intact.

```lina
reverse("Señor")
```

```json output
"roñeS"
```

## `rightPad`

Returns the text with the pad text appended once for every character it is
shorter than `size`. Without a pad text, it pads with spaces. Text already
`size` characters long or longer is returned unchanged; it is never cut.

The pad text is repeated per missing character, not cut to fit, so a pad
text of two characters makes the result longer than `size`. An empty pad
text leaves the text as it is. Lengths are counted in characters. A
`null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to pad. |
| `size` | The length to reach. |
| `padChar` | The text to append for each missing character. Defaults to a space. |
| `padText` | The name of `padChar` in the overload for a `null` text. |

### Examples

Fill a column with dots.

```lina
rightPad("A1", 5, ".")
```

```json output
"A1..."
```

Build fixed-width lines for a flat file.

```json input
[
  { "sku": "A1", "qty": 2 },
  { "sku": "B220", "qty": 15 }
]
```

```lina
output text/plain
---
(payload map (line) -> rightPad(line.sku, 6) ++ leftPad(line.qty as String, 4, "0")) joinBy "\n"
```

```text output
A1    0002
B220  0015
```

A pad text of several characters is repeated once per missing character.

```lina
rightPad("A1", 5, "-=")
```

```json output
"A1-=-=-="
```

## `singularize`

Returns the English singular of the last word of the text. It is the
inverse of `pluralize` and uses the same knowledge: regular suffixes
(`addresses` to `address`, `categories` to `category`, `knives` to `knife`),
irregular nouns (`people` to `person`) and nouns without a plural.
Only the end of the text changes.

The last word and its case are found as for `pluralize`: `"ORDERS"` gives
`"ORDER"`. A word that does not look plural is usually returned as it is.
Empty text stays empty; a `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The word or phrase to make singular. |

### Examples

A regular plural ending in `-ies`.

```lina
singularize("categories")
```

```json output
"category"
```

Irregular nouns and `-es` plurals.

```lina
["people", "children", "addresses", "statuses", "analyses"] map (w) -> singularize(w)
```

```json output
[
  "person",
  "child",
  "address",
  "status",
  "analysis"
]
```

A singular word stays as it is.

```lina
singularize("order")
```

```json output
"order"
```

## `someCharacter`

Returns `true` as soon as `condition` returns `true` for a character, and
`false` when it holds for none. The condition receives each character as a
one-character string and takes one parameter.

Empty text and `null` both give `false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |
| `condition` | The test for each character. |

### Examples

Does a password contain a space?

```lina
someCharacter("pass word", (c) -> c == " ")
```

```json output
true
```

Check that a password has at least one digit.

```lina
someCharacter("secret", (c) -> isNumeric(c))
```

```json output
false
```

Empty text has no character that passes.

```lina
someCharacter("", (c) -> true)
```

```json output
false
```

## `substring`

Returns the characters from index `from` up to, but not including, index
`until`. Indexes start at 0. Out-of-range indexes are clamped: a negative
`from` counts as 0 and an `until` past the end as the length. When `from`
is not before `until`, the result is empty text.

Fractional indexes are an error. Indexes count characters, so an emoji
takes one. A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to cut. |
| `from` | The index of the first character, from 0. |
| `until` | The index after the last character. |

### Examples

The number part of an order reference.

```lina
substring("ORD-1042", 4, 8)
```

```json output
"1042"
```

Indexes outside the text are clamped.

```lina
[substring("ORD-1042", 4, 100), substring("ORD-1042", -3, 3)]
```

```json output
[
  "1042",
  "ORD"
]
```

When `from` is not before `until`, the result is empty.

```lina
substring("ORD-1042", 6, 2)
```

```json output
""
```

## `substringAfter`

Returns the text after the first occurrence of `separator`. When the
separator does not occur, it returns empty text. With an empty separator,
it returns the whole text. The search is case-sensitive.

A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to search. |
| `separator` | The text after which the result starts. |

### Examples

The domain of an e-mail address.

```lina
substringAfter("user@shop.example", "@")
```

```json output
"shop.example"
```

Only the first occurrence counts.

```lina
substringAfter("2024-03-15", "-")
```

```json output
"03-15"
```

A missing separator gives empty text.

```lina
substringAfter("invoice", "#")
```

```json output
""
```

## `substringAfterLast`

Returns the text after the last occurrence of `separator`. When the
separator does not occur, or is empty, it returns empty text. The search
is case-sensitive.

A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to search. |
| `separator` | The text after which the result starts. |

### Examples

The extension of a file name.

```lina
substringAfterLast("archive.tar.gz", ".")
```

```json output
"gz"
```

The last segment of a path.

```lina
substringAfterLast("/api/orders/1042", "/")
```

```json output
"1042"
```

A missing separator gives empty text.

```lina
substringAfterLast("README", ".")
```

```json output
""
```

## `substringBefore`

Returns the text before the first occurrence of `separator`. When the
separator does not occur, or is empty, it returns empty text. The search
is case-sensitive.

A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to search. |
| `separator` | The text before which the result ends. |

### Examples

The user part of an e-mail address.

```lina
substringBefore("user@shop.example", "@")
```

```json output
"user"
```

Only the first occurrence counts.

```lina
substringBefore("2024-03-15", "-")
```

```json output
"2024"
```

A missing separator gives empty text, not the whole text.

```lina
substringBefore("invoice", "#")
```

```json output
""
```

## `substringBeforeLast`

Returns the text before the last occurrence of `separator`. When the
separator does not occur, it returns empty text. With an empty separator,
it returns the text without its last character. The search is
case-sensitive.

A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to search. |
| `separator` | The text before which the result ends. |

### Examples

A file name without its last extension.

```lina
substringBeforeLast("archive.tar.gz", ".")
```

```json output
"archive.tar"
```

The parent of a path.

```lina
substringBeforeLast("/api/orders/1042", "/")
```

```json output
"/api/orders"
```

A missing separator gives empty text.

```lina
substringBeforeLast("README", ".")
```

```json output
""
```

## `substringBy`

Splits the text at every character for which `predicate` returns `true`
and returns the pieces as an array. The matching characters are dropped.
The predicate receives each character, as a one-character string, and its
index from 0.

Pieces may be empty: a match at the start or the end, or two matches in a
row, give an empty string. Empty text gives an array with one empty
string. A predicate that does not need the index may take the character
alone. A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to split. |
| `predicate` | The test that marks a separator character. |

### Examples

Split at digits.

```lina
substringBy("a1b2c", (c, i) -> isNumeric(c))
```

```json output
[
  "a",
  "b",
  "c"
]
```

Split at either of two separators.

```lina
substringBy("A1,B2;C3", (c, i) -> c == "," || c == ";")
```

```json output
[
  "A1",
  "B2",
  "C3"
]
```

A separator at the start or the end gives an empty piece.

```lina
substringBy("1a2", (c, i) -> isNumeric(c))
```

```json output
[
  "",
  "a",
  ""
]
```

## `substringEvery`

Splits the text into pieces of `amount` characters and returns them as an
array. The last piece holds what is left and may be shorter. The amount
must be a whole number of at least 1; anything else is an error.

Empty text gives an empty array. The pieces are counted in characters, so
an emoji is never split. A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to split. |
| `amount` | The number of characters in each piece. |

### Examples

Pieces of three; the last one is shorter.

```lina
substringEvery("ABCDEFG", 3)
```

```json output
[
  "ABC",
  "DEF",
  "G"
]
```

Group an IBAN in blocks of four.

```lina
substringEvery("DE89370400440532013000", 4) joinBy " "
```

```json output
"DE89 3704 0044 0532 0130 00"
```

Empty text has no pieces.

```lina
substringEvery("", 4)
```

```json output
[]
```

## `underscore`

Returns the text in lower case with its words separated by underscores.
Words are split at dashes, whitespace and camel-case boundaries: between a
lower-case letter or digit and an upper-case letter, and before the last
capital of an upper-case run that is followed by a lower-case letter, so
`"HTTPServer"` becomes `"http_server"`.

Camel-case boundaries are found between letters of any script, so a
capital such as `Ö` starts a new word (`"großÄrger"` becomes
`"groß_ärger"`). Lower-casing applies to all letters, accented ones
included. A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to convert. |

### Examples

Camel case, dashes and spaces all separate words.

```lina
underscore("orderLine-ID total")
```

```json output
"order_line_id_total"
```

An upper-case run before a word stays together.

```lina
underscore("HTTPServerError")
```

```json output
"http_server_error"
```

Accented letters are lower-cased, and an accented capital starts a word too.

```lina
[underscore("ÜberWagen"), underscore("straßeÖffnung")]
```

```json output
[
  "über_wagen",
  "straße_öffnung"
]
```

## `unwrap`

Removes `wrapper` from both ends of the text when it starts and ends with
it, the two not overlapping. Otherwise it returns the text as it is, also
when the wrapper is only on one side.

The whole wrapper is removed at each end: unwrapping `"**A1**"` with `"**"`
gives `"A1"`, while `"'"` keeps its single quote and an empty wrapper
changes nothing. A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to unwrap. |
| `wrapper` | The text expected at both ends. |

### Examples

Remove single quotes.

```lina
unwrap("'A1'", "'")
```

```json output
"A1"
```

A wrapper on one side only is kept.

```lina
unwrap("'A1", "'")
```

```json output
"'A1"
```

## `withMaxSize`

Returns the text cut to at most `maxLength` characters. Shorter text is
returned unchanged, and a length of 0 gives empty text. A negative or
fractional length is an error.

Lengths count characters, so the cut never splits an emoji. A `null` text
gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to shorten. |
| `maxLength` | The largest length to keep. |

### Examples

Shorten a product name to fit a field.

```lina
withMaxSize("Lina runtime", 4)
```

```json output
"Lina"
```

Shorter text is returned unchanged.

```lina
withMaxSize("A1", 10)
```

```json output
"A1"
```

A negative length is an error.

```lina
withMaxSize("A1", -1)
```

```text error
error[LR001]: the maximum size must not be negative, got -1
```

## `words`

Splits the text at runs of whitespace and returns the words as an array.
Leading and trailing whitespace are ignored, so there are no empty words.
Text that is empty or blank gives an empty array.

Only ASCII whitespace separates words: space, tab, line feed, carriage
return, vertical tab and form feed. A non-breaking space or an ideographic
space stays inside a word. A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to split. |

### Examples

Extra spaces are ignored.

```lina
words("  fast   clean room ")
```

```json output
[
  "fast",
  "clean",
  "room"
]
```

Tabs and line breaks also separate words.

```lina
words("A1\tB2\nC3")
```

```json output
[
  "A1",
  "B2",
  "C3"
]
```

Blank text has no words.

```lina
words("   ")
```

```json output
[]
```

## `wrapIfMissing`

Returns the text with `wrapper` added at the start if it does not start
with it, and then at the end if that result does not end with it.

Empty text gets the wrapper once, and so does text that is only the
wrapper: `wrapIfMissing("/", "/")` gives `"/"`. A `null` text gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to wrap. |
| `wrapper` | The text that must start and end it. |

### Examples

Add the missing slash at the end.

```lina
wrapIfMissing("/orders", "/")
```

```json output
"/orders/"
```

Each side is completed on its own.

```lina
["orders", "/orders", "orders/", "/orders/"] map (p) -> wrapIfMissing(p, "/")
```

```json output
[
  "/orders/",
  "/orders/",
  "/orders/",
  "/orders/"
]
```

## `wrapWith`

Returns the text with `wrapper` put before and after it, whether or not
it is already there. Use `wrapIfMissing` to add only what is missing.

A `null` text gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to wrap. |
| `wrapper` | The text to put at both ends. |

### Examples

Wrap a code in asterisks.

```lina
wrapWith("A1", "*")
```

```json output
"*A1*"
```

Quote each value of a CSV-like line.

```lina
(["A1", "Blue, large", ""] map (v) -> wrapWith(v, "\"")) joinBy ","
```

```json output
"\"A1\",\"Blue, large\",\"\""
```
