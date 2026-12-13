; Generated from tree-sitter-lina/queries/highlights.scm by editors/tree-sitter/sync-queries.mjs; do not edit.

(comment) @comment
(string) @string
(number) @constant.numeric
(boolean) @constant.builtin.boolean
(null) @constant.builtin

(type_declaration
  name: (identifier) @type)

(schema_declaration
  name: (identifier) @type)

(input_declaration
  name: (identifier) @variable.parameter)

(import_declaration
  name: (identifier) @namespace)

(variable_declaration
  name: (identifier) @variable)

(parameter
  name: (identifier) @variable.parameter)

(object_field
  key: (identifier) @variable.other.member)

(namespaced_key
  prefix: (identifier) @namespace)

(namespaced_key
  local: (identifier) @variable.other.member)

(namespace_declaration
  prefix: (identifier) @namespace)

(namespace_uri) @string.special

(infix_call_expression
  function: (identifier) @function)

(object_type_field
  name: (identifier) @variable.other.member)

(type_parameter
  name: (identifier) @type)

(generic_type
  name: (identifier) @type)

(function_type_parameter
  name: (identifier) @variable.parameter)

(type_selector
  field: (identifier) @variable.other.member)

(object_pattern_field
  name: (identifier) @variable.other.member)

(update_field
  path: (path
    (identifier) @variable.other.member))

(member_expression
  property: (identifier) @variable.other.member)

(immediate_selector_expression
  property: (identifier) @variable.other.member)

(immediate_key_value_selector_expression
  property: (identifier) @variable.other.member)

(descendant_selector_expression
  property: (identifier) @variable.other.member)

(descendant_key_value_selector_expression
  property: (identifier) @variable.other.member)

(attribute_selector_expression
  property: (identifier) @variable.other.member)

(metadata_selector_expression
  name: (identifier) @variable.other.member)

(namespace_selector_name
  prefix: (identifier) @namespace)

(namespace_selector_name
  local: (identifier) @variable.other.member)

(regex) @string.regexp

(temporal) @string.special

(implicit_parameter) @variable.builtin

(module_path
  (identifier) @namespace)

(qualified_identifier
  (identifier) @namespace)

(bare_field
  key: (identifier) @variable.other.member)

(annotation
  "@" @attribute
  name: (identifier) @attribute)

(annotation_argument
  name: (identifier) @variable.parameter)

(immediate_selector_expression
  attribute: (identifier) @variable.other.member)

(descendant_multi_selector_expression
  property: (identifier) @variable.other.member)

(descendant_attribute_selector_expression
  property: (identifier) @variable.other.member)

(import_declaration
  "*" @namespace)

(import_name
  name: (identifier) @variable)

(import_name
  alias: (identifier) @variable)

(annotation_declaration
  name: (identifier) @attribute)

; Keywords are anonymous nodes. A keyword used as a name, as in `payload.type`,
; is an identifier and is highlighted by the patterns above instead.
[
  "%lina"
  "output"
  "export"
  "type"
  "schema"
  "ns"
  "from"
  "format"
  "input"
  "import"
  "annotation"
  "var"
  "match"
  "matches"
  "update"
  "at"
  "do {"
  "is"
  "if"
  "else"
  "with"
  "default"
  "as"
  "to"
  "map"
  "flatMap"
  "filter"
  "some"
  "every"
  "find"
  "takeWhile"
  "dropWhile"
  "distinctBy"
  "mapObject"
  "filterObject"
  "groupBy"
  "orderBy"
] @keyword
