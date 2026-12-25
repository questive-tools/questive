//! Works out what each object gets from its traits, as defined in
//! `docs/DESIGN.md`, before anything in it is checked.
//!
//! An object, or a trait, has everything in its own fragments, and what its
//! traits have, and theirs, unless something replaces it. One declaration's
//! member replaces another's if it has the other as a trait, directly or
//! through others. If two are left, neither of which replaces the other,
//! the traits disagree.
//!
//! The checker then checks each object as if everything it gets were written
//! in it, and each trait once by itself, so that its errors are reported
//! once, and even if no object has it.

use std::collections::{BTreeSet, HashMap};

use crate::ast::{self, Expr, Handler, Ident, Item, ObjectDecl, Program, Property, Stmt, StrPart};
use crate::diagnostic::Diagnostic;
use crate::source::Span;

use super::{Kind, Names};

/// An object or a trait, and everything it gets.
pub struct Composed<'a> {
    pub name: &'a str,
    /// The name in its first declaration.
    pub span: Span,
    pub is_trait: bool,
    /// Its own fragments, in declaration order, and for an object, then what
    /// is left of the fragments of each trait it has.
    pub fragments: Vec<Fragment<'a>>,
    /// Its own bindings, and those its traits give it, each name once.
    pub state: Vec<StateVar<'a>>,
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
    pub binding: &'a ast::Binding,
    /// The trait that declares it, or `None` if it is the object's own.
    pub source: Option<&'a str>,
    /// The first values that replace its initializer, each with the trait
    /// that gives it, or `None` for the object itself. There are several if
    /// traits give one each, and then they must be the same.
    pub firsts: Vec<(&'a Expr, Option<&'a str>)>,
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
}

/// An object's or a trait's fragments.
struct Decl<'a> {
    name: &'a str,
    fragments: Vec<&'a ObjectDecl>,
    /// The traits it lists, without those that are errors.
    traits: Vec<&'a str>,
}

impl Decl<'_> {
    fn kind(&self, is_trait: bool) -> String {
        let noun = if is_trait { "trait" } else { "object" };
        format!("{noun} `{}`", self.name)
    }
}

