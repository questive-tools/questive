//! Recursive descent parser for the implemented language subset.
//!
//! ```text
//! program  = item* EOF
//! item     = "object" IDENT "{" property* "}"
//!          | "room" IDENT "{" ( property | handler )* "}"
//!          | ( "picture" | "view" ) IDENT "{" property* "}"
//! property = IDENT "=" expr ";"
//! handler  = "on" IDENT "{" call* "}"
//! call     = IDENT "(" [ expr ( "," expr )* ] ")" ";"
//! expr     = STRING | INT | IDENT
//! ```
//!
//! Keywords are identifiers recognized by position. Parsing stops at the
//! first syntax error.

use crate::ast::{
    Call, Expr, Handler, Ident, Item, ObjectDecl, Program, Property, ResourceDecl, RoomDecl,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};
use crate::source::{SourceFile, Span};

/// Parses a token list produced by [`crate::lexer::lex`].
pub fn parse(file: &SourceFile, tokens: &[Token]) -> Result<Program, Diagnostic> {
    Parser {
        file,
        tokens,
        pos: 0,
    }
    .program()
}

struct Parser<'a> {
    file: &'a SourceFile,
    tokens: &'a [Token],
    pos: usize,
}

/// Declarations from the design that are not implemented yet.
const UNSUPPORTED_DECLARATIONS: &[&str] = &["area", "class", "import", "let", "var", "verb"];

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
        self.file.slice(token.span)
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

    fn ident(&mut self, expected: &str) -> Result<Ident, Diagnostic> {
        let token = self.expect(TokenKind::Ident, expected)?;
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
                "object" if token.kind == TokenKind::Ident => {
                    items.push(Item::Object(self.object()?));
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
                "on" if token.kind == TokenKind::Ident => {
                    return Err(
                        Diagnostic::error("game-level handlers are not supported yet")
                            .with_span(token.span)
                            .with_note("`on` handlers must be inside a room"),
                    );
                }
                _ if token.kind == TokenKind::Ident && UNSUPPORTED_DECLARATIONS.contains(&word) => {
                    return Err(Diagnostic::error(format!("`{word}` is not supported yet"))
                        .with_span(token.span));
                }
                _ => return Err(self.unexpected("`object`, `picture`, `room` or `view`")),
            }
        }
    }

    fn object(&mut self) -> Result<ObjectDecl, Diagnostic> {
        self.bump();
        let name = self.ident("an object name")?;
        if self.peek().kind == TokenKind::Colon {
            return Err(
                Diagnostic::error("superclasses are not supported yet").with_span(self.peek().span)
            );
        }
        let properties = self.properties()?;
        Ok(ObjectDecl { name, properties })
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
        self.expect(TokenKind::Semi, "`;`")?;
        Ok(Property { name, value })
    }

    fn room(&mut self) -> Result<RoomDecl, Diagnostic> {
        self.bump();
        let name = self.ident("a room name")?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut properties = Vec::new();
        let mut handlers = Vec::new();
        while self.peek().kind != TokenKind::RBrace {
            if self.at_keyword("on") {
                let on = self.bump().span;
                let event = self.ident("an event name")?;
                let body = self.block()?;
                handlers.push(Handler { on, event, body });
            } else {
                let name = self.ident("`on`, a property name or `}`")?;
                properties.push(self.property(name)?);
            }
        }
        self.bump();
        Ok(RoomDecl {
            name,
            properties,
            handlers,
        })
    }

    fn block(&mut self) -> Result<Vec<Call>, Diagnostic> {
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut body = Vec::new();
        while self.peek().kind != TokenKind::RBrace {
            body.push(self.call()?);
        }
        self.bump();
        Ok(body)
    }

    fn call(&mut self) -> Result<Call, Diagnostic> {
        let callee = self.ident("a statement or `}`")?;
        self.expect(TokenKind::LParen, "`(`")?;
        let mut args = Vec::new();
        let close = if self.peek().kind == TokenKind::RParen {
            self.bump()
        } else {
            loop {
                args.push(self.expr()?);
                if self.peek().kind != TokenKind::Comma {
                    break self.expect(TokenKind::RParen, "`,` or `)`")?;
                }
                self.bump();
            }
        };
        self.expect(TokenKind::Semi, "`;`")?;
        Ok(Call {
            span: Span::new(callee.span.start, close.span.end),
            callee,
            args,
        })
    }

    fn expr(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.peek();
        match token.kind {
            TokenKind::Str => {
                self.bump();
                let quoted = self.text(token);
                Ok(Expr::Str {
                    value: quoted[1..quoted.len() - 1].to_string(),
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
            TokenKind::Ident => Ok(Expr::Name(self.ident("a name")?)),
            _ => Err(self.unexpected("a value")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn parse_text(text: &str) -> Result<Program, Diagnostic> {
        let file = SourceFile::new("t.qv", text);
        let tokens = lex(&file).unwrap();
        parse(&file, &tokens)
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
                name: ident("ego", 7),
                properties: vec![Property {
                    name: ident("location", 13),
                    value: Expr::Name(ident("hello", 24)),
                }],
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
            handler.body[0].args,
            [Expr::Str {
                value: "Hi".to_string(),
                span: Span::new(63, 67),
            }]
        );
        assert_eq!(handler.body[1].callee.name, "quit");
        assert!(handler.body[1].args.is_empty());
        assert_eq!(
            &text[handler.body[0].span.start..handler.body[0].span.end],
            "print(\"Hi\")"
        );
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
                        value: "p.agp".to_string(),
                        span: Span::new(19, 26),
                    },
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
                        value: "v.agv".to_string(),
                        span: Span::new(16, 23),
                    },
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
        assert_eq!(room.handlers[0].body[0].args.len(), 3);
    }

    #[test]
    fn syntax_errors() {
        let cases = [
            (
                "hello",
                "expected `object`, `picture`, `room` or `view`, found `hello`",
            ),
            (
                "\"x\"",
                "expected `object`, `picture`, `room` or `view`, found a string literal",
            ),
            ("object", "expected an object name, found end of file"),
            ("object ego location", "expected `{`, found `location`"),
            (
                "object ego { location hello; }",
                "expected `=`, found `hello`",
            ),
            ("object ego { location = ; }", "expected a value, found `;`"),
            ("object ego { location = a }", "expected `;`, found `}`"),
            ("room r { picture p; }", "expected `=`, found `p`"),
            (
                "object ego { 1 = 2; }",
                "expected a property name or `}`, found an integer literal",
            ),
            (
                "room r { \"p\" }",
                "expected `on`, a property name or `}`, found a string literal",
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

    #[test]
    fn unsupported_declarations() {
        assert_eq!(
            parse_text("object ego : Player {}").unwrap_err().message,
            "superclasses are not supported yet"
        );
        assert_eq!(
            parse_text("area island {}").unwrap_err().message,
            "`area` is not supported yet"
        );
        assert_eq!(
            parse_text("verb take {}").unwrap_err().message,
            "`verb` is not supported yet"
        );
        assert_eq!(
            parse_text("on start {}").unwrap_err().message,
            "game-level handlers are not supported yet"
        );
    }
}
