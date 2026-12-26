//! Works out what each object gets from its traits, as defined in
//! `docs/DESIGN.md`, before anything in it is checked.
//!
//! An object, or a trait, has everything in its own fragments, and what its
//! traits have, and theirs, unless something replaces it. One declaration's
//! member replaces another's if it has the other as a trait, directly or
//! through others. If two are left, neither of which replaces the other,
//! the traits disagree.
//!
//! In an object, `self.NAME` is replaced by the value the object has for that
//! property, which is then checked where it is used. In a trait by itself it
//! stands for any value of its type.
//!
//! The checker then checks each object as if everything it gets were written
//! in it, and each trait once by itself, so that its errors are reported
//! once, and even if no object has it.

use std::collections::{BTreeSet, HashMap};

use crate::ast::{
    self, Expr, Handler, Ident, Item, ObjectDecl, Program, Property, PropertyDecl, PropertyType,
    Stmt, StrPart,
};
use crate::diagnostic::Diagnostic;
use crate::game;
use crate::source::Span;

use super::methods::{self, Method};
use super::{Kind, Names};

/// The properties that objects have without any trait.
const BUILT_IN: &[&str] = &["location", "name", "view", "words", "x", "y"];

/// An object or a trait, and everything it gets.
pub struct Composed<'a> {
    pub name: &'a str,
    /// The name in its first declaration.
    pub span: Span,
    pub is_trait: bool,
    /// Every trait it has, directly or through others.
    pub traits: Vec<&'a str>,
    /// Its own fragments, in declaration order, and for an object, then what
    /// is left of the fragments of each trait it has.
    pub fragments: Vec<Fragment<'a>>,
    /// Its own bindings, and those its traits give it, each name once.
    pub state: Vec<StateVar<'a>>,
    /// Its own methods, in order, then those of each trait it has, even if
    /// they are replaced, as `TRAIT::METHOD();` can still call them.
    pub methods: Vec<Method<'a>>,
    /// Whether it, or a trait it has, lists a trait that is not found, which
    /// is reported, so that it may lack what that one has.
    pub incomplete: bool,
    /// For a trait, the properties it has that stand for a declaration.
    pub symbols: Vec<Symbol>,
}

/// `self.NAME` in a trait by itself, for a property whose value is the name
/// of a declaration.
pub struct Symbol {
    /// Including `self.`.
    pub name: String,
    pub kind: Kind,
    /// Where the property is declared.
    pub span: Span,
}

pub struct Fragment<'a> {
    /// The declaration, in which an object's handlers name the object
    /// rather than `self`.
    pub decl: ObjectDecl,
    /// The trait it comes from, or `None` if it is the object's or the
    /// trait's own.
    pub source: Option<&'a str>,
}

/// A binding of an object or of a trait.
pub struct StateVar<'a> {
    pub binding: ast::Binding,
    /// The trait that declares it, or `None` if it is the object's own.
    pub source: Option<&'a str>,
    /// The first values that replace its initializer, each with the trait
    /// that gives it, or `None` for the object itself. There are several if
    /// traits give one each, and then they must be the same.
    pub firsts: Vec<(Expr, Option<&'a str>)>,
    /// Whether another binding has its name, which is reported, so that it
    /// is not certain which one a name means.
    pub clashes: bool,
}

/// Every trait each trait has, directly or through others.
pub type Reach<'a> = HashMap<&'a str, BTreeSet<&'a str>>;

/// The program's objects and traits.
pub struct Composition<'a> {
    /// In the order of their first declarations.
    pub objects: Vec<Composed<'a>>,
    pub traits: Vec<Composed<'a>>,
    pub reach: Reach<'a>,
    /// Every literal given to a property.
    pub given: Vec<game::Given>,
    /// Where `self.NAME` stands for nothing, which is reported.
    pub unresolved: Vec<Span>,
}

/// A property that a trait declares, as an object or a trait has it.
struct Declared<'a> {
    decl: &'a PropertyDecl,
    /// The trait that declares it, or `None` if it is the trait itself.
    source: Option<&'a str>,
    /// Whether another trait declares it with another type, which is
    /// reported.
    clashes: bool,
}

/// What `self.NAME` stands for.
enum Meaning {
    /// A declaration of this name.
    Name(String),
    /// A string or integer literal.
    Literal(Expr),
    /// Any value of its type, in a trait by itself.
    Any,
    /// Nothing, which is reported.
    Nothing,
}

type Meanings<'a> = HashMap<&'a str, (PropertyType, Meaning)>;

/// What composing finds.
struct Found<'d> {
    diagnostics: &'d mut Vec<Diagnostic>,
    given: Vec<game::Given>,
    /// Where an integer property is used, after the integer it stands for.
    uses: Vec<(Span, Span)>,
    unresolved: Vec<Span>,
}

/// An object's or a trait's fragments.
struct Decl<'a> {
    name: &'a str,
    fragments: Vec<&'a ObjectDecl>,
    /// The traits it lists, without those that are errors.
    traits: Vec<&'a str>,
    /// Whether it lists a trait that is an error, so that it may lack what
    /// that one has.
    incomplete: bool,
}

impl Decl<'_> {
    fn kind(&self, is_trait: bool) -> String {
        kind_of(self.name, is_trait)
    }
}

/// An object or a trait, for errors.
pub fn kind_of(name: &str, is_trait: bool) -> String {
    let noun = if is_trait { "trait" } else { "object" };
    format!("{noun} `{name}`")
}

/// A handler as traits compare them: its event, and the second object it is
/// for.
type HandlerKey = (String, Option<Vec<String>>);

/// A property from a trait, as it is in an object, and as written.
type Values<'p> = [&'p Property; 2];

