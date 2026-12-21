//! Machine-readable builtin signatures, parsed from the signature text the
//! registry keeps for documentation (`upper(text: String): String`, one
//! overload per line).
//!
//! Type variables are single capital letters (`T`, `R`) or carry a bound
//! (`L <: Object`). A type name the parser does not know becomes `Any`, so
//! an imprecise signature never makes the checker reject a call.

// Allowed: a cursor over a signature text from the registry, compared with
// the text's length before each use.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::sync::Arc;

use lina_value::{FieldType, FunctionType, Number, ObjectType, ParamType, Type, Value};

/// One overload of a builtin.
#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    pub params: Vec<SignatureParam>,
    pub result: Type,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignatureParam {
    pub name: String,
    pub ty: Type,
    /// The parameter has a default value.
    pub optional: bool,
}

impl Signature {
    /// The fewest arguments a call needs.
    pub fn required(&self) -> usize {
        self.params.iter().filter(|param| !param.optional).count()
    }
}

/// Parses every line of a signature text; lines that do not parse are left
/// out.
pub fn parse_signatures(text: &str, module: &str) -> Vec<Signature> {
    text.lines()
        .filter_map(|line| parse_line(line.trim(), module))
        .collect()
}

fn parse_line(line: &str, module: &str) -> Option<Signature> {
    // The name runs up to the `(` that opens the parameters; operator names
    // such as `++` contain no parenthesis.
    let open = line.find('(')?;
    let mut parser = Parser {
        tokens: tokenize(&line[open..])?,
        position: 0,
        module,
    };
    parser.expect(&Token::Punct('('))?;
    let mut params = Vec::new();
    while !parser.eat(&Token::Punct(')')) {
        let Token::Ident(name) = parser.next()? else {
            return None;
        };
        let optional_marker = parser.eat(&Token::Punct('?'));
        parser.expect(&Token::Punct(':'))?;
        let ty = parser.union()?;
        let mut optional = optional_marker;
        if parser.eat(&Token::Punct('=')) {
            optional = true;
            parser.skip_default()?;
        }
        params.push(SignatureParam { name, ty, optional });
        if !parser.eat(&Token::Punct(',')) {
            parser.expect(&Token::Punct(')'))?;
            break;
        }
    }
    parser.expect(&Token::Punct(':'))?;
    let result = parser.union()?;
    (parser.position == parser.tokens.len()).then_some(Signature { params, result })
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Ident(String),
    Text(String),
    Number(String),
    Arrow,
    /// `<:`
    Bound,
    Punct(char),
}

fn tokenize(text: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        match ch {
            ' ' | '\t' => index += 1,
            '-' if chars.get(index + 1) == Some(&'>') => {
                tokens.push(Token::Arrow);
                index += 2;
            }
            '<' if chars.get(index + 1) == Some(&':') => {
                tokens.push(Token::Bound);
                index += 2;
            }
            '"' => {
                let mut value = String::new();
                index += 1;
                while index < chars.len() && chars[index] != '"' {
                    if chars[index] == '\\' {
                        index += 1;
                    }
                    value.push(*chars.get(index)?);
                    index += 1;
                }
                index += 1;
                tokens.push(Token::Text(value));
            }
            ch if ch.is_ascii_digit()
                || (ch == '-' && chars.get(index + 1).is_some_and(char::is_ascii_digit)) =>
            {
                let start = index;
                index += 1;
                while index < chars.len() && (chars[index].is_ascii_digit() || chars[index] == '.')
                {
                    index += 1;
                }
                tokens.push(Token::Number(chars[start..index].iter().collect()));
            }
            ch if ch.is_alphanumeric() || ch == '_' || ch == '$' => {
                let start = index;
                while index < chars.len()
                    && (chars[index].is_alphanumeric() || matches!(chars[index], '_' | '$' | ':'))
                {
                    // `lina::Core::Name` stays one identifier; `a: T` does not.
                    if chars[index] == ':' && chars.get(index + 1) != Some(&':') {
                        break;
                    }
                    if chars[index] == ':' {
                        index += 2;
                        continue;
                    }
                    index += 1;
                }
                tokens.push(Token::Ident(chars[start..index].iter().collect()));
            }
            '(' | ')' | '<' | '>' | '{' | '}' | '[' | ']' | ',' | ':' | '?' | '|' | '&' | '='
            | '*' | '@' | '.' | '-' => {
                tokens.push(Token::Punct(ch));
                index += 1;
            }
            _ => return None,
        }
    }
    Some(tokens)
}