/// A handler as traits compare them: its event, and the second object it is
/// for.
type HandlerKey = (String, Option<Vec<String>>);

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
    };
    let mut composed = [(&traits, true), (&objects, false)].map(|(decls, is_trait)| {
        decls
            .iter()
            .map(|decl| composer.compose(decl, is_trait, diagnostics))
            .collect::<Vec<_>>()
    });
    Composition {
        objects: std::mem::take(&mut composed[1]),
        traits: std::mem::take(&mut composed[0]),
        reach,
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

fn not_a_trait(listed: &Ident, names: &Names) -> Diagnostic {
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
}

impl<'a> Composer<'_, 'a> {
    fn compose(
        &self,
        decl: &Decl<'a>,
        is_trait: bool,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Composed<'a> {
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
        let state = self.state(decl, is_trait, &having, diagnostics);
        let mut fragments: Vec<Fragment> = decl
            .fragments
            .iter()
            .map(|&fragment| Fragment {
                decl: fragment.clone(),
                source: None,
            })
            .collect();
        let kept = self.kept(decl, is_trait, &having, diagnostics);
        // A trait's own members are checked where they are declared.
        if !is_trait {
            fragments.extend(kept);
            for fragment in &mut fragments {
                for handler in &mut fragment.decl.handlers {
                    name_self(handler, decl.name);
                }
            }
        }
        Composed {
            name: decl.name,
            span: decl.fragments[0].name.span,
            is_trait,
            fragments,
            state,
        }
    }

    /// Of `those` traits, the ones that no other of them has.
    fn left(&self, those: &[&'a str]) -> Vec<&'a str> {
        those
            .iter()
            .copied()
            .filter(|name| !those.iter().any(|other| self.reach[other].contains(name)))
            .collect()
    }

    /// Whether one of the traits in `having` has both `one` and `other`, or
    /// is one and has the other, so that their disagreement is reported
    /// there.
    fn together(&self, having: &[&str], one: &str, other: &str) -> bool {
        having.iter().any(|&name| {
            let has = |wanted: &str| name == wanted || self.reach[name].contains(wanted);
            has(one) && has(other)
        })
    }

    /// The fragments of the traits in `having`, with only the properties and
    /// handlers that nothing replaces.
    fn kept(
        &self,
        decl: &Decl<'a>,
        is_trait: bool,
        having: &[&'a str],
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<Fragment<'a>> {
        // For each member, the traits that have it, and where each first
        // does. The members are in the order they are first found.
        let mut properties: Vec<(&str, Vec<(&'a str, &'a Property)>)> = Vec::new();
        let mut handlers: Vec<(HandlerKey, Vec<(&'a str, Span)>)> = Vec::new();
        // What each of those handlers is for as written, with `self` as it
        // is in a trait.
        let mut written: BTreeSet<(HandlerKey, &str, HandlerKey)> = BTreeSet::new();
        for &name in having {
            for fragment in &self.traits[name].fragments {
                for property in &fragment.properties {
                    let key = property.name.name.as_str();
                    add(&mut properties, key, name, property);
                }
                for handler in &fragment.handlers {
                    let key = handler_key(handler, decl.name, is_trait);
                    let span = handler.on.to(handler.event.span);
                    written.insert((key.clone(), name, handler_key(handler, decl.name, true)));
                    add(&mut handlers, key, name, span);
                }
            }
        }
        let own_properties: BTreeSet<&str> = decl
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.properties)
            .map(|property| property.name.name.as_str())
            .collect();
        let own_handlers: BTreeSet<HandlerKey> = decl
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.handlers)
            .map(|handler| handler_key(handler, decl.name, is_trait))
            .collect();

        let mut kept_properties: HashMap<&str, &str> = HashMap::new();
        for (key, givers) in &properties {
            if own_properties.contains(key) {
                continue;
            }
            let names: Vec<&str> = givers.iter().map(|(name, _)| *name).collect();
            let left = self.left(&names);
            kept_properties.insert(key, left[0]);
            let given = |name: &str| givers.iter().find(|(n, _)| *n == name).expect("a giver").1;
            let first = given(left[0]);
            let other = left[1..].iter().find(|name| {
                !same_property(first, given(name)) && !self.together(having, left[0], name)
            });
            if let Some(other) = other {
                diagnostics.push(disagree(
                    decl,
                    is_trait,
                    &format!("give `{key}` different values"),
                    &format!("a `{key}`"),
                    [(left[0], first.name.span), (other, given(other).name.span)],
                ));
            }
        }
        let mut kept_handlers: HashMap<&HandlerKey, &str> = HashMap::new();
        for (key, givers) in &handlers {
            if own_handlers.contains(key) {
                continue;
            }
            let names: Vec<&str> = givers.iter().map(|(name, _)| *name).collect();
            let left = self.left(&names);
            kept_handlers.insert(key, left[0]);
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
            let other = left[1..].iter().find(|name| {
                !(same_in_traits(left[0], name) && self.together(having, left[0], name))
            });
            if let Some(other) = other {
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
                    [(left[0], span(left[0])), (other, span(other))],
                ));
            }
        }

        let mut kept = Vec::new();
        for &name in having {
            for &fragment in &self.traits[name].fragments {
                let mut left = fragment.clone();
                left.properties.retain(|property| {
                    kept_properties.get(property.name.name.as_str()) == Some(&name)
                });
                left.handlers.retain(|handler| {
                    kept_handlers.get(&handler_key(handler, decl.name, is_trait)) == Some(&name)
                });
                if !(left.properties.is_empty() && left.handlers.is_empty()) {
                    kept.push(Fragment {
                        decl: left,
                        source: Some(name),
                    });
                }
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
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<StateVar<'a>> {
        // `ego` cannot have any, which is reported.
        if decl.name == "ego" && !is_trait {
            return Vec::new();
        }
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
                        binding,
                        source,
                        firsts: Vec::new(),
                        clashes: false,
                    });
                    continue;
                };
                state[first].clashes = true;
                let first = &state[first];
                match (first.source, source) {
                    (None, None) => diagnostics.push(
                        Diagnostic::error(format!("`{name}` is declared more than once"))
                            .with_span(binding.name.span)
                            .with_note_at(first.binding.name.span, "first declared here"),
                    ),
                    // Reported for the trait.
                    (Some(one), Some(other)) if self.together(having, one, other) => {}
                    (None, Some(other)) => diagnostics.push(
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
                    (one, Some(other)) => diagnostics.push(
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
                    // It may come from a trait that was not found.
                    None if decl.traits.len()
                        < decl.fragments.iter().map(|f| f.traits.len()).sum() =>
                    {
                        continue;
                    }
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
                        var.firsts.push((&first.value, None));
                        continue;
                    }
                }
            };
            diagnostics.push(error.with_span(first.name.span));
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
                let first = left.first();
                if left.contains(&giver)
                    && (first == Some(&giver)
                        || first.is_some_and(|first| !self.together(having, first, giver)))
                    && state[at].binding.mutable
                {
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

/// What a handler of `owner`, or of a trait it has, handles.
fn handler_key(handler: &Handler, owner: &str, is_trait: bool) -> HandlerKey {
    let args = handler.args.as_ref().map(|args| {
        args.values
            .iter()
            .map(|value| match value {
                Expr::Name(name) if name.name == "self" && !is_trait => owner.to_string(),
                Expr::Name(name) => name.name.clone(),
                // Not an object, which is reported.
                _ => String::new(),
            })
            .collect()
    });
    (handler.event.name.clone(), args)
}

fn same_property(one: &Property, other: &Property) -> bool {
    one.more.len() == other.more.len()
        && same_value(&one.value, &other.value)
        && one
            .more
            .iter()
            .zip(&other.more)
            .all(|(one, other)| same_value(one, other))
}

/// Whether two property values are the same: names, integers or strings.
fn same_value(one: &Expr, other: &Expr) -> bool {
    match (one, other) {
        (Expr::Name(one), Expr::Name(other)) => one.name == other.name,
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
    }
}

/// Replaces `self` by the name of the object it is, in all of `handler`.
fn name_self(handler: &mut Handler, object: &str) {
    for value in handler.args.iter_mut().flat_map(|args| &mut args.values) {
        name_self_in(value, object);
    }
    name_self_in_stmts(&mut handler.body, object);
}

fn name_ident(ident: &mut Ident, object: &str) {
    if ident.name == "self" {
        ident.name = object.to_string();
    }
}

fn name_self_in_stmts(stmts: &mut [Stmt], object: &str) {
    for stmt in stmts {
        match stmt {
            Stmt::Call(call) => {
                for arg in &mut call.args {
                    name_self_in(arg, object);
                }
            }
            Stmt::Method(call) => {
                name_ident(&mut call.receiver, object);
                for arg in &mut call.args {
                    name_self_in(arg, object);
                }
            }
            Stmt::Assign(assign) => {
                if let Some(target) = &mut assign.object {
                    name_ident(target, object);
                }
                name_self_in(&mut assign.value, object);
            }
            Stmt::SetProperty(property) => name_self_in(&mut property.value, object),
            Stmt::If(chain) => {
                for branch in &mut chain.branches {
                    name_self_in(&mut branch.condition, object);
                    name_self_in_stmts(&mut branch.body, object);
                }
                if let Some(otherwise) = &mut chain.otherwise {
                    name_self_in_stmts(otherwise, object);
                }
            }
            Stmt::Binding(binding) => name_self_in(&mut binding.value, object),
            Stmt::Block(block) => name_self_in_stmts(&mut block.body, object),
            Stmt::With(with) => {
                name_ident(&mut with.receiver, object);
                name_self_in_stmts(&mut with.body, object);
            }
        }
    }
}

fn name_self_in(expr: &mut Expr, object: &str) {
    match expr {
        Expr::Str { .. } | Expr::Int { .. } | Expr::Bool { .. } | Expr::Var(_) => {}
        Expr::Name(name) => name_ident(name, object),
        Expr::ObjectVar { object: of, .. } => name_ident(of, object),
        Expr::Not { operand, .. } => name_self_in(operand, object),
        Expr::Binary { lhs, rhs, .. } => {
            name_self_in(lhs, object);
            name_self_in(rhs, object);
        }
        Expr::Group { inner, .. } => name_self_in(inner, object),
        Expr::Method(call) => {
            name_ident(&mut call.receiver, object);
            for arg in &mut call.args {
                name_self_in(arg, object);
            }
        }
    }
}