pub fn compose<'a>(
    program: &'a Program,
    names: &Names<'a>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Composition<'a> {
    let mut objects = declarations(program.items.iter().filter_map(|item| match item {
        Item::Object(object) => Some(object),
        _ => None,
    }));
    let mut traits = declarations(program.items.iter().filter_map(|item| match item {
        Item::Trait(decl) => Some(decl),
        _ => None,
    }));
    // A trait with the name of an object is left out, as a name means one
    // declaration from here on. `declare` has reported it.
    let mut left_out = BTreeSet::new();
    traits.retain(|decl| {
        let clashes = objects.iter().any(|object| object.name == decl.name);
        if clashes {
            left_out.insert(decl.name);
        }
        !clashes
    });
    let mut reach: Reach = traits
        .iter()
        .map(|decl| (decl.name, BTreeSet::new()))
        .collect();
    for decl in &mut traits {
        list(decl, true, names, &left_out, &mut reach, diagnostics);
    }
    for decl in &mut objects {
        list(decl, false, names, &left_out, &mut reach, diagnostics);
    }
    let by_name: HashMap<&str, &Decl> = traits.iter().map(|decl| (decl.name, decl)).collect();
    let composer = Composer {
        traits: &by_name,
        reach: &reach,
        names,
    };
    let mut found = Found {
        diagnostics,
        given: Vec::new(),
        uses: Vec::new(),
        unresolved: Vec::new(),
    };
    let mut composed = [(&traits, true), (&objects, false)].map(|(decls, is_trait)| {
        decls
            .iter()
            .map(|decl| composer.compose(decl, is_trait, &mut found))
            .collect::<Vec<_>>()
    });
    let Found {
        mut given,
        uses,
        unresolved,
        ..
    } = found;
    for given in &mut given {
        let its = uses.iter().filter(|(value, _)| *value == given.span);
        given.uses = its.map(|&(_, at)| at).collect();
    }
    Composition {
        objects: std::mem::take(&mut composed[1]),
        traits: std::mem::take(&mut composed[0]),
        reach,
        given,
        unresolved,
    }
}

/// Groups declarations by name, in the order of their first fragments.
fn declarations<'a>(items: impl Iterator<Item = &'a ObjectDecl>) -> Vec<Decl<'a>> {
    let mut decls: Vec<Decl> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for item in items {
        let name = item.name.name.as_str();
        let at = *index.entry(name).or_insert_with(|| {
            decls.push(Decl {
                name,
                fragments: Vec::new(),
                traits: Vec::new(),
                incomplete: false,
            });
            decls.len() - 1
        });
        decls[at].fragments.push(item);
    }
    decls
}

/// Checks the traits `decl` lists, and adds those without errors to it, and
/// to `reach` if it is a trait. `left_out` has the traits whose own
/// declarations are errors.
fn list<'a>(
    decl: &mut Decl<'a>,
    is_trait: bool,
    names: &Names,
    left_out: &BTreeSet<&str>,
    reach: &mut Reach<'a>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut seen: HashMap<&str, Span> = HashMap::new();
    for listed in decl.fragments.iter().flat_map(|fragment| &fragment.traits) {
        let name = listed.name.as_str();
        if decl.name == "ego" && !is_trait {
            diagnostics.push(
                Diagnostic::error("`ego` cannot have traits yet")
                    .with_span(listed.span)
                    .with_note("only other objects, and traits, can"),
            );
            continue;
        }
        if let Some(&first) = seen.get(name) {
            diagnostics.push(
                Diagnostic::error(format!(
                    "{} lists trait `{name}` more than once",
                    decl.kind(is_trait)
                ))
                .with_span(listed.span)
                .with_note_at(first, "first listed here"),
            );
            continue;
        }
        seen.insert(name, listed.span);
        // Its own name, as a map's key has the program's lifetime.
        let Some(found) = reach.get(name).cloned() else {
            decl.incomplete = true;
            if !left_out.contains(name) {
                diagnostics.push(not_a_trait(listed, names));
            }
            continue;
        };
        if is_trait && (name == decl.name || found.contains(decl.name)) {
            let error = Diagnostic::error(format!("trait `{}` cannot have itself", decl.name))
                .with_span(listed.span);
            diagnostics.push(if name == decl.name {
                error
            } else {
                error.with_note(format!("`{name}` has it, directly or through other traits"))
            });
            continue;
        }
        decl.traits.push(name);
        if is_trait {
            // Whatever has this trait has them too.
            for (of, all) in reach.iter_mut() {
                if *of == decl.name || all.contains(decl.name) {
                    all.insert(name);
                    all.extend(&found);
                }
            }
        }
    }
}

pub fn not_a_trait(listed: &Ident, names: &Names) -> Diagnostic {
    match names.get(listed.name.as_str()) {
        Some(&(kind, declared)) if kind != Kind::Trait => Diagnostic::error(format!(
            "`{}` is {} {}, not a trait",
            listed.name,
            kind.article(),
            kind.noun()
        ))
        .with_note_at(declared, "declared here"),
        _ => Diagnostic::error(format!("cannot find trait `{}`", listed.name)),
    }
    .with_span(listed.span)
}

struct Composer<'c, 'a> {
    traits: &'c HashMap<&'a str, &'c Decl<'a>>,
    reach: &'c Reach<'a>,
    names: &'c Names<'a>,
}