struct Parser<'a> {
    tokens: Vec<Token>,
    position: usize,
    module: &'a str,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position)
    }

    fn peek_at(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.position + offset)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.position).cloned();
        self.position += 1;
        token
    }

    fn eat(&mut self, token: &Token) -> bool {
        if self.peek() == Some(token) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, token: &Token) -> Option<()> {
        self.eat(token).then_some(())
    }

    /// Skips a default value: everything up to the next `,` or `)` at the
    /// same nesting depth.
    fn skip_default(&mut self) -> Option<()> {
        let mut depth = 0usize;
        loop {
            match self.peek()? {
                Token::Punct('(' | '{' | '[') => depth += 1,
                Token::Punct(')' | '}' | ']') if depth == 0 => return Some(()),
                Token::Punct(')' | '}' | ']') => depth -= 1,
                Token::Punct(',') if depth == 0 => return Some(()),
                _ => {}
            }
            self.position += 1;
        }
    }

    fn union(&mut self) -> Option<Type> {
        let mut members = vec![self.intersection()?];
        // `|}` closes a closed object type instead.
        while self.peek() == Some(&Token::Punct('|'))
            && self.tokens.get(self.position + 1) != Some(&Token::Punct('}'))
        {
            self.position += 1;
            members.push(self.intersection()?);
        }
        Some(if members.len() == 1 {
            members.pop()?
        } else {
            Type::Union(members)
        })
    }

    fn intersection(&mut self) -> Option<Type> {
        let mut members = vec![self.primary()?];
        while self.eat(&Token::Punct('&')) {
            members.push(self.primary()?);
        }
        Some(if members.len() == 1 {
            members.pop()?
        } else {
            Type::Intersection(members)
        })
    }

    fn primary(&mut self) -> Option<Type> {
        match self.next()? {
            Token::Punct('(') => {
                if self.is_function_type() {
                    self.function_type()
                } else {
                    let inner = self.union()?;
                    self.expect(&Token::Punct(')'))?;
                    Some(inner)
                }
            }
            Token::Punct('{') => self.object_type(),
            Token::Text(text) => Some(Type::Literal(Value::string(text))),
            Token::Number(text) => Number::parse(&text).map(|n| Type::Literal(Value::Number(n))),
            Token::Ident(name) => {
                let mut args = Vec::new();
                if self.eat(&Token::Punct('<')) {
                    loop {
                        let mut arg = self.union()?;
                        // `L <: Object` declares a bounded type variable:
                        // what binds it must also fit the bound.
                        if self.eat(&Token::Bound) {
                            arg = Type::Intersection(vec![arg, self.union()?]);
                        }
                        args.push(arg);
                        if !self.eat(&Token::Punct(',')) {
                            break;
                        }
                    }
                    self.expect(&Token::Punct('>'))?;
                }
                // `T <: Object` outside angle brackets.
                let ty = self.named(&name, args);
                if self.peek() == Some(&Token::Bound) {
                    self.position += 1;
                    return Some(Type::Intersection(vec![ty, self.union()?]));
                }
                Some(ty)
            }
            _ => None,
        }
    }

    /// After `(`: a function type has `)` then `->`, or parameters.
    fn is_function_type(&self) -> bool {
        let mut depth = 0usize;
        let mut offset = 0;
        while let Some(token) = self.peek_at(offset) {
            match token {
                Token::Punct('(' | '{' | '<' | '[') => depth += 1,
                Token::Punct(')') if depth == 0 => {
                    return self.peek_at(offset + 1) == Some(&Token::Arrow);
                }
                Token::Punct(')' | '}' | '>' | ']') => depth = depth.saturating_sub(1),
                _ => {}
            }
            offset += 1;
        }
        false
    }

    fn function_type(&mut self) -> Option<Type> {
        let mut params = Vec::new();
        while !self.eat(&Token::Punct(')')) {
            // `name: T`, `name?: T` or just `T`.
            let named = matches!(self.peek(), Some(Token::Ident(_)))
                && matches!(
                    self.peek_at(1),
                    Some(Token::Punct(':')) | Some(Token::Punct('?'))
                );
            let mut name = None;
            let mut optional = false;
            if named {
                if let Some(Token::Ident(text)) = self.next() {
                    name = Some(Arc::<str>::from(text.as_str()));
                }
                optional = self.eat(&Token::Punct('?'));
                self.expect(&Token::Punct(':'))?;
            }
            let value = self.union()?;
            if self.eat(&Token::Punct('=')) {
                optional = true;
                self.skip_default()?;
            }
            params.push(ParamType {
                name,
                value,
                optional,
            });
            if !self.eat(&Token::Punct(',')) {
                self.expect(&Token::Punct(')'))?;
                break;
            }
        }
        if self.tokens.get(self.position - 1) != Some(&Token::Punct(')')) {
            return None;
        }
        if !self.eat(&Token::Arrow) {
            return None;
        }
        let result = self.union_no_function_suffix()?;
        Some(Type::Function(FunctionType {
            params,
            result: Some(Box::new(result)),
        }))
    }

    /// The result of a function type binds tighter than an enclosing
    /// union: `(a: T) -> R | Null` is a function returning `R | Null`.
    fn union_no_function_suffix(&mut self) -> Option<Type> {
        self.union()
    }

    fn object_type(&mut self) -> Option<Type> {
        let mut fields = Vec::new();
        let closed = self.eat(&Token::Punct('|'));
        loop {
            if self.eat(&Token::Punct('}')) {
                break;
            }
            if closed && self.peek() == Some(&Token::Punct('|')) {
                self.position += 1;
                self.expect(&Token::Punct('}'))?;
                break;
            }
            // `name`, `"name"`, `(K)` or `_`, then `?`, `*`, `:` and a type.
            let name = match self.next()? {
                Token::Ident(name) if name == "_" => None,
                Token::Ident(name) | Token::Text(name) => Some(Arc::<str>::from(name.as_str())),
                Token::Punct('(') => {
                    self.union()?;
                    self.expect(&Token::Punct(')'))?;
                    None
                }
                _ => return None,
            };
            let mut optional = false;
            let mut repeated = false;
            loop {
                if self.eat(&Token::Punct('?')) {
                    optional = true;
                } else if self.eat(&Token::Punct('*')) {
                    repeated = true;
                } else {
                    break;
                }
            }
            self.expect(&Token::Punct(':'))?;
            let value = self.union()?;
            fields.push(FieldType {
                optional: optional || name.is_none(),
                name,
                repeated,
                value,
                namespace: None,
                attributes: Vec::new(),
            });
            if !self.eat(&Token::Punct(',')) {
                if closed {
                    self.expect(&Token::Punct('|'))?;
                }
                self.expect(&Token::Punct('}'))?;
                break;
            }
        }
        Some(Type::Object(ObjectType {
            fields: fields.into(),
            closed,
            ordered: false,
        }))
    }

    fn named(&self, name: &str, args: Vec<Type>) -> Type {
        let arg = |index: usize| args.get(index).cloned().unwrap_or(Type::Any);
        match name {
            "Array" => Type::Array(Box::new(arg(0))),
            "Type" => Type::Type(Box::new(arg(0))),
            "true" => Type::Literal(Value::Bool(true)),
            "false" => Type::Literal(Value::Bool(false)),
            "null" => Type::Null,
            "Function" => Type::Function(FunctionType {
                params: Vec::new(),
                result: None,
            }),
            // `{success, result?, error?}`: selecting `result` gives
            // `T | Null`.
            "Result" | "TryResult" => named_alias(
                name,
                object(vec![
                    field("success", Type::Boolean, false),
                    field("result", arg(0), true),
                    field(
                        "error",
                        if name == "Result" { arg(1) } else { Type::Any },
                        true,
                    ),
                ]),
            ),
            // What `log10(0)` gives: null at run time, which the checker
            // keeps apart from Number (`1 + log10(x)` is rejected).
            "NaN" => named_alias("NaN", Type::Null),
            // `lina::util::Coercions`' `{format?, locale?}`.
            "Formatter" => named_alias(
                "Formatter",
                object(vec![
                    field("format", Type::String, true),
                    field("locale", Type::String, true),
                ]),
            ),
            // `lina::util::Tree`'s paths: arrays of path elements.
            "Path" => named_alias(
                "Path",
                Type::Array(Box::new(named_alias(
                    "PathElement",
                    object(vec![
                        field("kind", Type::String, false),
                        field("selector", Type::Any, false),
                        field(
                            "namespace",
                            Type::Union(vec![Type::Namespace, Type::Null]),
                            true,
                        ),
                    ]),
                ))),
            ),
            // `lina::core::Dates`' factories.
            "DateFactory" => named_alias(
                "DateFactory",
                object(vec![
                    field("day", Type::Number, false),
                    field("month", Type::Number, false),
                    field("year", Type::Number, false),
                ]),
            ),
            "LocalTimeFactory" => named_alias(
                "LocalTimeFactory",
                object(vec![
                    field("hour", Type::Number, false),
                    field("minutes", Type::Number, false),
                    field("seconds", Type::Number, false),
                ]),
            ),
            // A part of a multipart message: its content and headers.
            "MultipartPart" => named_alias(
                "MultipartPart",
                object(vec![
                    field("headers", Type::Any, true),
                    field("content", Type::Any, false),
                ]),
            ),
            // What `joinBy` joins: Strings, and Keys standing for their names.
            "Text" => named_alias("Text", Type::String),
            "Comparable" => named_alias(
                "Comparable",
                Type::Union(vec![
                    Type::String,
                    Type::Number,
                    Type::Boolean,
                    Type::DateTime,
                    Type::LocalDateTime,
                    Type::Date,
                    Type::LocalTime,
                    Type::Time,
                    Type::TimeZone,
                ]),
            ),
            _ if is_type_variable(name) => Type::Parameter(name.into()),
            _ => {
                if let Some(ty) = crate::compile::builtin_type(name) {
                    return ty;
                }
                crate::compile::builtin_module_types(self.module)
                    .into_iter()
                    .find(|(candidate, _)| *candidate == name)
                    .map(|(_, ty)| ty)
                    .unwrap_or(Type::Any)
            }
        }
    }
}

