---
title: Cookbook
description: Short, runnable recipes for common data transformation tasks in Lina.
sidebar:
  order: 0
  label: Overview
---

Pick the task closest to yours, then adapt its script. Each recipe shows the input, the script and the output, and most open in the [playground](/lina/playground/). If you haven't run a script yet, start with the [Quickstart](/lina/getting-started/quickstart/).

## Reshape data

- [Rename and reshape keys](/lina/cookbook/rename-and-reshape-keys/): new field names, grouped fields, renaming by a lookup table.
- [Flatten nested arrays](/lina/cookbook/flatten-nested-arrays/): one row per line item, with parent fields repeated.
- [Pivot rows and columns](/lina/cookbook/pivot/): long rows to a wide table and back.
- [Merge objects deeply](/lina/cookbook/merge-objects-deeply/): defaults plus overrides, and how `++` treats duplicate keys.
- [Fill in missing values](/lina/cookbook/default-missing-values/): defaults for missing, `null` and blank fields, or leave them out.
- [Mask sensitive fields](/lina/cookbook/mask-sensitive-fields/): hide passwords and card numbers anywhere in a document.

## Combine and summarize

- [Group and aggregate records](/lina/cookbook/group-and-aggregate/): counts, sums, averages and maxima per group.
- [Join two inputs](/lina/cookbook/join-two-inputs/): enrich records with data from a second file.
- [Deduplicate records](/lina/cookbook/deduplicate/): one record per key, the first or the latest, and listing duplicates.

## Dates and numbers

- [Filter records by a date range](/lina/cookbook/filter-by-date-range/): compare dates, take bounds from parameters, parse other date formats.
- [Format numbers and dates](/lina/cookbook/format-numbers-and-dates/): separators, decimals, percentages, locales and time zones.

## Formats

- [Convert CSV to JSON and back](/lina/cookbook/csv-to-json-and-back/): separators, headers and quoting.
- [Work with XML namespaces and attributes](/lina/cookbook/xml-namespaces-and-attributes/): read and write namespaced XML.
- [Convert YAML configuration](/lina/cookbook/convert-yaml-config/): edit YAML, flatten it into environment variables.
- [Parse lines of text into records](/lina/cookbook/parse-text-lines/): regular expressions and delimiters on plain text.

## Quality and scale

- [Validate input against a schema](/lina/cookbook/validate-against-a-schema/): JSON Schema contracts for inputs and for the script itself.
- [Write tests for a mapping](/lina/cookbook/write-tests-for-a-mapping/): `lina::Test`, `lina unit` and coverage.
- [Process large files and split output](/lina/cookbook/stream-large-files/): streaming, `lina stream-plan` and chunked output.