impl<'a> Composer<'_, 'a> {
    fn compose(&self, decl: &Decl<'a>, is_trait: bool, found: &mut Found) -> Composed<'a> {
        // Every trait it has, each once: those it lists, in order, each
        // followed by those that one has.
        let mut having: Vec<&'a str> = Vec::new();
        let mut waiting: Vec<&str> = decl.traits.iter().rev().copied().collect();
        while let Some(name) = waiting.pop() {
            if !having.contains(&name) {
                having.push(name);
                waiting.extend(self.traits[name].traits.iter().rev());
            }
        }
        let declared = self.declared(decl, is_trait, &having, found.diagnostics);
        let meanings = self.meanings(decl, is_trait, &having, &declared, found);
        let state = self.state(decl, is_trait, &having, &meanings, found);
        // What gives a property its value is done with.
        let is_member = |property: &Property| {
            let name = property.name.name.as_str();
            !meanings.contains_key(name) && (BUILT_IN.contains(&name) || !decl.incomplete)
        };
        let whose = decl.kind(is_trait);
        let mut fragments: Vec<Fragment> = decl
            .fragments
            .iter()
            .map(|&fragment| {
                let mut own = fragment.clone();
                own.properties.retain(is_member);
                Naming {
                    object: (!is_trait).then_some(decl.name),
                    meanings: &meanings,
                    whose: Some(&whose),
                    found,
                }
                .members(&mut own);
                Fragment {
                    decl: own,
                    source: None,
                }
            })
            .collect();
        // What it gets from its traits, as it is in this object.
        let mut got: Vec<(&'a str, &'a ObjectDecl, ObjectDecl)> = Vec::new();
        for &name in &having {
            for &fragment in &self.traits[name].fragments {
                let mut resolved = fragment.clone();
                resolved.properties.retain(is_member);
                if !is_trait {
                    Naming {
                        object: Some(decl.name),
                        meanings: &meanings,
                        whose: None,
                        found,
                    }
                    .members(&mut resolved);
                }
                got.push((name, fragment, resolved));
            }
        }
        let methods = self.methods(
            decl,
            is_trait,
            &having,
            &declared,
            &mut fragments,
            &mut got,
            found.diagnostics,
        );
        let kept = self.kept(decl, is_trait, &having, &fragments, got, found.diagnostics);
        // A trait's own members are checked where they are declared.
        if !is_trait {
            fragments.extend(kept);
        }
        let symbols = declared
            .iter()
            .filter(|declared| is_trait && !declared.clashes)
            .filter_map(|declared| {
                Some(Symbol {
                    name: format!("self.{}", declared.decl.name.name),
                    kind: kind(declared.decl.ty)?,
                    span: declared.decl.name.span,
                })
            })
            .collect();
        let incomplete = decl.incomplete || having.iter().any(|name| self.traits[name].incomplete);
        Composed {
            methods,
            incomplete,
            name: decl.name,
            span: decl.fragments[0].name.span,
            is_trait,
            traits: having,
            fragments,
            state,
            symbols,
        }
    }

    /// The methods `decl` has: those of its `fragments`, and those it `got`
    /// from the traits in `having`. They are left out of both.
    #[allow(clippy::too_many_arguments)]
    fn methods(
        &self,
        decl: &Decl<'a>,
        is_trait: bool,
        having: &[&'a str],
        declared: &[Declared<'a>],
        fragments: &mut [Fragment<'a>],
        got: &mut [(&'a str, &'a ObjectDecl, ObjectDecl)],
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<Method<'a>> {
        let this = decl.kind(is_trait);
        let own = fragments.iter_mut().map(|own| (None, &mut own.decl));
        let from = got.iter_mut().map(|(name, _, decl)| (Some(*name), decl));
        let mut all: Vec<Method> = Vec::new();
        for (source, fragment) in own.chain(from) {
            for method in std::mem::take(&mut fragment.methods) {
                let name = method.name.name.as_str();
                let same = |m: &&Method| m.source == source && m.decl.name.name == name;
                let error = if source.is_some() {
                    None
                } else if decl.name == "ego" && !is_trait {
                    Some(
                        Diagnostic::error("`ego` cannot have methods yet")
                            .with_note("only other objects, and traits, can"),
                    )
                } else if methods::BUILT_IN.contains(&name) {
                    Some(
                        Diagnostic::error(format!("`{name}` is a built-in method"))
                            .with_note("a method needs another name"),
                    )
                } else if BUILT_IN.contains(&name) {
                    Some(
                        Diagnostic::error(format!("`{name}` is a property objects already have"))
                            .with_note("a method needs another name"),
                    )
                } else {
                    all.iter().find(same).map(|first| {
                        Diagnostic::error(format!("{this} has more than one method `{name}`"))
                            .with_note_at(first.decl.name.span, "first declared here")
                    })
                };
                match error {
                    Some(error) => diagnostics.push(error.with_span(method.name.span)),
                    // Another in the same trait is reported there.
                    None if all.iter().any(|m| same(&m)) => {}
                    None => all.push(Method {
                        source,
                        decl: method,
                    }),
                }
            }
        }
        let mut seen = BTreeSet::new();
        for method in &all {
            let name = method.decl.name.name.as_str();
            if !seen.insert(name) {
                continue;
            }
            let those: Vec<&Method> = all.iter().filter(|m| m.decl.name.name == name).collect();
            let sources: Vec<&str> = those.iter().filter_map(|m| m.source).collect();
            if let Some(property) = declared.iter().find(|d| d.decl.name.name == name) {
                // Reported for the trait that has both.
                let reported = property.source.is_some_and(|property| {
                    let mut sources = sources.iter();
                    sources.any(|source| self.together(having, source, property))
                });
                if reported && method.source.is_some() {
                    continue;
                }
                let (method_at, property_at) = (method.decl.name.span, property.decl.name.span);
                let error = Diagnostic::error(format!(
                    "{this} has both a method and a property called `{name}`"
                ));
                diagnostics.push(match (method.source, property.source) {
                    (None, _) => error
                        .with_span(method_at)
                        .with_note_at(property_at, "the property is declared here"),
                    (_, None) => error
                        .with_span(property_at)
                        .with_note_at(method_at, "the method is declared here"),
                    _ => error
                        .with_span(decl.fragments[0].name.span)
                        .with_note_at(method_at, "the method is declared here")
                        .with_note_at(property_at, "the property is declared here"),
                });
                continue;
            }
            if method.source.is_none() {
                continue;
            }
            let left = self.left(&sources);
            if let Some((one, other)) = self.disagreement(&left, having, |_, _| true, |_, _| true) {
                let at = |source: &str| {
                    let mut those = those.iter();
                    let found = those.find(|m| m.source == Some(source));
                    found.expect("a method").decl.name.span
                };
                diagnostics.push(disagree(
                    decl,
                    is_trait,
                    &format!("both have a method `{name}`"),
                    &format!("a method `{name}`"),
                    [(one, at(one)), (other, at(other))],
                ));
            }
        }
        all
    }

    /// The properties that traits declare which `decl` has, each once.
    fn declared(
        &self,
        decl: &Decl<'a>,
        is_trait: bool,
        having: &[&'a str],
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<Declared<'a>> {
        let mut all: Vec<Declared> = Vec::new();
        for property in decl
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.declared)
        {
            let name = property.name.name.as_str();
            let error = if !is_trait {
                Diagnostic::error("only a trait can declare a property").with_note(
                    "an object can write the value wherever it is needed; what changes as the \
                     game runs is a variable, as in `var $lit = false;`",
                )
            } else if BUILT_IN.contains(&name) {
                Diagnostic::error(format!("`{name}` is a property objects already have"))
                    .with_note("a property that a trait declares needs another name")
            } else if let Some(first) = all.iter().find(|one| one.decl.name.name == name) {
                Diagnostic::error(format!("property `{name}` is declared more than once"))
                    .with_note_at(first.decl.name.span, "first declared here")
            } else {
                all.push(Declared {
                    decl: property,
                    source: None,
                    clashes: false,
                });
                continue;
            };
            diagnostics.push(error.with_span(property.name.span));
        }
        for &source in having {
            let fragments = &self.traits[source].fragments;
            for property in fragments.iter().flat_map(|fragment| &fragment.declared) {
                let name = property.name.name.as_str();
                if BUILT_IN.contains(&name) {
                    continue;
                }
                let first = all.iter_mut().find(|one| one.decl.name.name == name);
                let Some(first) = first else {
                    all.push(Declared {
                        decl: property,
                        source: Some(source),
                        clashes: false,
                    });
                    continue;
                };
                // Its first declaration in a trait counts, and one of the
                // same type is the same property.
                if first.source == Some(source) || first.decl.ty == property.ty {
                    continue;
                }
                // Reported for the trait.
                let reported = first
                    .source
                    .is_some_and(|first| self.together(having, first, source));
                if !(reported || first.clashes) {
                    let this = first.source.unwrap_or(decl.name);
                    diagnostics.push(
                        Diagnostic::error(format!(
                            "{} gets property `{name}` with two different types",
                            decl.kind(is_trait)
                        ))
                        .with_span(decl.fragments[0].name.span)
                        .with_note_at(
                            first.decl.name.span,
                            format!("trait `{this}` declares it as {}", first.decl.ty.noun()),
                        )
                        .with_note_at(
                            property.name.span,
                            format!("trait `{source}` declares it as {}", property.ty.noun()),
                        )
                        .with_note("one of them needs another name"),
                    );
                }
                first.clashes = true;
            }
        }
        all
    }

    /// What each property in `declared` stands for in `decl`, whose own
    /// values for them are checked.
    fn meanings(
        &self,
        decl: &Decl<'a>,
        is_trait: bool,
        having: &[&'a str],
        declared: &[Declared<'a>],
        found: &mut Found,
    ) -> Meanings<'a> {
        let mut meanings = Meanings::new();
        for Declared {
            decl: property,
            source,
            clashes,
        } in declared
        {
            let name = property.name.name.as_str();
            let ty = property.ty;
            // Its own value, or `Err` after an error in it.
            let mut own: Option<Result<&Expr, ()>> = None;
            let mut first: Option<&Property> = None;
            if let (None, Some(value)) = (source, &property.value) {
                own = Some(self.value(&decl.kind(is_trait), name, ty, value, found));
            }
            let given = decl
                .fragments
                .iter()
                .flat_map(|fragment| &fragment.properties);
            for given in given.filter(|given| given.name.name == name) {
                if let Some(first) = first {
                    found.diagnostics.push(super::repeated(given, first));
                } else if source.is_none() {
                    found.diagnostics.push(
                        Diagnostic::error(format!(
                            "{} declares `{name}` itself",
                            decl.kind(is_trait)
                        ))
                        .with_span(given.name.span)
                        .with_note_at(property.name.span, "declared here")
                        .with_note(format!(
                            "a value for objects that give none goes there, as in \
                             `property {name} : {} = VALUE;`",
                            ty.name()
                        )),
                    );
                } else if *clashes {
                    own = Some(Err(()));
                } else if let Some(more) = given.more.first() {
                    found.diagnostics.push(
                        Diagnostic::error(format!("`{name}` takes one value, not a list"))
                            .with_span(more.span()),
                    );
                    own = Some(Err(()));
                } else {
                    own = Some(self.value(&decl.kind(is_trait), name, ty, &given.value, found));
                }
                first = Some(given);
            }
            if *clashes {
                meanings.insert(name, (ty, Meaning::Nothing));
                continue;
            }
            let value = own.or_else(|| {
                let value = self.given(decl, is_trait, having, property, found.diagnostics)?;
                // An error in it is reported for the trait.
                Some(match literal_or_name(name, ty, value, self.names) {
                    Ok(()) => Ok(value),
                    Err(_) => Err(()),
                })
            });
            let meaning = match value {
                _ if is_trait => Meaning::Any,
                Some(Ok(Expr::Name(value))) => Meaning::Name(value.name.clone()),
                Some(Ok(value)) => Meaning::Literal(value.clone()),
                Some(Err(())) => Meaning::Nothing,
                None => {
                    // It may come from a trait that was not found.
                    if !decl.incomplete {
                        let source = source.expect("a trait's property");
                        found.diagnostics.push(
                            Diagnostic::error(format!(
                                "{} has no value for `{name}`",
                                decl.kind(is_trait)
                            ))
                            .with_span(decl.fragments[0].name.span)
                            .with_note_at(
                                property.name.span,
                                format!("trait `{source}` declares it here, as {}", ty.noun()),
                            )
                            .with_note(format!("give it one, as in `{name} = VALUE;`")),
                        );
                    }
                    Meaning::Nothing
                }
            };
            meanings.insert(name, (ty, meaning));
        }
        meanings
    }

    /// Checks a value for property `name` where `whose` gives it.
    fn value<'e>(
        &self,
        whose: &str,
        name: &str,
        ty: PropertyType,
        value: &'e Expr,
        found: &mut Found,
    ) -> Result<&'e Expr, ()> {
        if let Err(error) = literal_or_name(name, ty, value, self.names) {
            found.diagnostics.push(error);
            return Err(());
        }
        let digits = match value {
            Expr::Int { digits, .. } => Some(digits.clone()),
            Expr::Str { .. } => None,
            _ => return Ok(value),
        };
        found.given.push(game::Given {
            name: format!("`{name}` of {whose}"),
            digits,
            span: value.span(),
            uses: Vec::new(),
        });
        Ok(value)
    }

    /// The value the traits in `having` give `property`: the first one's if
    /// they disagree, which is reported.
    fn given(
        &self,
        decl: &Decl<'a>,
        is_trait: bool,
        having: &[&'a str],
        property: &PropertyDecl,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<&'a Expr> {
        let name = property.name.name.as_str();
        let declares = |of: &str| {
            let mut declared = self.traits[of].fragments.iter().flat_map(|f| &f.declared);
            declared.find(|declared| declared.name.name == name)
        };
        let mut givers: Vec<(&'a str, Span, &'a Expr)> = Vec::new();
        for &giver in having {
            if let Some(declared) = declares(giver) {
                givers.extend(
                    declared
                        .value
                        .as_ref()
                        .map(|value| (giver, declared.name.span, value)),
                );
            // One it does not have is reported there.
            } else if self.reach[giver].iter().any(|of| declares(of).is_some()) {
                let fragments = self.traits[giver].fragments.iter();
                let given = fragments
                    .flat_map(|fragment| &fragment.properties)
                    .find(|given| given.name.name == name);
                givers.extend(given.map(|given| (giver, given.name.span, &given.value)));
            }
        }
        let names: Vec<&str> = givers.iter().map(|(giver, ..)| *giver).collect();
        let left = self.left(&names);
        givers.retain(|(giver, ..)| left.contains(giver));
        let &(_, _, value) = givers.first()?;
        let by = |name: &str| {
            givers
                .iter()
                .find(|(giver, ..)| *giver == name)
                .expect("a giver")
        };
        // These are never `self.NAME`, so they are the same for every object.
        let differ = |one: &str, other: &str| same_value(by(one).2, by(other).2) != Some(true);
        if let Some((one, other)) = self.disagreement(&left, having, differ, differ) {
            diagnostics.push(disagree(
                decl,
                is_trait,
                &format!("give `{name}` different values"),
                &format!("a `{name}`"),
                [(one, by(one).1), (other, by(other).1)],
            ));
        }
        Some(value)
    }

    /// Of `those` traits, the ones that no other of them has.
    fn left(&self, those: &[&'a str]) -> Vec<&'a str> {
        methods::left(self.reach, those)
    }

    /// Whether one of the traits in `having` has both `one` and `other`, or
    /// is one and has the other, so that their disagreement is reported
    /// there.
    fn together(&self, having: &[&str], one: &str, other: &str) -> bool {
        having.iter().any(|name| self.has_both(name, one, other))
    }

    /// Whether trait `name` has both `one` and `other`, or is one and has the
    /// other.
    fn has_both(&self, name: &str, one: &str, other: &str) -> bool {
        let has = |wanted: &str| name == wanted || self.reach[name].contains(wanted);
        has(one) && has(other)
    }

    /// The first two of the traits `left`, each of which gives something of
    /// its own, that `disagree` here, unless that is reported for a trait in
    /// `having`. That is so if it has both, and two that it has disagree
    /// `anywhere`, whatever a property's value is.
    fn disagreement(
        &self,
        left: &[&'a str],
        having: &[&'a str],
        disagree: impl Fn(&'a str, &'a str) -> bool,
        anywhere: impl Fn(&'a str, &'a str) -> bool,
    ) -> Option<(&'a str, &'a str)> {
        // Not only with the first: what that one gives may not be known yet.
        let pairs = || {
            let after = |at: usize| left[at + 1..].iter();
            (0..left.len()).flat_map(move |at| after(at).map(move |&other| (left[at], other)))
        };
        let reported: Vec<&str> = having
            .iter()
            .copied()
            .filter(|name| {
                pairs().any(|(one, other)| self.has_both(name, one, other) && anywhere(one, other))
            })
            .collect();
        pairs().find(|&(one, other)| disagree(one, other) && !self.together(&reported, one, other))
    }

    /// The fragments `got` from the traits in `having`, each with its trait
    /// and as written there, with only the properties and handlers that
    /// nothing replaces. `own` are the declaration's own.
    fn kept(
        &self,
        decl: &Decl<'a>,
        is_trait: bool,
        having: &[&'a str],
        own: &[Fragment],
        got: Vec<(&'a str, &'a ObjectDecl, ObjectDecl)>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<Fragment<'a>> {
        // For each member, the traits that have it, and where each first
        // does. The members are in the order they are first found.
        let mut properties: Vec<(&str, Vec<(&'a str, Values)>)> = Vec::new();
        let mut handlers: Vec<(HandlerKey, Vec<(&'a str, Span)>)> = Vec::new();
        // What each of those handlers is for as written, with `self`, and
        // what stands for an object, as they are in a trait.
        let mut written: BTreeSet<(HandlerKey, &str, HandlerKey)> = BTreeSet::new();
        for (name, as_written, fragment) in &got {
            for property in &fragment.properties {
                let key = property.name.name.as_str();
                let mut all = as_written.properties.iter();
                let as_written = all
                    .find(|written| written.name.span == property.name.span)
                    .expect("the property as written");
                add(&mut properties, key, name, [property, as_written]);
            }
            for (handler, as_written) in fragment.handlers.iter().zip(&as_written.handlers) {
                let key = handler_key(handler);
                let span = handler.on.to(handler.event.span);
                written.insert((key.clone(), name, handler_key(as_written)));
                add(&mut handlers, key, name, span);
            }
        }
        let own_properties: BTreeSet<&str> = own
            .iter()
            .flat_map(|fragment| &fragment.decl.properties)
            .map(|property| property.name.name.as_str())
            .collect();
        let own_handlers: BTreeSet<HandlerKey> = own
            .iter()
            .flat_map(|fragment| &fragment.decl.handlers)
            .map(handler_key)
            .collect();

        let mut kept_properties: BTreeSet<(String, &str)> = BTreeSet::new();
        for (key, givers) in &properties {
            if own_properties.contains(key) {
                continue;
            }
            let names: Vec<&str> = givers.iter().map(|(name, _)| *name).collect();
            let left = self.left(&names);
            kept_properties.insert((key.to_string(), left[0]));
            let given = |name: &str| givers.iter().find(|(n, _)| *n == name).expect("a giver").1;
            // In a trait that has both, they may only be the same for some
            // objects, which is not an error there.
            let anywhere = |one: &str, other: &str| {
                same_property(given(one)[1], given(other)[1]) == Some(false)
            };
            let here = |one: &str, other: &str| {
                if is_trait {
                    anywhere(one, other)
                } else {
                    same_property(given(one)[0], given(other)[0]) != Some(true)
                }
            };
            if let Some((one, other)) = self.disagreement(&left, having, here, anywhere) {
                diagnostics.push(disagree(
                    decl,
                    is_trait,
                    &format!("give `{key}` different values"),
                    &format!("a `{key}`"),
                    [
                        (one, given(one)[0].name.span),
                        (other, given(other)[0].name.span),
                    ],
                ));
            }
        }
        let mut kept_handlers: BTreeSet<(HandlerKey, &str)> = BTreeSet::new();
        for (key, givers) in &handlers {
            if own_handlers.contains(key) {
                continue;
            }
            let names: Vec<&str> = givers.iter().map(|(name, _)| *name).collect();
            let left = self.left(&names);
            kept_handlers.insert((key.clone(), left[0]));
            // Two handlers that are only the same once `self` is this object
            // are not the same in a trait that has both, so nothing has been
            // reported there.
            let same_in_traits = |one: &'a str, other: &'a str| {
                written
                    .iter()
                    .filter(|(k, name, _)| k == key && *name == one)
                    .any(|(_, _, as_written)| {
                        written.contains(&(key.clone(), other, as_written.clone()))
                    })
            };
            if let Some((one, other)) =
                self.disagreement(&left, having, |_, _| true, same_in_traits)
            {
                let span = |name: &str| givers.iter().find(|(n, _)| *n == name).expect("a giver").1;
                let written = match &key.1 {
                    Some(args) => format!("`on {}({})`", key.0, args.join(", ")),
                    None => format!("`on {}`", key.0),
                };
                diagnostics.push(disagree(
                    decl,
                    is_trait,
                    &format!("both have {written}"),
                    &format!("an {written}"),
                    [(one, span(one)), (other, span(other))],
                ));
            }
        }

        let mut kept = Vec::new();
        for (name, _, mut left) in got {
            left.properties
                .retain(|property| kept_properties.contains(&(property.name.name.clone(), name)));
            left.handlers
                .retain(|handler| kept_handlers.contains(&(handler_key(handler), name)));
            if !(left.properties.is_empty() && left.handlers.is_empty()) {
                kept.push(Fragment {
                    decl: left,
                    source: Some(name),
                });
            }
        }
        kept
    }

    /// The bindings `decl` has, and their first values.
    fn state(
        &self,
        decl: &Decl<'a>,
        is_trait: bool,
        having: &[&'a str],
        meanings: &Meanings<'a>,
        found: &mut Found,
    ) -> Vec<StateVar<'a>> {
        // `ego` cannot have any, which is reported.
        if decl.name == "ego" && !is_trait {
            return Vec::new();
        }
        // What a first value is here, given by `source`. `self` is left for
        // the checker.
        let whose = decl.kind(is_trait);
        let resolve = |value: &Expr, source: Option<&str>, found: &mut Found| {
            let mut value = value.clone();
            Naming {
                object: None,
                meanings,
                whose: source.is_none().then_some(whose.as_str()),
                found,
            }
            .expr(&mut value);
            value
        };
        let mut state: Vec<StateVar> = Vec::new();
        let mut index: HashMap<&str, usize> = HashMap::new();
        let sources = std::iter::once((None, decl.fragments.as_slice())).chain(
            having
                .iter()
                .map(|&name| (Some(name), self.traits[name].fragments.as_slice())),
        );
        for (source, fragments) in sources {
            for binding in fragments.iter().flat_map(|fragment| &fragment.bindings) {
                let name = binding.name.name.as_str();
                let Some(&first) = index.get(name) else {
                    index.insert(name, state.len());
                    state.push(StateVar {
                        binding: ast::Binding {
                            value: resolve(&binding.value, source, found),
                            ..binding.clone()
                        },
                        source,
                        firsts: Vec::new(),
                        clashes: false,
                    });
                    continue;
                };
                state[first].clashes = true;
                let first = &state[first];
                match (first.source, source) {
                    (None, None) => found.diagnostics.push(
                        Diagnostic::error(format!("`{name}` is declared more than once"))
                            .with_span(binding.name.span)
                            .with_note_at(first.binding.name.span, "first declared here"),
                    ),
                    // Reported for the trait.
                    (Some(one), Some(other)) if self.together(having, one, other) => {}
                    (None, Some(other)) => found.diagnostics.push(
                        Diagnostic::error(format!(
                            "{} already has a `{name}`, from trait `{other}`",
                            decl.kind(is_trait)
                        ))
                        .with_span(first.binding.name.span)
                        .with_note_at(binding.name.span, format!("declared in `{other}` here"))
                        .with_note(
                            "a trait's variable cannot be replaced; to start it with another \
                             value, leave out `var` or `let`",
                        ),
                    ),
                    (one, Some(other)) => found.diagnostics.push(
                        Diagnostic::error(format!(
                            "{} gets two different variables called `{name}`",
                            decl.kind(is_trait)
                        ))
                        .with_span(decl.fragments[0].name.span)
                        .with_note_at(
                            first.binding.name.span,
                            format!("one from trait `{}`", one.expect("a trait")),
                        )
                        .with_note_at(binding.name.span, format!("one from trait `{other}`"))
                        .with_note("one of them needs another name"),
                    ),
                    (Some(_), None) => unreachable!("its own bindings come first"),
                }
            }
        }
        // Its own first values, then its traits'.
        let mut own: HashMap<&str, Span> = HashMap::new();
        for first in decl.fragments.iter().flat_map(|fragment| &fragment.firsts) {
            let name = first.name.name.as_str();
            let var = index.get(name).map(|&at| &mut state[at]);
            let error = if let Some(&given) = own.get(name) {
                Diagnostic::error(format!("`{name}` is given more than one first value"))
                    .with_note_at(given, "first given here")
            } else {
                own.insert(name, first.name.span);
                match var {
                    None if decl.incomplete => continue,
                    None => Diagnostic::error(format!(
                        "no trait gives `{name}` to {}",
                        decl.kind(is_trait)
                    ))
                    .with_note(format!(
                        "`{name} = VALUE;` starts a trait's variable with another value; \
                             `var {name} = VALUE;` declares one"
                    )),
                    Some(var) if var.source.is_none() => Diagnostic::error(format!(
                        "{} declares `{name}` itself, with a first value",
                        decl.kind(is_trait)
                    ))
                    .with_note_at(var.binding.name.span, "declared here"),
                    Some(var) if !var.binding.mutable => {
                        Diagnostic::error(format!("cannot give `{name}` another value"))
                            .with_note_at(
                                var.binding.keyword,
                                "it is declared with `let`, so every object has the same",
                            )
                    }
                    Some(var) => {
                        var.firsts.push((resolve(&first.value, None, found), None));
                        continue;
                    }
                }
            };
            found.diagnostics.push(error.with_span(first.name.span));
        }
        for (&name, &at) in &index {
            let Some(source) = state[at].source.filter(|_| state[at].firsts.is_empty()) else {
                continue;
            };
            let mut givers: Vec<(&'a str, &'a Expr)> = Vec::new();
            for &giver in having {
                let first = self.traits[giver]
                    .fragments
                    .iter()
                    .flat_map(|fragment| &fragment.firsts)
                    .find(|first| first.name.name == name);
                // Another trait's error is reported there.
                if let Some(first) = first
                    && self.reach[giver].contains(source)
                {
                    givers.push((giver, &first.value));
                }
            }
            let names: Vec<&str> = givers.iter().map(|(giver, _)| *giver).collect();
            let left = self.left(&names);
            for (giver, value) in givers {
                // Those that differ are reported once they are worked out.
                if left.contains(&giver) && state[at].binding.mutable {
                    let value = resolve(value, Some(giver), found);
                    state[at].firsts.push((value, Some(giver)));
                }
            }
        }
        state
    }
}

/// Adds what `giver` first gives for `key` to `all`.
fn add<'a, K: PartialEq, V>(
    all: &mut Vec<(K, Vec<(&'a str, V)>)>,
    key: K,
    giver: &'a str,
    value: V,
) {
    let at = all.iter().position(|(k, _)| *k == key).unwrap_or_else(|| {
        all.push((key, Vec::new()));
        all.len() - 1
    });
    if !all[at].1.iter().any(|(name, _)| *name == giver) {
        all[at].1.push((giver, value));
    }
}

fn disagree(
    decl: &Decl,
    is_trait: bool,
    how: &str,
    needs: &str,
    [(one, one_at), (other, other_at)]: [(&str, Span); 2],
) -> Diagnostic {
    let this = decl.kind(is_trait);
    Diagnostic::error(format!("traits `{one}` and `{other}` of {this} {how}"))
        .with_span(decl.fragments[0].name.span)
        .with_note_at(one_at, format!("in `{one}` here"))
        .with_note_at(other_at, format!("in `{other}` here"))
        .with_note(format!(
            "give {this} {needs} of its own, which replaces both"
        ))
}

/// What a handler handles.
fn handler_key(handler: &Handler) -> HandlerKey {
    let args = handler.args.as_ref().map(|args| {
        args.values
            .iter()
            .map(|value| match value {
                Expr::Name(name) => name.name.clone(),
                // Not an object, which is reported.
                _ => String::new(),
            })
            .collect()
    });
    (handler.event.name.clone(), args)
}

/// Whether two properties of one name have the same value, or `None` if that
/// depends on the object.
fn same_property(one: &Property, other: &Property) -> Option<bool> {
    if one.more.len() != other.more.len() {
        return Some(false);
    }
    let mut same = same_value(&one.value, &other.value);
    for (one, other) in one.more.iter().zip(&other.more) {
        same = match (same, same_value(one, other)) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        };
    }
    same
}

/// Whether two property values, which are names, integers or strings, are the
/// same, or `None` if that depends on the object.
fn same_value(one: &Expr, other: &Expr) -> Option<bool> {
    let depends = |value: &Expr| matches!(value, Expr::Name(name) if is_property(name));
    Some(match (one, other) {
        (Expr::Name(one), Expr::Name(other)) if one.name == other.name => true,
        _ if depends(one) || depends(other) => return None,
        (Expr::Int { digits: one, .. }, Expr::Int { digits: other, .. }) => {
            one.trim_start_matches('0') == other.trim_start_matches('0')
        }
        (Expr::Str { parts: one, .. }, Expr::Str { parts: other, .. }) => {
            one.len() == other.len()
                && one.iter().zip(other).all(|parts| match parts {
                    (StrPart::Text(one), StrPart::Text(other)) => one.text == other.text,
                    _ => false,
                })
        }
        _ => false,
    })
}

/// Whether `name` is `self.NAME`.
fn is_property(name: &Ident) -> bool {
    name.name.starts_with("self.")
}

/// The kind of declaration a property of type `ty` names, if it does.
fn kind(ty: PropertyType) -> Option<Kind> {
    match ty {
        PropertyType::Object => Some(Kind::Object),
        PropertyType::Room => Some(Kind::Room),
        PropertyType::View => Some(Kind::View),
        PropertyType::String | PropertyType::Integer => None,
    }
}

/// Checks that `value` can be that of property `name`, whose type is `ty`.
fn literal_or_name(
    name: &str,
    ty: PropertyType,
    value: &Expr,
    names: &Names,
) -> Result<(), Diagnostic> {
    let span = value.span();
    if let Expr::Name(written) = value
        && (written.name == "self" || is_property(written))
    {
        return Err(Diagnostic::error(format!(
            "the value of `{name}` cannot be `{}`",
            written.name
        ))
        .with_span(span)
        .with_note("it is a declaration's name, a string literal or an integer literal"));
    }
    let Some(kind) = kind(ty) else {
        return match (ty, value) {
            (PropertyType::Integer, Expr::Int { .. }) => Ok(()),
            (PropertyType::String, Expr::Str { parts, .. }) => {
                let interpolated = parts.iter().find_map(|part| match part {
                    StrPart::Var(name) => Some(name.span),
                    StrPart::Text(_) => None,
                });
                match interpolated {
                    None => Ok(()),
                    Some(span) => Err(Diagnostic::error(format!(
                        "`{name}` cannot interpolate a binding"
                    ))
                    .with_span(span)
                    .with_note("a property's value is fixed when the game is compiled")
                    .with_note("write `\\$` for a dollar sign")),
                }
            }
            _ => Err(
                Diagnostic::error(format!("`{name}` must be {} literal", ty.noun()))
                    .with_span(span),
            ),
        };
    };
    super::resolve(value, name, kind, names)?;
    if matches!(value, Expr::Name(value) if value.name == "ego") {
        return Err(Diagnostic::error(format!("`{name}` cannot be `ego`"))
            .with_span(span)
            .with_note("`ego` is the player, and is not used as other objects are"));
    }
    Ok(())
}

/// Replaces `self`, and `self.NAME`, by what they stand for.
struct Naming<'n, 'd, 'a> {
    /// The object that `self` is, or `None` to leave it as it is.
    object: Option<&'n str>,
    meanings: &'n Meanings<'a>,
    /// The object or trait that this is written in, for errors, or `None`
    /// if they have been reported for the trait it comes from.
    whose: Option<&'n str>,
    found: &'n mut Found<'d>,
}

impl Naming<'_, '_, '_> {
    /// In the properties and handlers of `decl`. Its bindings are apart from
    /// it by now.
    fn members(&mut self, decl: &mut ObjectDecl) {
        for property in &mut decl.properties {
            self.expr(&mut property.value);
            for value in &mut property.more {
                self.expr(value);
            }
        }
        for handler in &mut decl.handlers {
            for value in handler.args.iter_mut().flat_map(|args| &mut args.values) {
                self.expr(value);
            }
            self.stmts(&mut handler.body);
        }
        for method in &mut decl.methods {
            self.stmts(&mut method.body);
        }
    }

    /// Reports what `self.NAME` cannot be, unless it has been.
    fn unresolved(&mut self, ident: &Ident, error: impl FnOnce(&str) -> Diagnostic) {
        self.found.unresolved.push(ident.span);
        if let Some(whose) = self.whose {
            let error = error(whose).with_span(ident.span);
            self.found.diagnostics.push(error);
        }
    }

    /// In a name that is used as an object's.
    fn ident(&mut self, ident: &mut Ident) {
        if ident.name == "self" {
            if let Some(object) = self.object {
                ident.name = object.to_string();
            }
            return;
        }
        let Some(name) = ident.name.strip_prefix("self.") else {
            return;
        };
        match self.meanings.get(name) {
            None => {
                let name = name.to_string();
                self.unresolved(ident, |whose| {
                    Diagnostic::error(format!("{whose} has no property `{name}`")).with_note(
                        "`self.NAME` is the value of a property that a trait declares, as in \
                         `property NAME : TYPE;`",
                    )
                });
            }
            Some((_, Meaning::Name(name))) => ident.name = name.clone(),
            Some((_, Meaning::Nothing)) => self.found.unresolved.push(ident.span),
            Some((ty, _)) if kind(*ty).is_none() => {
                let (ty, written) = (ty.noun(), ident.name.clone());
                self.unresolved(ident, |_| {
                    Diagnostic::error(format!("`{written}` is {ty}, not an object"))
                });
            }
            Some(_) => {}
        }
    }

    fn expr(&mut self, expr: &mut Expr) {
        match expr {
            Expr::Str { .. }
            | Expr::Int { .. }
            | Expr::Bool { .. }
            | Expr::Var(_)
            | Expr::Given { .. } => {}
            Expr::Name(name) => {
                let meaning = name
                    .name
                    .strip_prefix("self.")
                    .and_then(|name| self.meanings.get(name));
                match meaning {
                    Some((_, Meaning::Literal(value))) => *expr = self.literal(value, name.span),
                    Some((ty, Meaning::Any)) if kind(*ty).is_none() => {
                        *expr = Expr::Given {
                            name: name.clone(),
                            ty: *ty,
                        };
                    }
                    _ => self.ident(name),
                }
            }
            Expr::ObjectVar { object, .. } => self.ident(object),
            Expr::Not { operand, .. } => self.expr(operand),
            Expr::Binary { lhs, rhs, .. } => {
                self.expr(lhs);
                self.expr(rhs);
            }
            Expr::Group { inner, span } => {
                self.expr(inner);
                *span = span.with_given(inner.span().given);
            }
            Expr::Method(call) => {
                self.ident(&mut call.receiver);
                for arg in &mut call.args {
                    self.expr(arg);
                }
            }
        }
    }

    /// `value` where `self.NAME`, at `at`, stands for it. A character that
    /// cannot be used is still reported where it is written.
    fn literal(&mut self, value: &Expr, at: Span) -> Expr {
        let written = value.span();
        self.found.uses.push((written, at));
        let given = self.found.given.iter();
        let index = given.enumerate().find(|(_, given)| given.span == written);
        let at = at.with_given(index.and_then(|(index, _)| u32::try_from(index).ok()));
        match value {
            Expr::Str { parts, .. } => Expr::Str {
                parts: parts.clone(),
                span: at,
            },
            Expr::Int { digits, .. } => Expr::Int {
                digits: digits.clone(),
                span: at,
            },
            _ => unreachable!("a string or an integer literal"),
        }
    }

    fn stmts(&mut self, stmts: &mut [Stmt]) {
        for stmt in stmts {
            match stmt {
                Stmt::Call(call) => {
                    for arg in &mut call.args {
                        self.expr(arg);
                    }
                }
                Stmt::Supplied(call) => {
                    for arg in &mut call.args {
                        self.expr(arg);
                    }
                }
                Stmt::Method(call) => {
                    self.ident(&mut call.receiver);
                    for arg in &mut call.args {
                        self.expr(arg);
                    }
                }
                Stmt::Assign(assign) => {
                    if let Some(target) = &mut assign.object {
                        self.ident(target);
                    }
                    self.expr(&mut assign.value);
                }
                Stmt::SetProperty(property) => self.expr(&mut property.value),
                Stmt::If(chain) => {
                    for branch in &mut chain.branches {
                        self.expr(&mut branch.condition);
                        self.stmts(&mut branch.body);
                    }
                    if let Some(otherwise) = &mut chain.otherwise {
                        self.stmts(otherwise);
                    }
                }
                Stmt::Binding(binding) => self.expr(&mut binding.value),
                Stmt::Block(block) => self.stmts(&mut block.body),
                Stmt::With(with) => {
                    self.ident(&mut with.receiver);
                    self.stmts(&mut with.body);
                }
            }
        }
    }
}