fn is_type_variable(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_uppercase()) && chars.next().is_none()
}

fn named_alias(name: &str, target: Type) -> Type {
    Type::Named {
        name: name.into(),
        target: Box::new(target),
    }
}

fn object(fields: Vec<FieldType>) -> Type {
    Type::Object(ObjectType {
        fields: fields.into(),
        closed: false,
        ordered: false,
    })
}

fn field(name: &str, value: Type, optional: bool) -> FieldType {
    FieldType {
        name: Some(name.into()),
        optional,
        repeated: false,
        value,
        namespace: None,
        attributes: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Signature {
        let mut parsed = parse_signatures(text, "lina::Core");
        assert_eq!(parsed.len(), 1, "{text}");
        parsed.remove(0)
    }

    #[test]
    fn parses_generic_callbacks() {
        let map = one("map(items: Array<T>, mapper: (item: T, index: Number) -> R): Array<R>");
        assert_eq!(map.params.len(), 2);
        assert_eq!(
            map.params[0].ty,
            Type::Array(Box::new(Type::Parameter("T".into())))
        );
        let Type::Function(function) = &map.params[1].ty else {
            panic!("{:?}", map.params[1]);
        };
        assert_eq!(function.params.len(), 2);
        assert_eq!(
            function.result.as_deref(),
            Some(&Type::Parameter("R".into()))
        );
        assert_eq!(
            map.result,
            Type::Array(Box::new(Type::Parameter("R".into())))
        );
    }

    #[test]
    fn parses_defaults_objects_and_literals() {
        let write = one(
            "write(value: Any, mime: String = \"application/lina\", properties: Object = {}): String | Binary",
        );
        assert_eq!(write.required(), 1);
        assert_eq!(write.result, Type::Union(vec![Type::String, Type::Binary]));
        let period = one("period(period: { years?: Number, months?: Number }): Period");
        let Type::Object(object) = &period.params[0].ty else {
            panic!();
        };
        assert!(object.fields.iter().all(|field| field.optional));
        let numeric = one("isNumeric(text: Null): false");
        assert_eq!(numeric.result, Type::Literal(Value::Bool(false)));
        let join = one(
            "join(left: Array<L <: Object>, right: Array<R <: Object>, leftCriteria: (leftValue: L) -> String, rightCriteria: (rightValue: R) -> String): Array<{ l: L, r: R }>",
        );
        assert_eq!(join.params.len(), 4);
        let dynamic = one(
            "mapObject(object: { (K)?: V }, mapper: (value: V, key: K, index: Number) -> Object): Object",
        );
        let Type::Object(object) = &dynamic.params[0].ty else {
            panic!();
        };
        assert_eq!(object.fields[0].name, None);
    }

    #[test]
    fn every_registered_signature_parses() {
        let mut failures = Vec::new();
        for builtin in crate::registry().iter() {
            let lines = builtin
                .signature
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count();
            let parsed = parse_signatures(builtin.signature, builtin.module);
            if parsed.len() != lines {
                failures.push(builtin.signature);
            }
            for signature in &parsed {
                if signature.params.len() > builtin.max_args
                    || signature.required() < builtin.min_args.min(signature.params.len())
                {
                    failures.push(builtin.signature);
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
