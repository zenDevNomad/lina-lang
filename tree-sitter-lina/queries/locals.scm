(source_file) @local.scope
(lambda_expression) @local.scope
(match_arm) @local.scope

(variable_declaration
  name: (identifier) @local.definition)

(parameter
  name: (identifier) @local.definition)

(input_declaration
  name: (identifier) @local.definition)

(import_declaration
  name: (identifier) @local.definition)

(import_name
  name: (identifier) @local.definition)

(import_name
  alias: (identifier) @local.definition)

(object_pattern_field
  name: (identifier) @local.definition)

(identifier) @local.reference
