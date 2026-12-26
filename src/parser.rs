//! Recursive descent parser for the implemented language subset.
//!
//! ```text
//! program    = item* EOF
//! item       = [ "managed" | "unmanaged" ] "object" IDENT "{" ( property | handler )* "}"
//!            | "room" IDENT "{" ( property | binding | handler )* "}"
//!            | ( "picture" | "view" ) IDENT "{" property* "}"
//!            | area
//!            | binding
//! area       = "area" IDENT "{" ( binding | "room" ... | area | handler )* "}"
//! property   = IDENT "=" expr ( "," expr )* ";"
//! binding    = ( "var" | "let" ) VAR "=" expr ";"
//! handler    = "on" IDENT [ "(" [ expr ( "," expr )* ] ")" ] block
//! block      = "{" stmt* "}"
//! stmt       = call | method | supplied | assign | property | if | with | binding | block
//! call       = IDENT "(" [ expr ( "," expr )* ] ")" ";"
//! method     = IDENT "." IDENT "(" [ expr ( "," expr )* ] ")" ";"
//! supplied   = IDENT "::" IDENT "(" [ expr ( "," expr )* ] ")" ";"
//! assign     = VAR ( "=" | "+=" | "-=" | "*=" | "/=" | "%=" ) expr ";"
//! if         = "if" expr block [ "else" ( if | block ) ]
//! with       = "with" IDENT "." IDENT block
//! expr       = and ( "||" and )*
//! and        = equality ( "&&" equality )*
//! equality   = comparison ( ( "==" | "!=" ) comparison )*
//! comparison = sum ( ( "<" | "<=" | ">" | ">=" ) sum )*
//! sum        = product ( ( "+" | "-" ) product )*
//! product    = unary ( ( "*" | "/" | "%" ) unary )*
//! unary      = "!" unary | primary
//! primary    = STRING | INT | "true" | "false" | IDENT | VAR | "(" expr ")"
//!            | IDENT "." IDENT "(" [ expr ( "," expr )* ] ")"
//! ```
//!
//! Keywords are identifiers recognized by position, except `true`, `false`
//! and `with`, which are reserved and never names. The only `with`
//! statement is `with ego.suspend_control`, which is checked later. Binary operators
//! associate to the left. Parsing stops at the first syntax error.
//!
//! To keep the parser's recursion and the tree shallow, areas, blocks,
//! parentheses and `!` nest at most 64 deep, and an expression has at most 256 binary
//! operators.

use crate::ast::{
    AreaDecl, Assign, BinaryOp, Binding, Block, Branch, Call, DefaultBlock, Expr, FirstValue,
    Handler, HandlerArgs, Ident, If, Item, Method, MethodCall, Modifier, ObjectDecl, Program,
    Property, PropertyDecl, PropertyType, ResourceDecl, RoomDecl, Stmt, SuppliedCall, Use,
    VerbDecl, With,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Token, TokenKind};
use crate::source::{FileId, SourceMap, Span};

/// Lexes and parses `file`, which must have been placed in `files` whole.
pub fn parse_file(files: &SourceMap, file: FileId) -> Result<Program, Diagnostic> {
    let tokens = lexer::lex(files.file(file)).map_err(|error| error.locate(files, file))?;
    parse(files, &lexer::place(&tokens, files, file))
}

/// Lexes and parses a single source file, for tests.
#[cfg(test)]
pub(crate) fn parse_source(file: crate::source::SourceFile) -> Result<Program, Diagnostic> {
    let files = SourceMap::from(file);
    parse_file(&files, files.main_id())
}

/// Parses a token list produced by [`crate::lexer::lex`] and placed in
/// `files` by [`crate::lexer::place`].
pub fn parse(files: &SourceMap, tokens: &[Token]) -> Result<Program, Diagnostic> {
    Parser {
        files,
        tokens,
        pos: 0,
        nesting: 0,
        operators: 0,
    }
    .program()
}

struct Parser<'a> {
    files: &'a SourceMap,
    tokens: &'a [Token],
    pos: usize,
    /// How many areas, blocks, parentheses and `!` enclose the current
    /// position.
    nesting: usize,
    /// How many binary operators the current expression has so far.
    operators: usize,
}

/// How deeply areas, blocks, parentheses and `!` may nest. This bounds the
/// parser's recursion and the depth of the tree.
const MAX_NESTING: usize = 64;

/// How many binary operators one expression may have. Operators of a chain
/// such as `1 + 2 + 3` nest in the tree, so this bounds its depth too.
const MAX_OPERATORS: usize = 256;

/// Declarations of other languages, which `trait` stands in for.
const OTHER_DECLARATIONS: &[&str] = &["class"];

/// The properties that take a list of values.
const LISTS: &[&str] = &["words", "grammar"];

/// Words that are never names. Other keywords are recognized by position.
const RESERVED: &[&str] = &["false", "true", "with"];

/// Whether `word` can be a name.
pub(crate) fn is_name(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !RESERVED.contains(&word)
}

/// The method `with` takes, which is not reserved.
const SUSPEND_CONTROL: &str = "suspend_control";

/// An error for `use` inside an area or a room.
fn nested_use(span: Span) -> Diagnostic {
    Diagnostic::error("`use` is only allowed at the top level of a file")
        .with_span(span)
        .with_note("an imported file's declarations are placed where it is first imported")
}

/// An error for a declaration that `trait` stands in for.
fn other_declaration(word: &str, span: Span) -> Diagnostic {
    Diagnostic::error(format!("`{word}` is not a Questive declaration"))
        .with_span(span)
        .with_note("objects share what they have in common with `trait`")
}

/// An error for `import`, which Questive spells `use`.
fn import(span: Span) -> Diagnostic {
    Diagnostic::error("`import` is not a Questive declaration")
        .with_span(span)
        .with_note("import a file with `use`, as in `use world::island;` for `world/island.qv`")
}

/// Binary operators by precedence, from lowest to highest.
const PRECEDENCE: &[&[(TokenKind, BinaryOp)]] = &[
    &[(TokenKind::OrOr, BinaryOp::Or)],
    &[(TokenKind::AndAnd, BinaryOp::And)],
    &[
        (TokenKind::EqEq, BinaryOp::Eq),
        (TokenKind::BangEq, BinaryOp::Ne),
    ],
    &[
        (TokenKind::Lt, BinaryOp::Lt),
        (TokenKind::Le, BinaryOp::Le),
        (TokenKind::Gt, BinaryOp::Gt),
        (TokenKind::Ge, BinaryOp::Ge),
    ],
    &[
        (TokenKind::Plus, BinaryOp::Add),
        (TokenKind::Minus, BinaryOp::Sub),
    ],
    &[
        (TokenKind::Star, BinaryOp::Mul),
        (TokenKind::Slash, BinaryOp::Div),
        (TokenKind::Percent, BinaryOp::Rem),
    ],
];

/// The precedence level in [`PRECEDENCE`] and the operator of a binary
/// operator token.
fn binary_op(kind: TokenKind) -> Option<(usize, BinaryOp)> {
    PRECEDENCE.iter().enumerate().find_map(|(level, ops)| {
        ops.iter()
            .find(|(token, _)| *token == kind)
            .map(|&(_, op)| (level, op))
    })
}

/// The precedence of a binary operator token, from 0 for the lowest, for
/// tools that lay out expressions.
pub(crate) fn binary_precedence(kind: TokenKind) -> Option<usize> {
    binary_op(kind).map(|(level, _)| level)
}

/// Assignment operators, with the operator a compound assignment applies.
const ASSIGNMENTS: &[(TokenKind, Option<BinaryOp>)] = &[
    (TokenKind::Eq, None),
    (TokenKind::PlusEq, Some(BinaryOp::Add)),
    (TokenKind::MinusEq, Some(BinaryOp::Sub)),
    (TokenKind::StarEq, Some(BinaryOp::Mul)),
    (TokenKind::SlashEq, Some(BinaryOp::Div)),
    (TokenKind::PercentEq, Some(BinaryOp::Rem)),
];

impl<'a> Parser<'a> {
    fn peek(&self) -> Token {
        self.tokens[self.pos]
    }

    fn bump(&mut self) -> Token {
        let token = self.peek();
        if token.kind != TokenKind::Eof {
            self.pos += 1;
        }
        token
    }

