//! `lina::core::Types`: reflection over type values.
//!
//! Every function takes a type value, follows named aliases where the
//! question is about the underlying type, and answers about its shape.

use lina_tree::Span;
use lina_value::{Object, ParamType, Type, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::{Closure, Interp};
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;

pub(crate) const MODULE: &str = "lina::core::Types";

/// Declares the predicates `isXType(t: Type): Boolean`, each true when the
/// type, after following aliases, matches the pattern.
macro_rules! kind_predicates {
    ($($name:literal => $function:ident: $pattern:pat,)*) => {
        $(
            fn $function(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
                let ty = type_arg(args)?;
                Ok(Value::Bool(matches!(&*ty.resolved(), $pattern)))
            }
        )*

        fn register_predicates(r: &mut RegistryBuilder) {
            $(
                r.func(
                    MODULE,
                    $name,
                    1,
                    1,
                    concat!($name, "(t: Type): Boolean"),
                    "True when the type, after following aliases, is of that kind.",
                    $function,
                );
            )*
        }
    };
}

kind_predicates! {
    "isAnyType" => is_any_type: Type::Any,
    "isNothingType" => is_nothing_type: Type::Nothing,
    "isNullType" => is_null_type: Type::Null,
    "isBooleanType" => is_boolean_type: Type::Boolean,
    "isNumberType" => is_number_type: Type::Number,
    "isStringType" => is_string_type: Type::String,
    "isKeyType" => is_key_type: Type::Key,
    "isObjectType" => is_object_type: Type::Object(_),
    "isArrayType" => is_array_type: Type::Array(_),
    "isDateType" => is_date_type: Type::Date,
    "isTimeType" => is_time_type: Type::Time,
    "isLocalTimeType" => is_local_time_type: Type::LocalTime,
    "isDateTimeType" => is_date_time_type: Type::DateTime,
    "isLocalDateTimeType" => is_local_date_time_type: Type::LocalDateTime,
    "isTimeZoneType" => is_time_zone_type: Type::TimeZone,
    "isPeriodType" => is_period_type: Type::Period,
    "isBinaryType" => is_binary_type: Type::Binary,
    "isRegexType" => is_regex_type: Type::Regex,
    "isRangeType" => is_range_type: Type::Range,
    "isNamespaceType" => is_namespace_type: Type::Namespace,
    "isUriType" => is_uri_type: Type::Uri,
    "isFunctionType" => is_function_type: Type::Function(_),
    "isTypeType" => is_type_type: Type::Type(_),
    "isUnionType" => is_union_type: Type::Union(_),
    "isIntersectionType" => is_intersection_type: Type::Intersection(_),
    "isLiteralType" => is_literal_type: Type::Literal(_),
}

pub(crate) fn register(r: &mut RegistryBuilder) {
    register_predicates(r);
    r.func(
        MODULE,
        "isReferenceType",
        1,
        1,
        "isReferenceType(t: Type): Boolean",
        "True when the type refers to another declared type.",
        is_reference_type,
    ).example(r#"do { type Sku = String type Skus = Array<Sku> --- Types::isReferenceType(Types::arrayItem(Skus)) }"#, r#"true"#);
    r.func(
        MODULE,
        "arrayItem",
        1,
        1,
        "arrayItem(t: Type): Type",
        "The item type of an array type.",
        array_item,
    )
    .example(
        r#"do { type Skus = Array<String> --- Types::arrayItem(Skus) }"#,
        r#"String"#,
    );
    r.func(
        MODULE,
        "baseTypeOf",
        1,
        1,
        "baseTypeOf(t: Type): Type",
        "The type an alias stands for, without its name and metadata.",
        base_type_of,
    )
    .example(
        r#"do { type Sku = String --- Types::baseTypeOf(Sku) }"#,
        r#"String"#,
    );
    r.func(
        MODULE,
        "functionParamTypes",
        1,
        1,
        "functionParamTypes(t: Type): Array<FunctionParam>",
        "The parameters of a function type: `paramType`, `name` and `optional`.",
        function_param_types,
    ).example(r#"do { type Fee = (amount: Number, rate?: Number) -> Number --- Types::functionParamTypes(Fee) }"#, r#"[{paramType: Number, name: "amount", optional: false}, {paramType: Number, name: "rate", optional: true}]"#);
    r.func(
        MODULE,
        "functionReturnType",
        1,
        1,
        "functionReturnType(t: Type): Type | Null",
        "The return type of a function type, or null when none is declared.",
        function_return_type,
    )
    .example(
        r#"do { type Fee = (amount: Number) -> String --- Types::functionReturnType(Fee) }"#,
        r#"String"#,
    );
    r.func(
        MODULE,
        "intersectionItems",
        1,
        1,
        "intersectionItems(t: Type): Array<Type>",
        "The members of an intersection type; parentheses only group, so a nested intersection gives its own members, while an alias stays one member.",
        intersection_items,
    )
    .example(
        r#"do { type Line = {sku: String} & {qty: Number} --- Types::intersectionItems(Line) map ((t) -> t as String) }"#,
        r#"["Object", "Object"]"#,
    );
    r.func(
        MODULE,
        "unionItems",
        1,
        1,
        "unionItems(t: Type): Array<Type>",
        "The members of a union type; parentheses only group, so `(String | Number) | Boolean` has three members, while an alias stays one member.",
        union_items,
    )
    .example(
        r#"do { type OrderId = String | Number --- Types::unionItems(OrderId) }"#,
        r#"[String, Number]"#,
    );
    r.func(
        MODULE,
        "literalValueOf",
        1,
        1,
        "literalValueOf(t: Type): String | Number | Boolean",
        "The value of a literal type.",
        literal_value_of,
    )
    .example(
        r#"do { type Paid = "paid" --- Types::literalValueOf(Paid) }"#,
        r#""paid""#,
    );
    r.func(
        MODULE,
        "metadataOf",
        1,
        1,
        "metadataOf(t: Type): Object",
        "The metadata attached to a type.",
        metadata_of,
    )
    .example(
        r#"Types::metadataOf(typeOf("A1" <~ {label: "sku"}))"#,
        r#"{label: "sku"}"#,
    );
    r.func(
        MODULE,
        "nameOf",
        1,
        1,
        "nameOf(t: Type): String",
        "The name of a type: an alias's own name, or how the type is written.",
        name_of,
    )
    .example(
        r#"do { type OrderId = String --- Types::nameOf(OrderId) }"#,
        r#""OrderId""#,
    );
    r.func(
        MODULE,
        "objectFields",
        1,
        1,
        "objectFields(t: Type): Array<Field>",
        "The declared fields of an object type: `key`, `required`, `repeated` and `value`.",
        object_fields,
    ).example(r#"do { type Line = {sku: String, qty?: Number} --- Types::objectFields(Line) }"#, r#"[{key: {name: {localName: "sku", namespace: null}, attributes: []}, required: true, repeated: false, value: String}, {key: {name: {localName: "qty", namespace: null}, attributes: []}, required: false, repeated: false, value: Number}]"#);
    // Examples of the predicates `register_predicates` declares.
    if let Some(builtin) = r.get_mut(MODULE, r#"isAnyType"#) {
        builtin.example(r#"Types::isAnyType(Any)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isArrayType"#) {
        builtin.example(
            r#"do { type Skus = Array<String> --- Types::isArrayType(Skus) }"#,
            r#"true"#,
        );
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isBinaryType"#) {
        builtin.example(r#"Types::isBinaryType(Binary)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isBooleanType"#) {
        builtin.example(r#"Types::isBooleanType(Boolean)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isDateTimeType"#) {
        builtin.example(r#"Types::isDateTimeType(DateTime)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isDateType"#) {
        builtin.example(r#"Types::isDateType(Date)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isFunctionType"#) {
        builtin.example(
            r#"do { type Fee = (Number) -> Number --- Types::isFunctionType(Fee) }"#,
            r#"true"#,
        );
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isIntersectionType"#) {
        builtin.example(r#"do { type Line = {sku: String} & {qty: Number} --- Types::isIntersectionType(Line) }"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isKeyType"#) {
        builtin.example(r#"Types::isKeyType(Key)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isLiteralType"#) {
        builtin.example(
            r#"do { type Paid = "paid" --- Types::isLiteralType(Paid) }"#,
            r#"true"#,
        );
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isLocalDateTimeType"#) {
        builtin.example(r#"Types::isLocalDateTimeType(LocalDateTime)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isLocalTimeType"#) {
        builtin.example(r#"Types::isLocalTimeType(LocalTime)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isNamespaceType"#) {
        builtin.example(r#"Types::isNamespaceType(Namespace)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isNothingType"#) {
        builtin.example(r#"Types::isNothingType(Nothing)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isNullType"#) {
        builtin.example(r#"Types::isNullType(Null)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isNumberType"#) {
        builtin.example(
            r#"do { type Price = Number --- Types::isNumberType(Price) }"#,
            r#"true"#,
        );
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isObjectType"#) {
        builtin.example(r#"Types::isObjectType(typeOf({sku: "A1"}))"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isPeriodType"#) {
        builtin.example(r#"Types::isPeriodType(Period)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isRangeType"#) {
        builtin.example(r#"Types::isRangeType(Range)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isRegexType"#) {
        builtin.example(r#"Types::isRegexType(Regex)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isStringType"#) {
        builtin.example(r#"Types::isStringType(String)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isTimeType"#) {
        builtin.example(r#"Types::isTimeType(Time)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isTimeZoneType"#) {
        builtin.example(r#"Types::isTimeZoneType(TimeZone)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isTypeType"#) {
        builtin.example(r#"Types::isTypeType(Type)"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isUnionType"#) {
        builtin.example(
            r#"do { type OrderId = String | Number --- Types::isUnionType(OrderId) }"#,
            r#"true"#,
        );
    }
    if let Some(builtin) = r.get_mut(MODULE, r#"isUriType"#) {
        builtin.example(r#"Types::isUriType(Uri)"#, r#"true"#);
    }
}

/// The type argument, or a type error for anything else.
fn type_arg(args: &[Value]) -> Result<&Type> {
    match args.first().map(Value::plain) {
        Some(Value::Type(ty)) => Ok(ty),
        found => Err(
            crate::message::mismatch("a Type", found.unwrap_or(&lina_value::NULL)).for_argument(),
        ),
    }
}

/// The error when a type is not of the kind a function needs.
fn wrong_kind(expected: &str, ty: &Type) -> RuntimeError {
    let article = if expected.starts_with(['A', 'E', 'I', 'O', 'a', 'e', 'i', 'o']) {
        "an"
    } else {
        "a"
    };
    RuntimeError::type_error(format!(
        "expected {article} {expected} type, got the type `{}`",
        ty.resolved().name()
    ))
}

fn is_reference_type(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // A declared type named inside another type (`Array<Category>`) is a
    // reference; the declaration itself is not.
    let ty = type_arg(args)?;
    Ok(Value::Bool(matches!(ty, Type::Reference(_))))
}

fn array_item(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    match &*ty.resolved() {
        Type::Array(item) => Ok(Value::ty((**item).clone())),
        _ => Err(wrong_kind("Array", ty)),
    }
}

fn base_type_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    Ok(Value::ty(ty.resolved().into_owned()))
}

fn function_param_types(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    let Type::Function(function) = &*ty.resolved() else {
        return Err(wrong_kind("function", ty));
    };
    let params = function
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let name = match &param.name {
                Some(name) => name.to_string(),
                None => format!("param_{index}"),
            };
            Value::Object(Object::from_entries(vec![
                ("paramType".into(), Value::ty(param.value.clone())),
                ("name".into(), Value::string(name)),
                ("optional".into(), Value::Bool(param.optional)),
            ]))
        })
        .collect();
    Ok(Value::array(params))
}

fn function_return_type(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    let Type::Function(function) = &*ty.resolved() else {
        return Err(wrong_kind("function", ty));
    };
    Ok(match &function.result {
        Some(result) => Value::ty((**result).clone()),
        None => Value::Null,
    })
}

fn intersection_items(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    match &*ty.resolved() {
        Type::Intersection(members) => Ok(types_array(&flattened(members, |ty| match ty {
            Type::Intersection(inner) => Some(inner),
            _ => None,
        }))),
        _ => Err(wrong_kind("intersection", ty)),
    }
}

fn union_items(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    match &*ty.resolved() {
        Type::Union(members) => Ok(types_array(&flattened(members, |ty| match ty {
            Type::Union(inner) => Some(inner),
            _ => None,
        }))),
        _ => Err(wrong_kind("union", ty)),
    }
}

/// The members with every unnamed member of the same kind replaced by its
/// own members: parentheses only group, so `(String | Number) | Boolean`
/// has three members. A named alias stays one member.
fn flattened(members: &[Type], inner: fn(&Type) -> Option<&Vec<Type>>) -> Vec<Type> {
    let mut out = Vec::with_capacity(members.len());
    for member in members {
        match inner(member) {
            Some(nested) => out.extend(flattened(nested, inner)),
            None => out.push(member.clone()),
        }
    }
    out
}

fn types_array(members: &[Type]) -> Value {
    Value::array(members.iter().cloned().map(Value::ty).collect())
}

fn literal_value_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    match &*ty.resolved() {
        Type::Literal(value) => Ok(value.clone()),
        other => Err(RuntimeError::type_error(format!(
            "expected a literal type, got the type `{}`",
            other.name()
        ))),
    }
}

fn metadata_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    // A type value carries metadata the way any value does (`typeOf(x)`
    // keeps `x`'s); a declared type has its own.
    let mut metadata = arg_at(args, 0).metadata().cloned().unwrap_or_default();
    if metadata.is_empty() {
        metadata = ty.metadata();
    }
    Ok(Value::Object(metadata))
}

fn name_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    Ok(Value::string(ty.name()))
}

fn object_fields(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let ty = type_arg(args)?;
    let Type::Object(object) = &*ty.resolved() else {
        return Err(wrong_kind("Object", ty));
    };
    let fields = object
        .fields
        .iter()
        .map(|field| {
            let attributes = field
                .attributes
                .iter()
                .map(|attribute| {
                    Value::Object(Object::from_entries(vec![
                        ("name".into(), qualified_name(attribute)),
                        ("value".into(), Value::ty(attribute.value.clone())),
                        ("required".into(), Value::Bool(!attribute.optional)),
                    ]))
                })
                .collect();
            let key = Object::from_entries(vec![
                ("name".into(), qualified_name(field)),
                ("attributes".into(), Value::array(attributes)),
            ]);
            Value::Object(Object::from_entries(vec![
                ("key".into(), Value::Object(key)),
                ("required".into(), Value::Bool(!field.optional)),
                ("repeated".into(), Value::Bool(field.repeated)),
                ("value".into(), Value::ty(field.value.clone())),
            ]))
        })
        .collect();
    Ok(Value::array(fields))
}

/// `{localName, namespace}` of a declared field or attribute; the
/// namespace is its URI or null.
fn qualified_name(field: &lina_value::FieldType) -> Value {
    Value::Object(Object::from_entries(vec![
        (
            "localName".into(),
            Value::string(field.name.as_deref().unwrap_or("_")),
        ),
        (
            "namespace".into(),
            field
                .namespace
                .as_ref()
                .map_or(Value::Null, |namespace| Value::string(&*namespace.uri)),
        ),
    ]))
}

/// The parameters and declared result of a function written in the script
/// (a lambda or a module-level `fun`, by its first overload).
fn function_type(function: &lina_value::Function) -> lina_value::FunctionType {
    let template = match function.downcast::<Closure>() {
        Some(closure) => Some(&closure.template),
        None => function
            .downcast::<crate::eval::ModuleFunction>()
            .and_then(|function| function.overloads.first()),
    };
    let Some(template) = template else {
        return lina_value::FunctionType {
            params: Vec::new(),
            result: None,
        };
    };
    lina_value::FunctionType {
        params: template
            .params
            .iter()
            .map(|param| ParamType {
                name: Some(param.name.clone()),
                value: param.ty.as_deref().cloned().unwrap_or(Type::Any),
                optional: param.default.is_some(),
            })
            .collect(),
        result: template.ret.as_deref().cloned().map(Box::new),
    }
}

/// The type of a value, as `typeOf` reports it. Functions written in the
/// script report their declared parameters; values with metadata keep it on
/// the type.
pub(crate) fn type_of_value(value: &Value) -> Value {
    let ty = match value.plain() {
        Value::Null => Type::Null,
        Value::Bool(_) => Type::Boolean,
        Value::Number(_) => Type::Number,
        Value::String(_) => Type::String,
        Value::Array(_) => Type::Array(Box::new(Type::Any)),
        Value::Object(_) => Type::Object(Default::default()),
        Value::Date(_) => Type::Date,
        Value::Time(_) => Type::Time,
        Value::LocalTime(_) => Type::LocalTime,
        Value::DateTime(_) => Type::DateTime,
        Value::LocalDateTime(_) => Type::LocalDateTime,
        Value::TimeZone(_) => Type::TimeZone,
        Value::Period(_) => Type::Period,
        Value::Binary(_) => Type::Binary,
        Value::Regex(_) => Type::Regex,
        Value::Range(_) => Type::Range,
        Value::Key(_) => Type::Key,
        Value::Namespace(_) => Type::Namespace,
        Value::Uri(_) => Type::Uri,
        Value::Type(_) => Type::Type(Box::new(Type::Any)),
        Value::Function(function) => Type::Function(function_type(function)),
        // `plain` never returns an annotated value.
        Value::Annotated(_) => Type::Any,
    };
    let ty = Value::ty(ty);
    match value.metadata() {
        Some(metadata) => ty.with_metadata(metadata.clone()),
        None => ty,
    }
}
