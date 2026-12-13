//! Token kinds shared by the Lina lexer and parser.

use lina_diagnostics::Span;
use rowan::{GreenNodeBuilder, Language};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Eof,
    Error,
    Whitespace,
    Newline,
    Comment,
    Ident,
    Number,
    String,
    DirectiveLina,
    KwNull,
    KwTrue,
    KwFalse,
    KwImport,
    KwFrom,
    KwExport,
    KwType,
    KwMatch,
    KwWith,
    KwIf,
    KwElse,
    KwInput,
    KwVar,
    KwOutput,
    KwDefault,
    KwAs,
    KwMap,
    KwFlatMap,
    KwFilter,
    KwGroupBy,
    KwOrderBy,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Dot,
    DotDot,
    Hash,
    Ampersand,
    At,
    Caret,
    Question,
    QuestionDot,
    Arrow,
    Assign,
    Plus,
    PlusPlus,
    MinusMinus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    AndAnd,
    Pipe,
    OrOr,
    QuestionQuestion,
    EqEq,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    LtTilde,
    /// `~=`: the similar-to comparison (equal after coercion).
    TildeEq,
    /// `...`: the rest of an array or object in a head-tail pattern.
    Ellipsis,
    Separator,
    /// `/[0-9]+/`: a regex literal, where an operand starts.
    Regex,
    /// `$`, `$$` or `$$$`: the implicit parameters of a lambda the parser
    /// builds, or the value a filter selector or `match` arm binds.
    Dollar,
    /// `|2024-01-15|`, `|10:30:00|`, `|P1D|`, `|+02:00|`: a temporal
    /// literal, where an operand starts.
    Temporal,
    /// `::` in a module path, `lina::core::Strings::camelize`.
    ColonColon,
}

impl TokenKind {
    pub const fn is_trivia(self) -> bool {
        matches!(self, Self::Whitespace | Self::Newline | Self::Comment)
    }

    pub const fn is_keyword(self) -> bool {
        matches!(
            self,
            Self::KwNull
                | Self::KwTrue
                | Self::KwFalse
                | Self::KwImport
                | Self::KwFrom
                | Self::KwExport
                | Self::KwType
                | Self::KwMatch
                | Self::KwWith
                | Self::KwIf
                | Self::KwElse
                | Self::KwInput
                | Self::KwVar
                | Self::KwOutput
                | Self::KwDefault
                | Self::KwAs
                | Self::KwMap
                | Self::KwFlatMap
                | Self::KwFilter
                | Self::KwGroupBy
                | Self::KwOrderBy
        )
    }

    /// Identifiers and keywords. Keywords are reserved only where an expression
    /// can start, so any word can name a property, object key, or type field.
    pub const fn is_word(self) -> bool {
        matches!(self, Self::Ident) || self.is_keyword()
    }