    fn text(&self, token: Token) -> &'a str {
        self.files.slice(token.span)
    }

    /// Whether the next tokens are `managed object` or `unmanaged object`.
    /// The modifiers are keywords only there, so they remain names.
    fn at_modified_object(&self) -> bool {
        (self.at_keyword("managed") || self.at_keyword("unmanaged")) && {
            let next = self.tokens[self.pos + 1];
            next.kind == TokenKind::Ident && self.text(next) == "object"
        }
    }

    fn at_keyword(&self, keyword: &str) -> bool {
        let token = self.peek();
        token.kind == TokenKind::Ident && self.text(token) == keyword
    }

    fn describe(&self, token: Token) -> String {
        match token.kind {
            TokenKind::Str => "a string literal".to_string(),
            TokenKind::Int => "an integer literal".to_string(),
            TokenKind::Eof => "end of file".to_string(),
            _ => format!("`{}`", self.text(token)),
        }
    }

    fn unexpected(&self, expected: &str) -> Diagnostic {
        let token = self.peek();
        Diagnostic::error(format!(
            "expected {expected}, found {}",
            self.describe(token)
        ))
        .with_span(token.span)
    }

    fn expect(&mut self, kind: TokenKind, expected: &str) -> Result<Token, Diagnostic> {
        if self.peek().kind == kind {
            Ok(self.bump())
        } else {
            Err(self.unexpected(expected))
        }
    }

    /// Enters an area, a block, parentheses or `!` at `span`, which must be followed
    /// by [`Parser::leave`] once it is parsed.
    fn enter(&mut self, span: Span) -> Result<(), Diagnostic> {
        if self.nesting == MAX_NESTING {
            return Err(Diagnostic::error("nesting is too deep")
                .with_span(span)
                .with_note(format!(
                    "areas, blocks, parentheses and `!` can be nested at most {MAX_NESTING} deep"
                )));
        }
        self.nesting += 1;
        Ok(())
    }

    fn leave(&mut self) {
        self.nesting -= 1;
    }

    /// A name, which is never a reserved word.
    fn ident(&mut self, expected: &str) -> Result<Ident, Diagnostic> {
        let token = self.expect(TokenKind::Ident, expected)?;
        let word = self.text(token);
        if RESERVED.contains(&word) {
            return Err(Diagnostic::error(format!(
                "`{word}` is reserved and cannot be used as a name"
            ))
            .with_span(token.span)
            .with_note(if word == "with" {
                "`with ego.suspend_control { ... }` is a statement"
            } else {
                "`true` and `false` are the boolean values"
            }));
        }
        Ok(Ident {
            name: self.text(token).to_string(),
            span: token.span,
        })
    }

    fn program(&mut self) -> Result<Program, Diagnostic> {
        let mut items = Vec::new();
        loop {
            let token = self.peek();
            if token.kind == TokenKind::Eof {
                return Ok(Program { items });
            }
            let word = self.text(token);
            match word {
                _ if self.at_modified_object() => items.push(Item::Object(self.object()?)),
                "object" if token.kind == TokenKind::Ident => {
                    items.push(Item::Object(self.object()?));
                }
                "trait" if token.kind == TokenKind::Ident => {
                    self.bump();
                    let name = self.ident("a trait name")?;
                    items.push(Item::Trait(self.members(None, name)?));
                }
                "room" if token.kind == TokenKind::Ident => {
                    items.push(Item::Room(self.room()?));
                }
                "picture" if token.kind == TokenKind::Ident => {
                    items.push(Item::Picture(self.resource("picture")?));
                }
                "view" if token.kind == TokenKind::Ident => {
                    items.push(Item::View(self.resource("view")?));
                }
                "verb" if token.kind == TokenKind::Ident => {
                    items.push(Item::Verb(self.verb()?));
                }
                "area" if token.kind == TokenKind::Ident => {
                    items.push(Item::Area(self.area()?));
                }
                "var" | "let" if token.kind == TokenKind::Ident => {
                    items.push(Item::Binding(self.binding()?));
                }
                "use" if token.kind == TokenKind::Ident => {
                    items.push(Item::Use(self.use_item()?));
                }
                "import" if token.kind == TokenKind::Ident => return Err(import(token.span)),
                "on" if token.kind == TokenKind::Ident => {
                    return Err(
                        Diagnostic::error("game-level handlers are not supported yet")
                            .with_span(token.span)
                            .with_note("`on` handlers must be inside a room or an area"),
                    );
                }
                _ if token.kind == TokenKind::Ident && OTHER_DECLARATIONS.contains(&word) => {
                    return Err(other_declaration(word, token.span));
                }
                _ => {
                    return Err(self.unexpected(
                        "`area`, `let`, `object`, `picture`, `room`, `trait`, `use`, `var`, `verb` or `view`",
                    ));
                }
            }
        }
    }

    fn object(&mut self) -> Result<ObjectDecl, Diagnostic> {
        let modifier = if self.at_modified_object() {
            let token = self.bump();
            Some(Modifier {
                managed: self.text(token) == "managed",
                span: token.span,
            })
        } else {
            None
        };
        self.bump();
        let name = self.ident("an object name")?;
        self.members(modifier, name)
    }

    /// The rest of an object or a trait, after its name.
    fn members(
        &mut self,
        modifier: Option<Modifier>,
        name: Ident,
    ) -> Result<ObjectDecl, Diagnostic> {
        let mut traits = Vec::new();
        if self.peek().kind == TokenKind::Colon {
            self.bump();
            traits.push(self.ident("a trait name")?);
            while self.peek().kind == TokenKind::Comma {
                self.bump();
                traits.push(self.ident("a trait name")?);
            }
            self.expect(TokenKind::LBrace, "`,` or `{`")?;
        } else {
            self.expect(TokenKind::LBrace, "`:` or `{`")?;
        }
        let mut properties = Vec::new();
        let mut declared = Vec::new();
        let mut firsts = Vec::new();
        let mut bindings = Vec::new();
        let mut handlers = Vec::new();
        let mut methods = Vec::new();
        while self.peek().kind != TokenKind::RBrace {
            if self.at_keyword("on") {
                handlers.push(self.handler()?);
            } else if self.at_keyword("method")
                && self.tokens[self.pos + 1].kind == TokenKind::Ident
            {
                methods.push(self.method_decl()?);
            } else if self.at_keyword("var") || self.at_keyword("let") {
                bindings.push(self.binding()?);
            } else if self.peek().kind == TokenKind::Var {
                firsts.push(self.first_value()?);
            } else if self.at_keyword("property")
                && self.tokens[self.pos + 1].kind == TokenKind::Ident
            {
                declared.push(self.property_decl()?);
            } else {
                let name = self.ident("`let`, `on`, `var`, a property name or `}`")?;
                properties.push(self.property(name)?);
            }
        }
        self.bump();
        Ok(ObjectDecl {
            modifier,
            name,
            traits,
            properties,
            declared,
            methods,
            firsts,
            bindings,
            handlers,
        })
    }

    /// `method NAME() { STATEMENT ... }`
    fn method_decl(&mut self) -> Result<Method, Diagnostic> {
        self.bump();
        let name = self.ident("a method name")?;
        self.expect(TokenKind::LParen, "`(`")?;
        if self.peek().kind != TokenKind::RParen {
            return Err(self
                .unexpected("`)`")
                .with_note("methods cannot have parameters yet"));
        }
        self.bump();
        let body = self.block()?;
        Ok(Method { name, body })
    }

    /// `property NAME : TYPE;` or `property NAME : TYPE = VALUE;`
    fn property_decl(&mut self) -> Result<PropertyDecl, Diagnostic> {
        self.bump();
        let name = self.ident("a property name")?;
        self.expect(TokenKind::Colon, "`:`")?;
        let written = self.ident("a type")?;
        let ty = PropertyType::ALL
            .into_iter()
            .find(|ty| ty.name() == written.name);
        let Some(ty) = ty else {
            return Err(
                Diagnostic::error(format!("`{}` is not a property's type", written.name))
                    .with_span(written.span)
                    .with_note("the types are `object`, `room`, `view`, `string` and `integer`"),
            );
        };
        let value = if self.peek().kind == TokenKind::Eq {
            self.bump();
            let value = self.expr()?;
            self.expect(TokenKind::Semi, "`;`")?;
            Some(value)
        } else {
            self.expect(TokenKind::Semi, "`=` or `;`")?;
            None
        };
        Ok(PropertyDecl { name, ty, value })
    }

    /// The rest of `self.NAME` if `name` is `self`, and `NAME` is a property
    /// and not a method being called. Otherwise `name` itself.
    fn self_property(&mut self, name: Ident) -> Result<Ident, Diagnostic> {
        // The last token is the end of the file, which is none of these.
        if name.name != "self"
            || self.peek().kind != TokenKind::Dot
            || self.tokens[self.pos + 1].kind != TokenKind::Ident
            || self.tokens[self.pos + 2].kind == TokenKind::LParen
        {
            return Ok(name);
        }
        self.bump();
        let property = self.ident("a property name")?;
        let name = Ident {
            name: format!("self.{}", property.name),
            span: name.span.to(property.span),
        };
        if self.peek().kind == TokenKind::Dot && self.tokens[self.pos + 1].kind == TokenKind::Var {
            return Err(Diagnostic::error(format!(
                "the variables of `{}` cannot be used yet",
                name.name
            ))
            .with_span(name.span.to(self.tokens[self.pos + 1].span))
            .with_note("which variables it has depends on which object it is"));
        }
        Ok(name)
    }

    /// `$NAME = VALUE;` directly in an object or a trait.
    fn first_value(&mut self) -> Result<FirstValue, Diagnostic> {
        let token = self.bump();
        if self.peek().kind != TokenKind::Eq {
            return Err(self.unexpected("`=`").with_note(
                "this gives the first value of a variable that a trait declares; \
                 what happens as the game runs goes in a handler",
            ));
        }
        self.bump();
        let value = self.expr()?;
        self.expect(TokenKind::Semi, "`;`")?;
        Ok(FirstValue {
            name: Ident {
                name: self.text(token).to_string(),
                span: token.span,
            },
            value,
        })
    }

    /// An error for a room or an area, `kind`, that lists traits.
    fn no_traits(&self, kind: &str) -> Result<(), Diagnostic> {
        if self.peek().kind != TokenKind::Colon {
            return Ok(());
        }
        Err(Diagnostic::error(format!("{kind} cannot have traits yet"))
            .with_span(self.peek().span)
            .with_note("only objects and other traits can"))
    }

    /// `verb NAME { PROPERTY = VALUE; ... default { ... } }`
    fn verb(&mut self) -> Result<VerbDecl, Diagnostic> {
        self.bump();
        let name = self.ident("a verb name")?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut properties = Vec::new();
        let mut defaults = Vec::new();
        while self.peek().kind != TokenKind::RBrace {
            if self.at_keyword("default") {
                let span = self.bump().span;
                let body = self.block()?;
                defaults.push(DefaultBlock { span, body });
            } else if self.at_keyword("on") {
                return Err(Diagnostic::error("a verb cannot have handlers")
                    .with_span(self.peek().span)
                    .with_note("what a verb does when nothing responds is its `default` block"));
            } else {
                let name = self.ident("`default`, `grammar` or `}`")?;
                properties.push(self.property(name)?);
            }
        }
        self.bump();
        Ok(VerbDecl {
            name,
            properties,
            defaults,
        })
    }

    /// A resource declaration, `KIND NAME { PROPERTY = VALUE; ... }`, where
    /// `kind` is the keyword, such as `picture`.
    fn resource(&mut self, kind: &str) -> Result<ResourceDecl, Diagnostic> {
        self.bump();
        let name = self.ident(&format!("a {kind} name"))?;
        let properties = self.properties()?;
        Ok(ResourceDecl { name, properties })
    }

    /// A block of property assignments: `{ PROPERTY = VALUE; ... }`
    fn properties(&mut self) -> Result<Vec<Property>, Diagnostic> {
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut properties = Vec::new();
        while self.peek().kind != TokenKind::RBrace {
            let name = self.ident("a property name or `}`")?;
            properties.push(self.property(name)?);
        }
        self.bump();
        Ok(properties)
    }

    /// The rest of a property assignment, after its name.
    fn property(&mut self, name: Ident) -> Result<Property, Diagnostic> {
        self.expect(TokenKind::Eq, "`=`")?;
        let value = self.expr()?;
        let mut more = Vec::new();
        while self.peek().kind == TokenKind::Comma {
            if !LISTS.contains(&name.name.as_str()) {
                return Err(Diagnostic::error(format!(
                    "property `{}` takes one value, not a list",
                    name.name
                ))
                .with_span(self.peek().span)
                .with_note("only `words` and a verb's `grammar` take a list, of values separated by commas"));
            }
            self.bump();
            more.push(self.expr()?);
        }
        self.expect(TokenKind::Semi, "`;`")?;
        Ok(Property { name, value, more })
    }

    fn room(&mut self) -> Result<RoomDecl, Diagnostic> {
        self.bump();
        let name = self.ident("a room name")?;
        self.no_traits("a room")?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut properties = Vec::new();
        let mut bindings = Vec::new();
        let mut handlers = Vec::new();
        while self.peek().kind != TokenKind::RBrace {
            if self.at_keyword("on") {
                handlers.push(self.handler()?);
            } else if self.at_keyword("var") || self.at_keyword("let") {
                bindings.push(self.binding()?);
            } else if self.at_keyword("use") && self.tokens[self.pos + 1].kind != TokenKind::Eq {
                return Err(nested_use(self.peek().span));
            } else {
                let name = self.ident("`let`, `on`, `var`, a property name or `}`")?;
                properties.push(self.property(name)?);
            }
        }
        self.bump();
        Ok(RoomDecl {
            name,
            properties,
            bindings,
            handlers,
        })
    }

    /// `use NAME::NAME::...;`
    fn use_item(&mut self) -> Result<Use, Diagnostic> {
        let keyword = self.bump();
        let mut path = vec![self.ident("a file name")?];
        while self.peek().kind == TokenKind::ColonColon {
            self.bump();
            path.push(self.ident("a file or directory name")?);
        }
        let semi = self.expect(TokenKind::Semi, "`::` or `;`")?;
        Ok(Use {
            path,
            span: keyword.span.to(semi.span),
        })
    }

    /// `on EVENT { STATEMENT ... }`, or `on EVENT(ARGUMENT, ...) { ... }`.
    /// The checker says which events take arguments.
    fn handler(&mut self) -> Result<Handler, Diagnostic> {
        let on = self.bump().span;
        let event = self.ident("an event name")?;
        let args = if self.peek().kind == TokenKind::LParen {
            let open = self.peek().span;
            let (values, close) = self.arg_list(true)?;
            Some(HandlerArgs {
                values,
                span: open.to(close),
            })
        } else {
            None
        };
        let body = self.block()?;
        Ok(Handler {
            on,
            event,
            args,
            body,
        })
    }

    /// `area NAME { ... }`, which may contain bindings, rooms, other areas
    /// and handlers.
    fn area(&mut self) -> Result<AreaDecl, Diagnostic> {
        let keyword = self.bump();
        self.enter(keyword.span)?;
        let name = self.ident("an area name")?;
        self.no_traits("an area")?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut items = Vec::new();
        let mut handlers = Vec::new();
        loop {
            let token = self.peek();
            if token.kind == TokenKind::RBrace {
                break;
            }
            let word = if token.kind == TokenKind::Ident {
                self.text(token)
            } else {
                ""
            };
            let word = if self.at_modified_object() {
                "object"
            } else {
                word
            };
            match word {
                "room" => items.push(Item::Room(self.room()?)),
                "area" => items.push(Item::Area(self.area()?)),
                "var" | "let" => items.push(Item::Binding(self.binding()?)),
                "on" => handlers.push(self.handler()?),
                "use" => return Err(nested_use(token.span)),
                "import" => return Err(import(token.span)),
                "object" | "picture" | "trait" | "view" | "verb" => {
                    return Err(Diagnostic::error(format!(
                        "declaring {} {word} in an area is not supported yet",
                        if word == "object" { "an" } else { "a" }
                    ))
                    .with_span(token.span)
                    .with_note(
                        "objects, pictures, traits, verbs and views are declared at the top level",
                    ));
                }
                _ if OTHER_DECLARATIONS.contains(&word) => {
                    return Err(other_declaration(word, token.span));
                }
                _ => return Err(self.unexpected("`area`, `let`, `on`, `room`, `var` or `}`")),
            }
        }
        self.bump();
        self.leave();
        Ok(AreaDecl {
            name,
            items,
            handlers,
        })
    }

    /// `var $NAME = VALUE;` or `let $NAME = VALUE;`
    fn binding(&mut self) -> Result<Binding, Diagnostic> {
        let keyword = self.bump();
        let mutable = self.text(keyword) == "var";
        let token = self.peek();
        if token.kind != TokenKind::Var {
            let diagnostic = self.unexpected("a variable name");
            return Err(if token.kind == TokenKind::Ident {
                diagnostic.with_note(format!(
                    "variable names start with `$`, as in `${}`",
                    self.text(token)
                ))
            } else {
                diagnostic
            });
        }
        self.bump();
        let name = Ident {
            name: self.text(token).to_string(),
            span: token.span,
        };
        if self.peek().kind != TokenKind::Eq {
            let diagnostic = self.unexpected("`=`");
            return Err(if self.peek().kind == TokenKind::Semi {
                diagnostic.with_note("every variable must be given a value when it is declared")
            } else {
                diagnostic
            });
        }
        self.bump();
        let value = self.expr()?;
        self.expect(TokenKind::Semi, "`;`")?;
        Ok(Binding {
            keyword: keyword.span,
            mutable,
            name,
            value,
        })
    }

    fn block(&mut self) -> Result<Vec<Stmt>, Diagnostic> {
        let open = self.expect(TokenKind::LBrace, "`{`")?;
        self.enter(open.span)?;
        let mut body = Vec::new();
        while self.peek().kind != TokenKind::RBrace {
            body.push(self.stmt()?);
        }
        self.bump();
        self.leave();
        Ok(body)
    }

    fn stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let token = self.peek();
        if token.kind == TokenKind::Var {
            return Ok(Stmt::Assign(self.assign(None)?));
        }
        if token.kind == TokenKind::LBrace {
            let body = self.block()?;
            return Ok(Stmt::Block(Block {
                open: token.span,
                body,
            }));
        }
        if token.kind == TokenKind::Ident {
            match self.text(token) {
                "if" => return Ok(Stmt::If(self.if_stmt()?)),
                "else" => {
                    return Err(Diagnostic::error("`else` without `if`")
                        .with_span(token.span)
                        .with_note("`else` must follow the closing `}` of an `if`"));
                }
                "var" | "let" => return Ok(Stmt::Binding(self.binding()?)),
                // Followed by anything else, it is a misused name.
                "with" if self.tokens[self.pos + 1].kind == TokenKind::Ident => {
                    return Ok(Stmt::With(self.with_stmt()?));
                }
                _ => {}
            }
        }
        let name = self.ident("a statement or `}`")?;
        let name = self.self_property(name)?;
        let next = self.peek();
        if name.name.starts_with("self.")
            && (next.kind == TokenKind::Eq
                || ASSIGNMENTS.iter().any(|(kind, _)| *kind == next.kind))
        {
            return Err(
                Diagnostic::error(format!("`{}` cannot be changed", name.name))
                    .with_span(name.span)
                    .with_note(
                        "a property never changes as the game runs; what changes is a variable, \
                         whose name starts with `$`",
                    ),
            );
        }
        if next.kind == TokenKind::Eq {
            return Ok(Stmt::SetProperty(self.property(name)?));
        }
        if ASSIGNMENTS.iter().any(|(kind, _)| *kind == next.kind) {
            return Err(
                Diagnostic::error("a property can only be assigned with `=`")
                    .with_span(next.span)
                    .with_note(format!(
                        "`{}` has no sigil, so it names a property, not a variable",
                        name.name
                    )),
            );
        }
        if next.kind == TokenKind::Dot {
            self.bump();
            if self.peek().kind == TokenKind::Var {
                return Ok(Stmt::Assign(self.assign(Some(name))?));
            }
            let method = self.method()?;
            let (args, close) = self.args()?;
            return Ok(Stmt::Method(MethodCall {
                span: Span::new(name.span.start, close.end),
                receiver: name,
                method,
                args,
            }));
        }
        if next.kind == TokenKind::ColonColon {
            self.bump();
            let method = self.method()?;
            let (args, close) = self.args()?;
            return Ok(Stmt::Supplied(SuppliedCall {
                span: Span::new(name.span.start, close.end),
                supplier: name,
                method,
                args,
            }));
        }
        let (args, close) = self.args()?;
        Ok(Stmt::Call(Call {
            span: Span::new(name.span.start, close.end),
            callee: name,
            args,
        }))
    }

    /// The name of a method being called.
    fn method(&mut self) -> Result<Ident, Diagnostic> {
        let method = self.ident("a method name")?;
        if method.name == SUSPEND_CONTROL {
            return Err(Diagnostic::error(format!(
                "`{SUSPEND_CONTROL}` can only be used in a `with` statement"
            ))
            .with_span(method.span)
            .with_note(
                "write `with ego.suspend_control { ... }`, which gives control back to the \
                 player by itself",
            ));
        }
        Ok(method)
    }

    /// `with OBJECT.METHOD { ... }`
    fn with_stmt(&mut self) -> Result<With, Diagnostic> {
        let keyword = self.bump();
        let receiver = self.ident("a name")?;
        self.expect(TokenKind::Dot, "`.`")?;
        let method = self.ident("a method name")?;
        if self.peek().kind == TokenKind::LParen {
            return Err(Diagnostic::error(
                "a `with` statement has no parentheses after the method",
            )
            .with_span(self.peek().span)
            .with_note("write `with ego.suspend_control { ... }`"));
        }
        let span = keyword.span.to(method.span);
        let body = self.block()?;
        Ok(With {
            receiver,
            method,
            body,
            span,
        })
    }

    /// The rest of an assignment, from the variable's name, to a binding of
    /// `object` if it is given.
    fn assign(&mut self, object: Option<Ident>) -> Result<Assign, Diagnostic> {
        let token = self.bump();
        if self.peek().kind == TokenKind::Dot {
            return Err(
                Diagnostic::error("a method can only be called on an object's name")
                    .with_span(token.span)
                    .with_note("variables cannot hold objects yet"),
            );
        }
        let target = Ident {
            name: self.text(token).to_string(),
            span: token.span,
        };
        let op_token = self.peek();
        let Some(&(_, op)) = ASSIGNMENTS.iter().find(|(kind, _)| *kind == op_token.kind) else {
            return Err(self.unexpected("`=`, `+=`, `-=`, `*=`, `/=` or `%=`"));
        };
        self.bump();
        let value = self.expr()?;
        self.expect(TokenKind::Semi, "`;`")?;
        Ok(Assign {
            object,
            target,
            op,
            op_span: op_token.span,
            value,
        })
    }

    fn if_stmt(&mut self) -> Result<If, Diagnostic> {
        let mut branches = Vec::new();
        loop {
            let keyword = self.bump().span;
            let condition = self.expr()?;
            let body = self.block()?;
            branches.push(Branch {
                keyword,
                condition,
                body,
            });
            if !self.at_keyword("else") {
                return Ok(If {
                    branches,
                    otherwise: None,
                });
            }
            self.bump();
            if !self.at_keyword("if") {
                return Ok(If {
                    branches,
                    otherwise: Some(self.block()?),
                });
            }
        }
    }

    /// The parenthesized arguments of a call and the statement's `;`,
    /// returning the arguments and the closing parenthesis.
    /// The arguments of a call statement, and its `;`. Returns the closing
    /// parenthesis.
    fn args(&mut self) -> Result<(Vec<Expr>, Span), Diagnostic> {
        let (args, close) = self.arg_list(true)?;
        self.expect(TokenKind::Semi, "`;`")?;
        Ok((args, close))
    }

    /// A parenthesized argument list. Each argument of a statement is a
    /// whole expression; those of a call in an expression are part of it,
    /// and count towards its operators.
    fn arg_list(&mut self, statement: bool) -> Result<(Vec<Expr>, Span), Diagnostic> {
        self.expect(TokenKind::LParen, "`(`")?;
        let mut args = Vec::new();
        let close = if self.peek().kind == TokenKind::RParen {
            self.bump()
        } else {
            loop {
                args.push(if statement {
                    self.expr()?
                } else {
                    self.binary(0)?
                });
                if self.peek().kind != TokenKind::Comma {
                    break self.expect(TokenKind::RParen, "`,` or `)`")?;
                }
                self.bump();
            }
        };
        Ok((args, close.span))
    }

    /// A whole expression. Parenthesized expressions inside it are part of
    /// it, not separate expressions.
    fn expr(&mut self) -> Result<Expr, Diagnostic> {
        self.operators = 0;
        self.binary(0)
    }

    /// An expression whose binary operators, outside parentheses, have at
    /// least the precedence at `min` in [`PRECEDENCE`]. The right operand of
    /// an operator only takes operators of higher precedence, so operators
    /// of equal precedence associate to the left.
    fn binary(&mut self, min: usize) -> Result<Expr, Diagnostic> {
        let mut lhs = self.unary()?;
        loop {
            let token = self.peek();
            let Some((level, op)) = binary_op(token.kind).filter(|&(level, _)| level >= min) else {
                return Ok(lhs);
            };
            self.bump();
            self.operators += 1;
            if self.operators > MAX_OPERATORS {
                return Err(Diagnostic::error("expression is too long")
                    .with_span(token.span)
                    .with_note(format!(
                        "an expression can have at most {MAX_OPERATORS} operators"
                    )));
            }
            let rhs = self.binary(level + 1)?;
            lhs = Expr::Binary {
                op,
                op_span: token.span,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
    }

    fn unary(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.peek();
        match token.kind {
            TokenKind::Bang => {
                self.bump();
                self.enter(token.span)?;
                let operand = self.unary()?;
                self.leave();
                Ok(Expr::Not {
                    op_span: token.span,
                    operand: Box::new(operand),
                })
            }
            TokenKind::Minus => Err(self
                .unexpected("a value")
                .with_note("there are no negative numbers or unary minus")),
            _ => self.primary(),
        }
    }

    fn primary(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.peek();
        match token.kind {
            TokenKind::Str => {
                self.bump();
                Ok(Expr::Str {
                    parts: lexer::string_parts(self.files, token.span)?,
                    span: token.span,
                })
            }
            TokenKind::Int => {
                self.bump();
                Ok(Expr::Int {
                    digits: self.text(token).to_string(),
                    span: token.span,
                })
            }
            TokenKind::Ident if matches!(self.text(token), "true" | "false") => {
                self.bump();
                Ok(Expr::Bool {
                    value: self.text(token) == "true",
                    span: token.span,
                })
            }
            TokenKind::Ident => {
                let name = self.ident("a name")?;
                let name = self.self_property(name)?;
                if self.peek().kind != TokenKind::Dot {
                    return Ok(Expr::Name(name));
                }
                self.bump();
                let token = self.peek();
                if token.kind == TokenKind::Var {
                    self.bump();
                    return Ok(Expr::ObjectVar {
                        object: name,
                        name: Ident {
                            name: self.text(token).to_string(),
                            span: token.span,
                        },
                    });
                }
                let method = self.method()?;
                let open = self.peek().span;
                self.enter(open)?;
                let (args, close) = self.arg_list(false)?;
                self.leave();
                Ok(Expr::Method(MethodCall {
                    span: name.span.to(close),
                    receiver: name,
                    method,
                    args,
                }))
            }
            TokenKind::Var => {
                self.bump();
                Ok(Expr::Var(Ident {
                    name: self.text(token).to_string(),
                    span: token.span,
                }))
            }
            TokenKind::LParen => {
                self.bump();
                self.enter(token.span)?;
                let inner = self.binary(0)?;
                let close = self.expect(TokenKind::RParen, "`)`")?;
                self.leave();
                Ok(Expr::Group {
                    inner: Box::new(inner),
                    span: token.span.to(close.span),
                })
            }
            _ => Err(self.unexpected("a value")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{StrPart, Written};
    use crate::source::SourceFile;

    fn parse_text(text: &str) -> Result<Program, Diagnostic> {
        let files = SourceMap::from(SourceFile::new("t.qv", text));
        parse_file(&files, files.main_id())
    }

    /// A file placed after another, so that its spans' offsets differ from
    /// its local byte offsets: tokens, names and string literals must all be
    /// read through the map.
    #[test]
    fn spans_of_a_placed_file_are_read_through_the_map() {
        let mut files = SourceMap::new();
        let main = files.add(SourceFile::new("main.qv", "// main\n"));
        let text = "room beach { on enter { print(\"Hé, \\$ $n ${m}!\"); } }";
        let other = files.add(SourceFile::new("other.qv", text));
        files.place(main, crate::source::Local::new(0, 8));
        let base = files.place(other, crate::source::Local::new(0, text.len()));
        assert_ne!(base, 0);
        let program = parse_file(&files, other).unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room")
        };
        assert_eq!(room.name.span, Span::new(base + 5, base + 10));
        assert_eq!(files.slice(room.name.span), "beach");
        let Expr::Str { parts, .. } = &call(&room.handlers[0].body[0]).args[0] else {
            panic!("expected a string")
        };
        let StrPart::Text(written) = &parts[0] else {
            panic!("expected text")
        };
        assert_eq!(written.text, "Hé, $ ");
        let shown: Vec<&str> = written
            .spans
            .iter()
            .map(|&span| files.slice(span))
            .collect();
        assert_eq!(shown, ["H", "é", ",", " ", "\\$", " "]);
        let names: Vec<(&str, &str)> = parts
            .iter()
            .filter_map(|part| match part {
                StrPart::Var(name) => Some((name.name.as_str(), files.slice(name.span))),
                StrPart::Text(_) => None,
            })
            .collect();
        assert_eq!(names, [("$n", "$n"), ("$m", "${m}")]);
        // A lexical error is located in the placed file too.
        let mut files = SourceMap::new();
        let main = files.add(SourceFile::new("main.qv", "// main\n"));
        let other = files.add(SourceFile::new("other.qv", "room # {}"));
        files.place(main, crate::source::Local::new(0, 8));
        let base = files.place(other, crate::source::Local::new(0, 9));
        let error = parse_file(&files, other).unwrap_err();
        assert_eq!(error.span, Some(Span::new(base + 5, base + 6)));
    }

    fn call(stmt: &Stmt) -> &Call {
        match stmt {
            Stmt::Call(call) => call,
            other => panic!("expected a call, found {other:?}"),
        }
    }

    fn ident(name: &str, start: usize) -> Ident {
        Ident {
            name: name.to_string(),
            span: Span::new(start, start + name.len()),
        }
    }

    #[test]
    fn hello_world() {
        let text = "object ego { location = hello; }\n\
                    room hello { on enter { print(\"Hi\"); quit(); } }";
        let program = parse_text(text).unwrap();
        assert_eq!(
            program.items[0],
            Item::Object(ObjectDecl {
                modifier: None,
                name: ident("ego", 7),
                properties: vec![Property {
                    name: ident("location", 13),
                    value: Expr::Name(ident("hello", 24)),
                    more: Vec::new(),
                }],
                traits: Vec::new(),
                bindings: Vec::new(),
                declared: Vec::new(),
                methods: Vec::new(),
                firsts: Vec::new(),
                handlers: Vec::new(),
            })
        );
        let Item::Room(room) = &program.items[1] else {
            panic!("expected a room");
        };
        assert_eq!(room.name, ident("hello", 38));
        let handler = &room.handlers[0];
        assert_eq!(handler.event.name, "enter");
        assert_eq!(handler.body.len(), 2);
        assert_eq!(
            call(&handler.body[0]).args,
            [Expr::Str {
                parts: vec![StrPart::Text(Written::plain("Hi", 64))],
                span: Span::new(63, 67),
            }]
        );
        assert_eq!(call(&handler.body[1]).callee.name, "quit");
        assert!(call(&handler.body[1]).args.is_empty());
        let span = call(&handler.body[0]).span;
        assert_eq!(&text[span.start..span.end], "print(\"Hi\")");
    }

    #[test]
    fn empty_program_and_bodies() {
        assert!(parse_text("").unwrap().items.is_empty());
        assert_eq!(
            parse_text("object a {} room b {} room c { on enter {} }")
                .unwrap()
                .items
                .len(),
            3
        );
    }

    #[test]
    fn pictures_and_room_properties() {
        let text = "picture p { file = \"p.agp\"; }\n\
                    room r { picture = p; on enter {} other = \"x\"; }";
        let program = parse_text(text).unwrap();
        assert_eq!(
            program.items[0],
            Item::Picture(ResourceDecl {
                name: ident("p", 8),
                properties: vec![Property {
                    name: ident("file", 12),
                    value: Expr::Str {
                        parts: vec![StrPart::Text(Written::plain("p.agp", 20))],
                        span: Span::new(19, 26),
                    },
                    more: Vec::new(),
                }],
            })
        );
        let Item::Room(room) = &program.items[1] else {
            panic!("expected a room");
        };
        assert_eq!(room.properties.len(), 2);
        assert_eq!(room.properties[0].value, Expr::Name(ident("p", 49)));
        assert_eq!(room.properties[1].name.name, "other");
        assert_eq!(room.handlers.len(), 1);
    }

    #[test]
    fn views() {
        let program = parse_text("view v { file = \"v.agv\"; } view w {}").unwrap();
        assert_eq!(
            program.items[0],
            Item::View(ResourceDecl {
                name: ident("v", 5),
                properties: vec![Property {
                    name: ident("file", 9),
                    value: Expr::Str {
                        parts: vec![StrPart::Text(Written::plain("v.agv", 17))],
                        span: Span::new(16, 23),
                    },
                    more: Vec::new(),
                }],
            })
        );
        assert_eq!(
            program.items[1],
            Item::View(ResourceDecl {
                name: ident("w", 32),
                properties: Vec::new(),
            })
        );
        assert_eq!(
            parse_text("view").unwrap_err().message,
            "expected a view name, found end of file"
        );
    }

    #[test]
    fn integer_values() {
        let program = parse_text(
            "object ego { x = 80; y = 18446744073709551615; z = 18446744073709551616; }",
        )
        .unwrap();
        let Item::Object(ego) = &program.items[0] else {
            panic!("expected an object");
        };
        assert_eq!(
            ego.properties[0].value,
            Expr::Int {
                digits: "80".to_string(),
                span: Span::new(17, 19),
            }
        );
        // Literals are kept exactly, however large: u64::MAX and one more.
        let digits = |i: usize| match &ego.properties[i].value {
            Expr::Int { digits, .. } => digits.clone(),
            other => panic!("expected an integer, found {other:?}"),
        };
        assert_eq!(digits(1), "18446744073709551615");
        assert_eq!(digits(2), "18446744073709551616");
    }

    #[test]
    fn multiple_arguments() {
        let program = parse_text("room r { on enter { f(a, \"b\", c); } }").unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room");
        };
        assert_eq!(call(&room.handlers[0].body[0]).args.len(), 3);
    }

    #[test]
    fn syntax_errors() {
        let cases = [
            (
                "hello",
                "expected `area`, `let`, `object`, `picture`, `room`, `trait`, `use`, `var`, `verb` or `view`, found `hello`",
            ),
            (
                "\"x\"",
                "expected `area`, `let`, `object`, `picture`, `room`, `trait`, `use`, `var`, `verb` or `view`, found a string literal",
            ),
            ("object", "expected an object name, found end of file"),
            (
                "object ego location",
                "expected `:` or `{`, found `location`",
            ),
            (
                "object ego { location hello; }",
                "expected `=`, found `hello`",
            ),
            ("object ego { location = ; }", "expected a value, found `;`"),
            ("object ego { location = a }", "expected `;`, found `}`"),
            ("room r { picture p; }", "expected `=`, found `p`"),
            (
                "object ego { 1 = 2; }",
                "expected `let`, `on`, `var`, a property name or `}`, found an integer literal",
            ),
            (
                "room r { \"p\" }",
                "expected `let`, `on`, `var`, a property name or `}`, found a string literal",
            ),
            ("picture", "expected a picture name, found end of file"),
            ("picture p file", "expected `{`, found `file`"),
            ("picture p { on enter {} }", "expected `=`, found `enter`"),
            (
                "room r { on enter { print(\"a\") } }",
                "expected `;`, found `}`",
            ),
            (
                "room r { on enter { print(\"a\" \"b\"); } }",
                "expected `,` or `)`, found a string literal",
            ),
            ("room r { on enter { print; } }", "expected `(`, found `;`"),
            (
                "room r { on enter {",
                "expected a statement or `}`, found end of file",
            ),
        ];
        for (text, message) in cases {
            assert_eq!(parse_text(text).unwrap_err().message, message, "{text}");
        }
    }

    /// Shows an expression with every operation parenthesized.
    fn show(expr: &Expr) -> String {
        match expr {
            Expr::Str { parts, .. } => format!("{parts:?}"),
            Expr::Int { digits, .. } => digits.clone(),
            Expr::Bool { value, .. } => value.to_string(),
            Expr::Name(ident) | Expr::Var(ident) | Expr::Given { name: ident, .. } => {
                ident.name.clone()
            }
            Expr::ObjectVar { object, name } => format!("{}.{}", object.name, name.name),
            Expr::Not { operand, .. } => format!("!{}", show(operand)),
            Expr::Binary { op, lhs, rhs, .. } => {
                format!("({} {} {})", show(lhs), op.symbol(), show(rhs))
            }
            Expr::Group { inner, .. } => format!("[{}]", show(inner)),
            Expr::Method(call) => format!(
                "{}.{}({})",
                call.receiver.name,
                call.method.name,
                call.args.iter().map(show).collect::<Vec<_>>().join(", ")
            ),
        }
    }

    /// Parses `text` as the value of a global binding.
    fn parse_expr(text: &str) -> Expr {
        let program = parse_text(&format!("var $v = {text};")).unwrap();
        let Item::Binding(binding) = &program.items[0] else {
            panic!("expected a binding");
        };
        binding.value.clone()
    }

    #[test]
    fn bindings() {
        let text = "let $bonus = 5; room r { var $tries = 1; on enter {} let $b = true; }";
        let program = parse_text(text).unwrap();
        assert_eq!(
            program.items[0],
            Item::Binding(Binding {
                keyword: Span::new(0, 3),
                mutable: false,
                name: ident("$bonus", 4),
                value: Expr::Int {
                    digits: "5".to_string(),
                    span: Span::new(13, 14),
                },
            })
        );
        let Item::Room(room) = &program.items[1] else {
            panic!("expected a room");
        };
        assert_eq!(room.bindings.len(), 2);
        assert!(room.bindings[0].mutable);
        assert_eq!(room.bindings[0].name, ident("$tries", 29));
        assert_eq!(room.bindings[0].keyword, Span::new(25, 28));
        assert!(!room.bindings[1].mutable);
        assert_eq!(
            room.bindings[1].value,
            Expr::Bool {
                value: true,
                span: Span::new(62, 66),
            }
        );
        assert_eq!(room.handlers.len(), 1);
    }

    #[test]
    fn precedence_and_associativity() {
        let cases = [
            ("1 + 2 * 3", "(1 + (2 * 3))"),
            ("1 * 2 + 3", "((1 * 2) + 3)"),
            ("1 - 2 - 3", "((1 - 2) - 3)"),
            ("8 / 4 % 3 * 2", "(((8 / 4) % 3) * 2)"),
            ("$a + 1 < $b * 2", "(($a + 1) < ($b * 2))"),
            ("$a < $b == $c >= $d", "(($a < $b) == ($c >= $d))"),
            ("$a == $b != $c", "(($a == $b) != $c)"),
            ("$a && $b || $c && $d", "(($a && $b) || ($c && $d))"),
            ("$a || $b || $c", "(($a || $b) || $c)"),
            ("!$a && !!$b == false", "(!$a && (!!$b == false))"),
            ("!($a == 1)", "![($a == 1)]"),
            ("($a + 1) * 2", "([($a + 1)] * 2)"),
            ("$a<=$b>$c", "(($a <= $b) > $c)"),
        ];
        for (text, shown) in cases {
            assert_eq!(show(&parse_expr(text)), shown, "{text}");
        }
    }

    #[test]
    fn expression_spans() {
        let expr = parse_expr("($a + 1) * !$b");
        // `var $v = ` is 9 bytes.
        assert_eq!(expr.span(), Span::new(9, 23));
        let Expr::Binary {
            op,
            op_span,
            lhs,
            rhs,
        } = expr
        else {
            panic!("expected a binary operation");
        };
        assert_eq!(op, BinaryOp::Mul);
        assert_eq!(op_span, Span::new(18, 19));
        assert_eq!(lhs.span(), Span::new(9, 17));
        assert_eq!(rhs.span(), Span::new(20, 23));
    }

    #[test]
    fn property_assignments() {
        let text = "room r { on draw { picture = dark; if $a { picture = lit; } } }";
        let program = parse_text(text).unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room");
        };
        let handler = &room.handlers[0];
        assert_eq!(handler.event.name, "draw");
        let Stmt::SetProperty(property) = &handler.body[0] else {
            panic!("expected a property assignment");
        };
        assert_eq!(property.name, ident("picture", 19));
        assert_eq!(show(&property.value), "dark");
        let Stmt::If(chain) = &handler.body[1] else {
            panic!("expected an `if`");
        };
        assert!(matches!(chain.branches[0].body[..], [Stmt::SetProperty(_)]));

        let (message, at) = error_at("room r { on enter { picture += 1; } }");
        assert_eq!(message, "a property can only be assigned with `=`");
        assert_eq!(at, "+=");
        let (message, at) = error_at("room r { on enter { picture = dark } }");
        assert_eq!(message, "expected `;`, found `}`");
        assert_eq!(at, "}");
    }

    #[test]
    fn statements() {
        let text = "room r { on enter { \
                        $a = 1; $a += 2; $a -= 3; $a *= 4; $a /= 5; $a %= 6; \
                        if $a == 1 { print(\"x\"); } else if !$b { } else { quit(); } \
                        if $c {} \
                    } }";
        let program = parse_text(text).unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room");
        };
        let body = &room.handlers[0].body;
        let ops: Vec<Option<BinaryOp>> = body[..6]
            .iter()
            .map(|stmt| match stmt {
                Stmt::Assign(assign) => {
                    assert_eq!(assign.target.name, "$a");
                    assign.op
                }
                other => panic!("expected an assignment, found {other:?}"),
            })
            .collect();
        assert_eq!(
            ops,
            [
                None,
                Some(BinaryOp::Add),
                Some(BinaryOp::Sub),
                Some(BinaryOp::Mul),
                Some(BinaryOp::Div),
                Some(BinaryOp::Rem),
            ]
        );
        let Stmt::Assign(assign) = &body[1] else {
            unreachable!()
        };
        assert_eq!(&text[assign.op_span.start..assign.op_span.end], "+=");

        let Stmt::If(chain) = &body[6] else {
            panic!("expected an `if`");
        };
        let [first, second] = &chain.branches[..] else {
            panic!("expected two branches");
        };
        assert_eq!(&text[first.keyword.start..first.keyword.end], "if");
        assert_eq!(show(&first.condition), "($a == 1)");
        assert_eq!(first.body.len(), 1);
        assert_eq!(&text[second.keyword.start..second.keyword.end], "if");
        assert_eq!(show(&second.condition), "!$b");
        assert!(second.body.is_empty());
        let Some(last) = &chain.otherwise else {
            panic!("expected `else`");
        };
        assert_eq!(call(&last[0]).callee.name, "quit");
        let Stmt::If(plain) = &body[7] else {
            panic!("expected an `if`");
        };
        assert_eq!(plain.branches.len(), 1);
        assert!(plain.otherwise.is_none());
        assert_eq!(body.len(), 8);
    }

    #[test]
    fn method_calls() {
        let text = "room r { on enter { crab.show(1 + 2, $y); gull.wave(); } }";
        let program = parse_text(text).unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room");
        };
        let [Stmt::Method(show_call), Stmt::Method(wave)] = &room.handlers[0].body[..] else {
            panic!("unexpected statements: {:?}", room.handlers[0].body);
        };
        assert_eq!(show_call.receiver, ident("crab", 20));
        assert_eq!(show_call.method, ident("show", 25));
        assert_eq!(
            show_call.args.iter().map(show).collect::<Vec<_>>(),
            ["(1 + 2)", "$y"]
        );
        assert_eq!(
            &text[show_call.span.start..show_call.span.end],
            "crab.show(1 + 2, $y)"
        );
        assert_eq!(wave.method.name, "wave");
        assert!(wave.args.is_empty());
        for (body, message) in [
            ("crab.(1);", "expected a method name, found `(`"),
            ("crab.show;", "expected `(`, found `;`"),
            ("crab.show(1, 2)", "expected `;`, found `}`"),
            ("crab.show.now(1);", "expected `(`, found `.`"),
        ] {
            let text = format!("room r {{ on enter {{ {body} }} }}");
            assert_eq!(parse_text(&text).unwrap_err().message, message, "{body}");
        }
        // Variables cannot hold objects.
        let error = parse_text("room r { on enter { $crab.show(1, 2); } }").unwrap_err();
        assert_eq!(
            error.message,
            "a method can only be called on an object's name"
        );
        assert_eq!(error.span, Some(Span::new(20, 25)));
        assert_eq!(error.notes[0].message, "variables cannot hold objects yet");
    }

    #[test]
    fn local_declarations_and_blocks() {
        let text = "room r { on enter { \
                        var $a = 1; \
                        { let $b = $a + 1; $a = $b; } \
                        if $a == 2 { var $c = true; { } } else { let $a = false; } \
                    } }";
        let program = parse_text(text).unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room");
        };
        let [Stmt::Binding(a), Stmt::Block(block), Stmt::If(chain)] = &room.handlers[0].body[..]
        else {
            panic!("unexpected statements: {:?}", room.handlers[0].body);
        };
        assert!(a.mutable);
        assert_eq!(a.name.name, "$a");
        assert_eq!(&text[a.keyword.start..a.keyword.end], "var");
        assert_eq!(&text[block.open.start..block.open.end], "{");
        let [Stmt::Binding(b), Stmt::Assign(_)] = &block.body[..] else {
            panic!("unexpected block: {:?}", block.body);
        };
        assert!(!b.mutable);
        assert_eq!(show(&b.value), "($a + 1)");
        let [Stmt::Binding(c), Stmt::Block(empty)] = &chain.branches[0].body[..] else {
            panic!("unexpected branch: {:?}", chain.branches[0].body);
        };
        assert_eq!(c.name.name, "$c");
        assert!(empty.body.is_empty());
        let Some([Stmt::Binding(shadow)]) = chain.otherwise.as_deref() else {
            panic!("unexpected else: {:?}", chain.otherwise);
        };
        assert_eq!(shadow.name.name, "$a");
        assert!(!shadow.mutable);
    }

    #[test]
    fn long_else_if_chains() {
        let chain = "if $a == 1 {} else ".repeat(10_000);
        let text = format!("room r {{ on enter {{ {chain}{{}} }} }}");
        let program = parse_text(&text).unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room");
        };
        let Stmt::If(stmt) = &room.handlers[0].body[0] else {
            panic!("expected an `if`");
        };
        assert_eq!(stmt.branches.len(), 10_000);
        assert!(stmt.otherwise.is_some());

        let text = format!("room r {{ on enter {{ {chain} }} }}");
        assert_eq!(
            parse_text(&text).unwrap_err().message,
            "expected `{`, found `}`"
        );
    }

    /// Parses `text` and returns its error's message and the text at its
    /// span.
    #[test]
    fn handler_arguments() {
        let text = "room r { on key(F6) {} on enter {} on key() {} }";
        let program = parse_text(text).unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room");
        };
        let [key, enter, empty] = room.handlers.as_slice() else {
            panic!("expected three handlers");
        };
        let args = key.args.as_ref().expect("arguments");
        assert_eq!(&text[args.span.start..args.span.end], "(F6)");
        assert!(matches!(&args.values[..], [Expr::Name(name)] if name.name == "F6"));
        assert_eq!(enter.args, None);
        let args = empty.args.as_ref().expect("arguments");
        assert_eq!(&text[args.span.start..args.span.end], "()");
        assert!(args.values.is_empty());

        assert_eq!(
            error_at("room r { on key(F6 {} }"),
            ("expected `,` or `)`, found `{`".to_string(), "{")
        );
    }

    fn error_at(text: &str) -> (String, &str) {
        let error = parse_text(text).unwrap_err();
        let span = error.span.unwrap();
        (error.message, &text[span.start..span.end])
    }

    #[test]
    fn nesting_limit() {
        let value = |depth: usize| format!("var $a = {}1{};", "(".repeat(depth), ")".repeat(depth));
        parse_text(&value(MAX_NESTING)).unwrap();
        let text = value(MAX_NESTING + 1);
        let error = parse_text(&text).unwrap_err();
        assert_eq!(error.message, "nesting is too deep");
        // The first parenthesis too many.
        assert_eq!(
            error.span,
            Some(Span::new(9 + MAX_NESTING, 10 + MAX_NESTING))
        );
        assert_eq!(
            error.notes[0].message,
            "areas, blocks, parentheses and `!` can be nested at most 64 deep"
        );

        let nots = |depth: usize| format!("var $a = {}true;", "!".repeat(depth));
        parse_text(&nots(MAX_NESTING)).unwrap();
        assert_eq!(
            error_at(&nots(MAX_NESTING + 1)),
            ("nesting is too deep".into(), "!")
        );

        // A handler's body is one block, and each `if` adds another.
        let ifs = |depth: usize| {
            format!(
                "room r {{ on enter {{ {}{} }} }}",
                "if $a {".repeat(depth),
                "}".repeat(depth)
            )
        };
        parse_text(&ifs(MAX_NESTING - 1)).unwrap();
        assert_eq!(
            error_at(&ifs(MAX_NESTING)),
            ("nesting is too deep".into(), "{")
        );

        // So does each standalone block.
        let blocks = |depth: usize| {
            format!(
                "room r {{ on enter {{ {}{} }} }}",
                "{ var $b = 1; ".repeat(depth),
                "}".repeat(depth)
            )
        };
        parse_text(&blocks(MAX_NESTING - 1)).unwrap();
        assert_eq!(
            error_at(&blocks(MAX_NESTING)),
            ("nesting is too deep".into(), "{")
        );

        // Parentheses, `!` and blocks share the limit.
        let mixed = |depth: usize| {
            format!(
                "room r {{ on enter {{ {}if {}{}$a{} {{}}{} }} }}",
                "if $a {".repeat(20),
                "!".repeat(20),
                "(".repeat(depth - 41),
                ")".repeat(depth - 41),
                "}".repeat(20)
            )
        };
        parse_text(&mixed(MAX_NESTING)).unwrap();
        assert_eq!(
            error_at(&mixed(MAX_NESTING + 1)),
            ("nesting is too deep".into(), "(")
        );

        // Each area adds a level, and so does its handlers' blocks.
        let areas = |depth: usize, inner: &str| {
            format!("{}{inner}{}", "area a { ".repeat(depth), " }".repeat(depth))
        };
        parse_text(&areas(MAX_NESTING, "room r {}")).unwrap();
        assert_eq!(
            error_at(&areas(MAX_NESTING + 1, "")),
            ("nesting is too deep".into(), "area")
        );
        parse_text(&areas(MAX_NESTING - 1, "on enter {}")).unwrap();
        assert_eq!(
            error_at(&areas(MAX_NESTING, "on enter {}")),
            ("nesting is too deep".into(), "{")
        );

        // Unclosed input far deeper than the limit fails at the limit.
        for text in [
            "area a { ".repeat(100_000),
            format!("var $a = {}", "(".repeat(100_000)),
            format!("var $a = {}", "!".repeat(100_000)),
            format!("var $a = {}", "!(".repeat(50_000)),
            format!("room r {{ on enter {{ {}", "if $a {".repeat(100_000)),
            format!("room r {{ on enter {{ {}", "{".repeat(100_000)),
            format!("room r {{ on enter {{ {}", "if ($a) {".repeat(100_000)),
        ] {
            assert_eq!(
                parse_text(&text).unwrap_err().message,
                "nesting is too deep"
            );
        }
    }

    #[test]
    fn operator_limit() {
        let chain =
            |op: &str, count: usize| format!("var $a = 1{};", format!(" {op} 1").repeat(count));
        for op in ["+", "*", "&&", "||", "==", "<"] {
            parse_text(&chain(op, MAX_OPERATORS)).unwrap();
            let text = chain(op, MAX_OPERATORS + 1);
            let error = parse_text(&text).unwrap_err();
            assert_eq!(error.message, "expression is too long");
            // The first operator too many.
            let start = "var $a = 1".len() + MAX_OPERATORS * (op.len() + 3) + 1;
            assert_eq!(error.span, Some(Span::new(start, start + op.len())), "{op}");
            assert_eq!(
                error.notes[0].message,
                "an expression can have at most 256 operators"
            );
        }

        // Operators inside parentheses count towards the whole expression.
        let half = " + 1".repeat(MAX_OPERATORS / 2 - 1);
        parse_text(&format!("var $a = (1{half}) * (1{half}) + 1;")).unwrap();
        assert_eq!(
            error_at(&format!("var $a = (1{half}) * (1{half}) + 1 + 1;")),
            ("expression is too long".into(), "+")
        );

        // Each expression has its own count.
        let full = " + 1".repeat(MAX_OPERATORS);
        let text = format!(
            "var $a = 1{full}; room r {{ x = 1{full}; on enter {{ if 1{full} == 1 {{ f(1{full}, 1{full}); }} }} }}"
        );
        assert_eq!(error_at(&text), ("expression is too long".into(), "=="));
        let text = format!(
            "var $a = 1{full}; room r {{ x = 1{full}; on enter {{ if 1{full} {{ f(1{full}, 1{full}); $a = 1{full}; }} }} }}"
        );
        parse_text(&text).unwrap();

        // Unterminated chains far longer than the limit fail at the limit.
        for text in [
            format!("var $a = 1{}", " + 1".repeat(100_000)),
            format!("var $a = {}", "1 +".repeat(100_000)),
            format!("var $a = {}", "1 && !".repeat(100_000)),
        ] {
            assert_eq!(
                parse_text(&text).unwrap_err().message,
                "expression is too long"
            );
        }
    }

    #[test]
    fn expression_and_statement_errors() {
        let handler = |body: &str| format!("room r {{ on enter {{ {body} }} }}");
        let cases = [
            (
                handler("$a;"),
                "expected `=`, `+=`, `-=`, `*=`, `/=` or `%=`, found `;`",
            ),
            (
                handler("$a == 1;"),
                "expected `=`, `+=`, `-=`, `*=`, `/=` or `%=`, found `==`",
            ),
            (handler("$a = 1"), "expected `;`, found `}`"),
            (handler("$a = ;"), "expected a value, found `;`"),
            (handler("$a = 1 +;"), "expected a value, found `;`"),
            (handler("$a = (1;"), "expected `)`, found `;`"),
            (handler("if { }"), "expected a value, found `{`"),
            (
                handler("if $a print(\"x\");"),
                "expected `{`, found `print`",
            ),
            (
                handler("if $a {} else print(\"x\");"),
                "expected `{`, found `print`",
            ),
            (
                "room r { on enter { if ($a) {} else {".to_string(),
                "expected a statement or `}`, found end of file",
            ),
            (handler("else {}"), "`else` without `if`"),
            (handler("var a = 1;"), "expected a variable name, found `a`"),
            (handler("let $a;"), "expected `=`, found `;`"),
            (handler("var $a = 1"), "expected `;`, found `}`"),
            (
                "room r { on enter { { $a = 1; }".to_string(),
                "expected a statement or `}`, found end of file",
            ),
            (handler("{ } else { }"), "`else` without `if`"),
            ("var $a = -1;".to_string(), "expected a value, found `-`"),
            (
                "var $a = 1 - -1;".to_string(),
                "expected a value, found `-`",
            ),
            (
                "var a = 1;".to_string(),
                "expected a variable name, found `a`",
            ),
            ("var $a;".to_string(), "expected `=`, found `;`"),
            ("var $a += 1;".to_string(), "expected `=`, found `+=`"),
            ("let $a = 1".to_string(), "expected `;`, found end of file"),
            (
                "room r { var x = 1; }".to_string(),
                "expected a variable name, found `x`",
            ),
            (
                "$a = 1;".to_string(),
                "expected `area`, `let`, `object`, `picture`, `room`, `trait`, `use`, `var`, `verb` or `view`, found `$a`",
            ),
        ];
        for (text, message) in &cases {
            assert_eq!(parse_text(text).unwrap_err().message, *message, "{text}");
        }
        let notes = |text: &str| -> Vec<String> {
            parse_text(text)
                .unwrap_err()
                .notes
                .into_iter()
                .map(|note| note.message)
                .collect()
        };
        assert_eq!(
            notes("var $a = -1;"),
            ["there are no negative numbers or unary minus"]
        );
        assert_eq!(
            notes("var a = 1;"),
            ["variable names start with `$`, as in `$a`"]
        );
        assert_eq!(
            notes("var $a;"),
            ["every variable must be given a value when it is declared"]
        );
        assert_eq!(
            notes(&handler("var a = 1;")),
            ["variable names start with `$`, as in `$a`"]
        );
        assert_eq!(
            notes(&handler("let $a;")),
            ["every variable must be given a value when it is declared"]
        );
        assert_eq!(
            notes(&handler("else {}")),
            ["`else` must follow the closing `}` of an `if`"]
        );
    }

    #[test]
    fn reserved_words() {
        let cases = [
            ("room true {}", "true", 5),
            ("object false {}", "false", 7),
            ("picture true {}", "true", 8),
            ("view false {}", "false", 5),
            ("room r { true = 1; }", "true", 9),
            ("object o { false = 1; }", "false", 11),
            ("room r { on true {} }", "true", 12),
            ("room r { on enter { false(); } }", "false", 20),
            ("room with {}", "with", 5),
            ("object with {}", "with", 7),
            ("view with {}", "with", 5),
            ("room r { with = 1; }", "with", 9),
            ("room r { on with {} }", "with", 12),
            ("room r { on enter { with(); } }", "with", 20),
            ("room r { on enter { with.show(1, 2); } }", "with", 20),
            ("room r { on enter { with = 1; } }", "with", 20),
            ("room r { on enter { if with {} } }", "with", 23),
            ("room r { on enter { shell.move_to(with); } }", "with", 34),
        ];
        for (text, word, start) in cases {
            let error = parse_text(text).unwrap_err();
            assert_eq!(
                error.message,
                format!("`{word}` is reserved and cannot be used as a name"),
                "{text}"
            );
            assert_eq!(
                error.span,
                Some(Span::new(start, start + word.len())),
                "{text}"
            );
            let note = match word {
                "with" => "`with ego.suspend_control { ... }` is a statement",
                _ => "`true` and `false` are the boolean values",
            };
            assert_eq!(error.notes[0].message, note);
        }

        // With the sigil, they are ordinary variable names.
        let text = "var $true = false; room r { let $false = true; let $with = 1; \
                    on enter { $true = $false; print(\"$with\"); } }";
        let program = parse_text(text).unwrap();
        let Item::Binding(binding) = &program.items[0] else {
            panic!("expected a binding");
        };
        assert_eq!(binding.name, ident("$true", 4));
        assert_eq!(
            binding.value,
            Expr::Bool {
                value: false,
                span: Span::new(12, 17)
            }
        );
    }

    #[test]
    fn with_statements() {
        let text = "room r { on enter { with ego.suspend_control { quit(); let $with = 1; } \
                    with a.b {} } }";
        let program = parse_text(text).unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room");
        };
        let [Stmt::With(first), Stmt::With(second)] = &room.handlers[0].body[..] else {
            panic!("expected two `with` statements");
        };
        assert_eq!(first.receiver, ident("ego", 25));
        assert_eq!(first.method, ident("suspend_control", 29));
        assert_eq!(first.span, Span::new(20, 44));
        assert!(matches!(first.body[..], [Stmt::Call(_), Stmt::Binding(_)]));
        // Which methods can be used is checked later.
        assert_eq!(second.method.name, "b");
        assert!(second.body.is_empty());
    }

    #[test]
    fn with_errors() {
        let only = "`suspend_control` can only be used in a `with` statement";
        let cases = [
            ("ego.suspend_control();", only, "suspend_control"),
            ("ego.suspend_control;", only, "suspend_control"),
            ("if ego.suspend_control() {}", only, "suspend_control"),
            (
                "with ego.suspend_control() {}",
                "a `with` statement has no parentheses after the method",
                "(",
            ),
            ("with ego {}", "expected `.`, found `{`", "{"),
            ("with ego.suspend_control;", "expected `{`, found `;`", ";"),
        ];
        for (body, message, at) in cases {
            let text = format!("room r {{ on enter {{ {body} }} }}");
            let (found, span) = error_at(&text);
            assert_eq!((found.as_str(), span), (message, at), "{body}");
        }
        // `suspend_control` is not reserved.
        parse_text("room suspend_control { on enter { suspend_control = 1; } }").unwrap();
    }

    #[test]
    fn areas() {
        let text = "var $g = 1; \
                    area island { \
                        var $tide = 0; \
                        room beach { east = cove; } \
                        on exit { $tide = 1; } \
                        area caves { let $dark = true; room pool {} } \
                        on enter { } \
                        room cove {} \
                    } \
                    area empty {}";
        let program = parse_text(text).unwrap();
        let [Item::Binding(_), Item::Area(island), Item::Area(empty)] = &program.items[..] else {
            panic!("unexpected items: {:?}", program.items);
        };
        assert_eq!(island.name, ident("island", 17));
        let [
            Item::Binding(tide),
            Item::Room(beach),
            Item::Area(caves),
            Item::Room(cove),
        ] = &island.items[..]
        else {
            panic!("unexpected area items: {:?}", island.items);
        };
        assert_eq!(tide.name.name, "$tide");
        assert_eq!(beach.name.name, "beach");
        assert_eq!(cove.name.name, "cove");
        let [Item::Binding(dark), Item::Room(pool)] = &caves.items[..] else {
            panic!("unexpected area items: {:?}", caves.items);
        };
        assert!(!dark.mutable);
        assert_eq!(pool.name.name, "pool");
        let [exit, enter] = &island.handlers[..] else {
            panic!("unexpected handlers: {:?}", island.handlers);
        };
        assert_eq!(exit.event.name, "exit");
        assert_eq!(exit.body.len(), 1);
        assert_eq!(enter.event.name, "enter");
        assert!(caves.handlers.is_empty());
        assert!(empty.items.is_empty() && empty.handlers.is_empty());
    }

    #[test]
    fn area_errors() {
        let cases = [
            ("area {}", "expected an area name, found `{`", "{"),
            ("area a room r {}", "expected `{`, found `room`", "room"),
            (
                "area a { object o {} }",
                "declaring an object in an area is not supported yet",
                "object",
            ),
            (
                "area a { picture p {} }",
                "declaring a picture in an area is not supported yet",
                "picture",
            ),
            (
                "area a { view v {} }",
                "declaring a view in an area is not supported yet",
                "view",
            ),
            (
                "area a { class C {} }",
                "`class` is not a Questive declaration",
                "class",
            ),
            (
                "area a { north = r; }",
                "expected `area`, `let`, `on`, `room`, `var` or `}`, found `north`",
                "north",
            ),
            (
                "area a { $x = 1; }",
                "expected `area`, `let`, `on`, `room`, `var` or `}`, found `$x`",
                "$x",
            ),
            (
                "area a { room r {}",
                "expected `area`, `let`, `on`, `room`, `var` or `}`, found end of file",
                "",
            ),
            (
                "area true {}",
                "`true` is reserved and cannot be used as a name",
                "true",
            ),
        ];
        for (text, message, at) in cases {
            assert_eq!(error_at(text), (message.into(), at), "{text}");
        }
        let error = parse_text("area a { object o {} }").unwrap_err();
        assert_eq!(
            error.notes[0].message,
            "objects, pictures, traits, verbs and views are declared at the top level"
        );
    }

    #[test]
    fn method_calls_in_expressions() {
        for (text, shown) in [
            ("shell.is_in(beach)", "shell.is_in(beach)"),
            ("ghost.is_nowhere()", "ghost.is_nowhere()"),
            (
                "!shell.is_in(beach) && ego.has(candle) || $x",
                "((!shell.is_in(beach) && ego.has(candle)) || $x)",
            ),
            ("a.b(1 + 2, (c))", "a.b((1 + 2), [c])"),
        ] {
            assert_eq!(show(&parse_expr(text)), shown, "{text}");
        }
        let Expr::Method(call) = parse_expr("shell.is_in(beach)") else {
            panic!("expected a method call");
        };
        // `var $v = ` is 9 bytes long.
        assert_eq!(call.span, Span::new(9, 27));
        assert_eq!(call.receiver, ident("shell", 9));
        assert_eq!(call.method, ident("is_in", 15));
        // A method call in an expression has no `;` of its own.
        for (text, message, at) in [
            ("var $v = a.;", "expected a method name, found `;`", ";"),
            ("var $v = a.b;", "expected `(`, found `;`", ";"),
            ("var $v = a.b(c;", "expected `,` or `)`, found `;`", ";"),
            (
                "var $v = a.b();;",
                "expected `area`, `let`, `object`, `picture`, `room`, `trait`, `use`, `var`, `verb` or `view`, found `;`",
                ";",
            ),
        ] {
            assert_eq!(error_at(text), (message.into(), at), "{text}");
        }
    }

    #[test]
    fn property_lists() {
        let text = "object shell { words = \"shell\", \"seashell\"; }";
        let program = parse_text(text).unwrap();
        let Item::Object(object) = &program.items[0] else {
            panic!("expected an object");
        };
        let property = &object.properties[0];
        let span = |expr: &Expr| &text[expr.span().start..expr.span().end];
        assert_eq!(span(&property.value), "\"shell\"");
        assert_eq!(
            property.more.iter().map(span).collect::<Vec<_>>(),
            ["\"seashell\""]
        );
        // Only `words` takes a list.
        let text = "object boat { x = 1, 2; }";
        let error = parse_text(text).unwrap_err();
        assert_eq!(error.message, "property `x` takes one value, not a list");
        let span = error.span.unwrap();
        assert_eq!(&text[span.start..span.end], ",");
        assert_eq!(
            parse_text("object shell { words = \"shell\", ; }")
                .unwrap_err()
                .message,
            "expected a value, found `;`"
        );
    }

    #[test]
    fn object_handlers() {
        let text = "object shell { name = \"a shell\"; on take { default(); } words = \"shell\"; \
                    on drop {} }";
        let program = parse_text(text).unwrap();
        let Item::Object(shell) = &program.items[0] else {
            panic!("expected an object");
        };
        let properties: Vec<_> = shell
            .properties
            .iter()
            .map(|p| p.name.name.as_str())
            .collect();
        assert_eq!(properties, ["name", "words"]);
        let events: Vec<_> = shell
            .handlers
            .iter()
            .map(|handler| (handler.event.name.as_str(), handler.body.len()))
            .collect();
        assert_eq!(events, [("take", 1), ("drop", 0)]);
        assert_eq!(shell.handlers[0].on, Span::new(33, 35));
        let Stmt::Call(call) = &shell.handlers[0].body[0] else {
            panic!("expected a call");
        };
        assert_eq!(call.callee.name, "default");
        assert_eq!(
            parse_text("object o { 1 }").unwrap_err().message,
            "expected `let`, `on`, `var`, a property name or `}`, found an integer literal"
        );
    }

    #[test]
    fn object_bindings() {
        let text = "object lamp { var $lit = false; words = \"lamp\"; let $most = 2 + 1; \
                    on take { lamp.$lit = !lamp.$lit; lamp.$n += 1; $n = lamp.$n * 2; } }";
        let program = parse_text(text).unwrap();
        let Item::Object(lamp) = &program.items[0] else {
            panic!("expected an object");
        };
        let bindings: Vec<_> = lamp
            .bindings
            .iter()
            .map(|b| (b.name.name.as_str(), b.mutable, show(&b.value)))
            .collect();
        assert_eq!(
            bindings,
            [
                ("$lit", true, "false".to_string()),
                ("$most", false, "(2 + 1)".to_string())
            ]
        );
        assert_eq!(lamp.properties.len(), 1);
        let assigned: Vec<_> = lamp.handlers[0]
            .body
            .iter()
            .map(|stmt| {
                let Stmt::Assign(assign) = stmt else {
                    panic!("expected an assignment");
                };
                let span = assign.target_span();
                (&text[span.start..span.end], show(&assign.value))
            })
            .collect();
        assert_eq!(
            assigned,
            [
                ("lamp.$lit", "!lamp.$lit".to_string()),
                ("lamp.$n", "1".to_string()),
                ("$n", "(lamp.$n * 2)".to_string())
            ]
        );
        assert_eq!(
            error_at("room r { on enter { lamp.$lit; } }"),
            (
                "expected `=`, `+=`, `-=`, `*=`, `/=` or `%=`, found `;`".to_string(),
                ";"
            )
        );
    }

    #[test]
    fn object_modifiers() {
        let program = parse_text(
            "managed object a {} unmanaged object b {} object c {} \
             object managed {} unmanaged object unmanaged {}",
        )
        .unwrap();
        let modifiers: Vec<_> = program
            .items
            .iter()
            .map(|item| {
                let Item::Object(object) = item else {
                    panic!("expected an object");
                };
                (
                    object.modifier.map(Modifier::word),
                    object.name.name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            modifiers,
            [
                (Some("managed"), "a"),
                (Some("unmanaged"), "b"),
                (None, "c"),
                (None, "managed"),
                (Some("unmanaged"), "unmanaged"),
            ]
        );
        let Item::Object(b) = &program.items[1] else {
            unreachable!()
        };
        assert_eq!(b.modifier.unwrap().span, Span::new(20, 29));
        // The modifiers are keywords only before `object`.
        for (text, message, at) in [
            (
                "managed room r {}",
                "expected `area`, `let`, `object`, `picture`, `room`, `trait`, `use`, `var`, `verb` or `view`, found `managed`",
                "managed",
            ),
            (
                "unmanaged object {}",
                "expected an object name, found `{`",
                "{",
            ),
            (
                "area a { unmanaged object o {} }",
                "declaring an object in an area is not supported yet",
                "unmanaged",
            ),
        ] {
            assert_eq!(error_at(text), (message.into(), at), "{text}");
        }
    }

    #[test]
    fn verbs() {
        let program = parse_text(
            "verb look { grammar = \"look\", \"look around\"; default { print(\"Sand.\"); } } \
             verb look { grammar = \"stare\"; } verb default {} object verb {}",
        )
        .unwrap();
        let Item::Verb(look) = &program.items[0] else {
            panic!("expected a verb");
        };
        assert_eq!(look.name.name, "look");
        assert_eq!(look.properties[0].name.name, "grammar");
        assert_eq!(look.properties[0].more.len(), 1);
        assert_eq!(look.defaults[0].span, Span::new(45, 52));
        assert_eq!(look.defaults[0].body.len(), 1);
        for (text, message, at) in [
            ("verb {}", "expected a verb name, found `{`", "{"),
            (
                "verb v { 1 }",
                "expected `default`, `grammar` or `}`, found an integer literal",
                "1",
            ),
            ("verb v { default = 1; }", "expected `{`, found `=`", "="),
            ("verb v { on take {} }", "a verb cannot have handlers", "on"),
            (
                "area a { verb v {} }",
                "declaring a verb in an area is not supported yet",
                "verb",
            ),
        ] {
            assert_eq!(error_at(text), (message.into(), at), "{text}");
        }
    }

    #[test]
    fn traits() {
        let program = parse_text(
            "trait Lamp : Thing { var $lit = false; words = \"lamp\"; on light {} }\n\
             object torch : Lamp, Prop { $lit = !false; location = r; } trait Empty {}",
        )
        .unwrap();
        let [Item::Trait(lamp), Item::Object(torch), Item::Trait(empty)] = &program.items[..]
        else {
            panic!("unexpected items: {:?}", program.items);
        };
        let names = |decl: &ObjectDecl| -> Vec<String> {
            decl.traits.iter().map(|name| name.name.clone()).collect()
        };
        assert_eq!(names(lamp), ["Thing"]);
        assert_eq!(names(torch), ["Lamp", "Prop"]);
        assert!(names(empty).is_empty());
        assert_eq!(
            (
                lamp.bindings.len(),
                lamp.properties.len(),
                lamp.handlers.len()
            ),
            (1, 1, 1)
        );
        assert_eq!(torch.firsts[0].name.name, "$lit");
        assert_eq!(show(&torch.firsts[0].value), "!false");
        // `trait` is only a keyword where a declaration starts.
        parse_text("object trait : trait {}").unwrap();
        for (text, message, at) in [
            ("object o : {}", "expected a trait name, found `{`", "{"),
            ("object o : A B {}", "expected `,` or `{`, found `B`", "B"),
            ("object o { $a += 1; }", "expected `=`, found `+=`", "+="),
            ("room r : A {}", "a room cannot have traits yet", ":"),
            ("area a : A {}", "an area cannot have traits yet", ":"),
            (
                "area a { trait T {} }",
                "declaring a trait in an area is not supported yet",
                "trait",
            ),
        ] {
            assert_eq!(error_at(text), (message.to_string(), at), "{text}");
        }
    }

    #[test]
    fn trait_properties() {
        let program = parse_text(
            "trait T { property key : object; property property : string = \"x\"; property = 1; \
             on use(self.key) { self.key.remove(); print(self.property); self.go(); } }",
        )
        .unwrap();
        let [Item::Trait(decl)] = &program.items[..] else {
            panic!("unexpected items: {:?}", program.items);
        };
        let declared: Vec<_> = decl
            .declared
            .iter()
            .map(|property| {
                let value = property.value.is_some();
                (property.name.name.as_str(), property.ty.name(), value)
            })
            .collect();
        assert_eq!(
            declared,
            [("key", "object", false), ("property", "string", true)]
        );
        assert_eq!(decl.properties[0].name.name, "property");
        let handler = &decl.handlers[0];
        assert_eq!(show(&handler.args.as_ref().unwrap().values[0]), "self.key");
        let [Stmt::Method(key), Stmt::Call(print), Stmt::Method(own)] = &handler.body[..] else {
            panic!("unexpected statements: {:?}", handler.body);
        };
        assert_eq!(
            (&*key.receiver.name, &*key.method.name),
            ("self.key", "remove")
        );
        assert_eq!(show(&print.args[0]), "self.property");
        // With parentheses it is a method.
        assert_eq!((&*own.receiver.name, &*own.method.name), ("self", "go"));
        for (body, message, at) in [
            ("property a;", "expected `:`, found `;`", ";"),
            (
                "property a : door;",
                "`door` is not a property's type",
                "door",
            ),
            (
                "property a : room attic;",
                "expected `=` or `;`, found `attic`",
                "attic",
            ),
            (
                "on x { self.a = 1; }",
                "`self.a` cannot be changed",
                "self.a",
            ),
            (
                "on x { self.a += 1; }",
                "`self.a` cannot be changed",
                "self.a",
            ),
            (
                "on x { self.a.$b = 1; }",
                "the variables of `self.a` cannot be used yet",
                "self.a.$b",
            ),
            (
                "on x { $b = self.a.$b; }",
                "the variables of `self.a` cannot be used yet",
                "self.a.$b",
            ),
            ("on x { self.a; }", "expected `(`, found `;`", ";"),
        ] {
            let text = format!("trait T {{ {body} }}");
            assert_eq!(error_at(&text), (message.to_string(), at), "{text}");
        }
    }

    #[test]
    fn methods() {
        let program = parse_text(
            "object a : T { method = 1; method method() { self.go(); T::go(); } method b() {} }",
        )
        .unwrap();
        let [Item::Object(decl)] = &program.items[..] else {
            panic!("unexpected items: {:?}", program.items);
        };
        assert_eq!(decl.properties[0].name.name, "method");
        let names: Vec<_> = decl.methods.iter().map(|m| &*m.name.name).collect();
        assert_eq!(names, ["method", "b"]);
        let [Stmt::Method(own), Stmt::Supplied(supplied)] = &decl.methods[0].body[..] else {
            panic!("unexpected statements: {:?}", decl.methods[0].body);
        };
        assert_eq!((&*own.receiver.name, &*own.method.name), ("self", "go"));
        assert_eq!(
            (&*supplied.supplier.name, &*supplied.method.name),
            ("T", "go")
        );
        for (body, message, at) in [
            ("method a {}", "expected `(`, found `{`", "{"),
            ("method a($b) {}", "expected `)`, found `$b`", "$b"),
            ("method a();", "expected `{`, found `;`", ";"),
            ("method a() { T::b; }", "expected `(`, found `;`", ";"),
        ] {
            let text = format!("trait T {{ {body} }}");
            assert_eq!(error_at(&text), (message.to_string(), at), "{text}");
        }
    }

    #[test]
    fn unsupported_declarations() {
        assert_eq!(
            parse_text("class Door {}").unwrap_err().message,
            "`class` is not a Questive declaration"
        );
        assert_eq!(
            parse_text("on start {}").unwrap_err().message,
            "game-level handlers are not supported yet"
        );
    }
}