    /// The token as messages name it: a token of fixed text in backticks
    /// (`` `}` ``, `` `else` ``), any other by its kind (`end of file`,
    /// `identifier`).
    pub fn described(self) -> String {
        match self {
            Self::Eof
            | Self::Error
            | Self::Whitespace
            | Self::Newline
            | Self::Comment
            | Self::Ident
            | Self::Number
            | Self::String
            | Self::Regex
            | Self::Temporal => self.name().to_owned(),
            _ => format!("`{}`", self.name()),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Eof => "end of file",
            Self::Error => "invalid token",
            Self::Whitespace => "whitespace",
            Self::Newline => "newline",
            Self::Comment => "comment",
            Self::Ident => "identifier",
            Self::Number => "number",
            Self::String => "string",
            Self::DirectiveLina => "%lina",
            Self::KwNull => "null",
            Self::KwTrue => "true",
            Self::KwFalse => "false",
            Self::KwImport => "import",
            Self::KwFrom => "from",
            Self::KwExport => "export",
            Self::KwType => "type",
            Self::KwMatch => "match",
            Self::KwWith => "with",
            Self::KwIf => "if",
            Self::KwElse => "else",
            Self::KwInput => "input",
            Self::KwVar => "var",
            Self::KwOutput => "output",
            Self::KwDefault => "default",
            Self::KwAs => "as",
            Self::KwMap => "map",
            Self::KwFlatMap => "flatMap",
            Self::KwFilter => "filter",
            Self::KwGroupBy => "groupBy",
            Self::KwOrderBy => "orderBy",
            Self::LParen => "(",
            Self::RParen => ")",
            Self::LBrace => "{",
            Self::RBrace => "}",
            Self::LBracket => "[",
            Self::RBracket => "]",
            Self::Comma => ",",
            Self::Colon => ":",
            Self::Dot => ".",
            Self::DotDot => "..",
            Self::Hash => "#",
            Self::Ampersand => "&",
            Self::At => "@",
            Self::Caret => "^",
            Self::Question => "?",
            Self::QuestionDot => "?.",
            Self::Arrow => "->",
            Self::Assign => "=",
            Self::Plus => "+",
            Self::PlusPlus => "++",
            Self::MinusMinus => "--",
            Self::Minus => "-",
            Self::Star => "*",
            Self::Slash => "/",
            Self::Percent => "%",
            Self::Bang => "!",
            Self::AndAnd => "&&",
            Self::Pipe => "|",
            Self::OrOr => "||",
            Self::QuestionQuestion => "??",
            Self::EqEq => "==",
            Self::BangEq => "!=",
            Self::Lt => "<",
            Self::LtEq => "<=",
            Self::Gt => ">",
            Self::GtEq => ">=",
            Self::LtTilde => "<~",
            Self::TildeEq => "~=",
            Self::Ellipsis => "...",
            Self::Separator => "---",
            Self::Regex => "regex",
            Self::Dollar => "$",
            Self::Temporal => "temporal literal",
            Self::ColonColon => "::",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum SyntaxKind {
    Root = 0,
    Eof,
    Error,
    Whitespace,
    Newline,
    Comment,
    Ident,
    Number,
    String,
    DirectiveLina,
    KwNull,
    KwTrue,
    KwFalse,
    KwImport,
    KwFrom,
    KwExport,
    KwType,
    KwMatch,
    KwWith,
    KwIf,
    KwElse,
    KwInput,
    KwVar,
    KwOutput,
    KwDefault,
    KwAs,
    KwMap,
    KwFlatMap,
    KwFilter,
    KwGroupBy,
    KwOrderBy,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Dot,
    DotDot,
    Hash,
    Ampersand,
    At,
    Caret,
    Question,
    QuestionDot,
    Arrow,
    Assign,
    Plus,
    PlusPlus,
    MinusMinus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    AndAnd,
    Pipe,
    OrOr,
    QuestionQuestion,
    EqEq,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    LtTilde,
    Separator,
    SourceFile,
    VersionDirective,
    OutputDirective,
    TypeDeclaration,
    SchemaDeclaration,
    InputDeclaration,
    ImportDeclaration,
    VariableDeclaration,
    FormatSpec,
    QualifiedName,
    PrimitiveType,
    ArrayType,
    ObjectType,
    ObjectTypeField,
    FunctionType,
    UnionType,
    Parameter,
    NullExpr,
    BoolExpr,
    NumberExpr,
    StringExpr,
    IdentifierExpr,
    ArrayExpr,
    ObjectExpr,
    ObjectField,
    UnaryExpr,
    BinaryExpr,
    MemberExpr,
    ImmediateSelectExpr,
    ImmediateKeyValueSelectExpr,
    DescendantSelectExpr,
    DescendantKeyValueSelectExpr,
    AttributesExpr,
    MetadataSelectExpr,
    IndexExpr,
    DynamicSelectExpr,
    DynamicMultiSelectExpr,
    DynamicAttributeSelectExpr,
    DynamicKeyValueSelectExpr,
    PresentExpr,
    AssertPresentExpr,
    FilterSelectExpr,
    RangeIndexExpr,
    CallExpr,
    LambdaExpr,
    TransformExpr,
    UpdateExpr,
    AsExpr,
    MetadataExpr,
    UpdateField,
    MatchExpr,
    MatchArm,
    IfExpr,
    WildcardPattern,
    BindingPattern,
    LiteralPattern,
    ArrayPattern,
    ObjectPattern,
    ObjectPatternField,
    TildeEq,
    Ellipsis,
    DoExpr,
    IsExpr,
    ConditionalItem,
    HeadTailPattern,
    /// `Box<Number>`
    GenericType,
    IntersectionType,
    /// `T.field`
    TypeSelector,
    /// `Number { format: "#.00" }`
    TypeMetadata,
    /// `T` or `T <: Number` in `<…>`
    TypeParameter,
    /// `(a.b)` before `[` or `..`
    GroupExpr,
    /// `/[0-9]+/`
    RegexExpr,
    /// `@TailRec` before a `var`
    Annotation,
    /// The token of a regex literal.
    Regex,
    /// `$`, `$$` or `$$$`
    Dollar,
    /// The token of a temporal literal, `|2024-01-15|`.
    Temporal,
    ColonColon,
    /// `|2024-01-15|`
    TemporalExpr,
    /// `(k): v` or `k: v` without braces, as a transform operand. The
    /// last kind: `kind_from_raw` accepts the numbers up to it.
    BareFieldExpr,
}

impl From<TokenKind> for SyntaxKind {
    fn from(value: TokenKind) -> Self {
        match value {
            TokenKind::Eof => SyntaxKind::Eof,
            TokenKind::Error => SyntaxKind::Error,
            TokenKind::Whitespace => SyntaxKind::Whitespace,
            TokenKind::Newline => SyntaxKind::Newline,
            TokenKind::Comment => SyntaxKind::Comment,
            TokenKind::Ident => SyntaxKind::Ident,
            TokenKind::Number => SyntaxKind::Number,
            TokenKind::String => SyntaxKind::String,
            TokenKind::DirectiveLina => SyntaxKind::DirectiveLina,
            TokenKind::KwNull => SyntaxKind::KwNull,
            TokenKind::KwTrue => SyntaxKind::KwTrue,
            TokenKind::KwFalse => SyntaxKind::KwFalse,
            TokenKind::KwImport => SyntaxKind::KwImport,
            TokenKind::KwFrom => SyntaxKind::KwFrom,
            TokenKind::KwExport => SyntaxKind::KwExport,
            TokenKind::KwType => SyntaxKind::KwType,
            TokenKind::KwMatch => SyntaxKind::KwMatch,
            TokenKind::KwWith => SyntaxKind::KwWith,
            TokenKind::KwIf => SyntaxKind::KwIf,
            TokenKind::KwElse => SyntaxKind::KwElse,
            TokenKind::KwInput => SyntaxKind::KwInput,
            TokenKind::KwVar => SyntaxKind::KwVar,
            TokenKind::KwOutput => SyntaxKind::KwOutput,
            TokenKind::KwDefault => SyntaxKind::KwDefault,
            TokenKind::KwAs => SyntaxKind::KwAs,
            TokenKind::KwMap => SyntaxKind::KwMap,
            TokenKind::KwFlatMap => SyntaxKind::KwFlatMap,
            TokenKind::KwFilter => SyntaxKind::KwFilter,
            TokenKind::KwGroupBy => SyntaxKind::KwGroupBy,
            TokenKind::KwOrderBy => SyntaxKind::KwOrderBy,
            TokenKind::LParen => SyntaxKind::LParen,
            TokenKind::RParen => SyntaxKind::RParen,
            TokenKind::LBrace => SyntaxKind::LBrace,
            TokenKind::RBrace => SyntaxKind::RBrace,
            TokenKind::LBracket => SyntaxKind::LBracket,
            TokenKind::RBracket => SyntaxKind::RBracket,
            TokenKind::Comma => SyntaxKind::Comma,
            TokenKind::Colon => SyntaxKind::Colon,
            TokenKind::Dot => SyntaxKind::Dot,
            TokenKind::DotDot => SyntaxKind::DotDot,
            TokenKind::Hash => SyntaxKind::Hash,
            TokenKind::Ampersand => SyntaxKind::Ampersand,
            TokenKind::At => SyntaxKind::At,
            TokenKind::Caret => SyntaxKind::Caret,
            TokenKind::Question => SyntaxKind::Question,
            TokenKind::QuestionDot => SyntaxKind::QuestionDot,
            TokenKind::Arrow => SyntaxKind::Arrow,
            TokenKind::Assign => SyntaxKind::Assign,
            TokenKind::Plus => SyntaxKind::Plus,
            TokenKind::PlusPlus => SyntaxKind::PlusPlus,
            TokenKind::MinusMinus => SyntaxKind::MinusMinus,
            TokenKind::Minus => SyntaxKind::Minus,
            TokenKind::Star => SyntaxKind::Star,
            TokenKind::Slash => SyntaxKind::Slash,
            TokenKind::Percent => SyntaxKind::Percent,
            TokenKind::Bang => SyntaxKind::Bang,
            TokenKind::AndAnd => SyntaxKind::AndAnd,
            TokenKind::Pipe => SyntaxKind::Pipe,
            TokenKind::OrOr => SyntaxKind::OrOr,
            TokenKind::QuestionQuestion => SyntaxKind::QuestionQuestion,
            TokenKind::EqEq => SyntaxKind::EqEq,
            TokenKind::BangEq => SyntaxKind::BangEq,
            TokenKind::Lt => SyntaxKind::Lt,
            TokenKind::LtEq => SyntaxKind::LtEq,
            TokenKind::Gt => SyntaxKind::Gt,
            TokenKind::GtEq => SyntaxKind::GtEq,
            TokenKind::LtTilde => SyntaxKind::LtTilde,
            TokenKind::TildeEq => SyntaxKind::TildeEq,
            TokenKind::Ellipsis => SyntaxKind::Ellipsis,
            TokenKind::Separator => SyntaxKind::Separator,
            TokenKind::Regex => SyntaxKind::Regex,
            TokenKind::Dollar => SyntaxKind::Dollar,
            TokenKind::Temporal => SyntaxKind::Temporal,
            TokenKind::ColonColon => SyntaxKind::ColonColon,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LinaLanguage {}

impl Language for LinaLanguage {
    type Kind = SyntaxKind;

    fn kind_from_raw(raw: rowan::SyntaxKind) -> Self::Kind {
        // Trees hold only kinds made by `kind_to_raw`; any other number
        // is a bug, and must not become an invalid `SyntaxKind`.
        assert!(
            raw.0 <= SyntaxKind::BareFieldExpr as u16,
            "not a syntax kind: {}",
            raw.0
        );
        // SAFETY: `SyntaxKind` is `repr(u16)` with the discriminants
        // `0..=BareFieldExpr`, the last variant, without gaps, and `raw.0`
        // is one of them.
        unsafe { std::mem::transmute::<u16, SyntaxKind>(raw.0) }
    }

    fn kind_to_raw(kind: Self::Kind) -> rowan::SyntaxKind {
        rowan::SyntaxKind(kind as u16)
    }
}

pub type SyntaxNode = rowan::SyntaxNode<LinaLanguage>;

pub fn build_token_cst(tokens: &[Token]) -> SyntaxNode {
    let mut builder = GreenNodeBuilder::new();
    builder.start_node(LinaLanguage::kind_to_raw(SyntaxKind::Root));
    for token in tokens {
        builder.token(LinaLanguage::kind_to_raw(token.kind.into()), &token.text);
    }
    builder.finish_node();
    SyntaxNode::new_root(builder.finish())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub text: String,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, text: impl Into<String>, span: Span) -> Self {
        Self {
            kind,
            text: text.into(),
            span,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_kinds_round_trip() {
        for kind in [
            SyntaxKind::Root,
            SyntaxKind::Error,
            SyntaxKind::BareFieldExpr,
        ] {
            assert_eq!(
                LinaLanguage::kind_from_raw(LinaLanguage::kind_to_raw(kind)),
                kind
            );
        }
    }

    #[test]
    #[should_panic(expected = "not a syntax kind")]
    fn numbers_past_the_last_kind_are_refused() {
        LinaLanguage::kind_from_raw(rowan::SyntaxKind(SyntaxKind::BareFieldExpr as u16 + 1));
    }
}
