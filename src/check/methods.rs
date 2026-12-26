//! The methods of objects and traits, as defined in `docs/DESIGN.md`: which
//! one each call runs, and the copy of its statements that the call becomes.
//!
//! Every method is checked once by itself, where the errors that do not
//! depend on what calls it are reported, even if nothing does. A call checks
//! its statements again as part of the handler that calls it, which is what
//! the game runs, and only reports what is wrong there.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};

use crate::ast::{self, Ident, MethodCall, SuppliedCall};
use crate::diagnostic::{Diagnostic, called};
use crate::game::{Stmt, Unattached};
use crate::source::Span;

use super::scope::Scope;
use super::traits::{Composed, Composition, Reach, kind_of};
use super::{Class, Kind, World, block, given, no_object, trait_names, unknown_method};

/// [`World::event`] in a method checked by itself.
pub const METHOD: &str = "method";

/// The names of the built-in methods, which no other can have.
pub const BUILT_IN: &[&str] = &[
    "has",
    "has_control",
    "has_loop",
    "is_facing",
    "is_in",
    "is_nowhere",
    "move_to",
    "play",
    "release_loop",
    "remove",
    "set_view",
    "show",
    "stop",
    "walk",
    "walk_blocked",
    "walk_to",
];

/// How deeply blocks can be nested once the methods they call are copied to
/// them, as the parser allows blocks that are written so.
const MAX_NESTING: usize = 64;

/// The most calls that one handler can run, counting those in the methods it
/// calls. Each copies code, so that a few methods which call each other
/// several times could otherwise need more than any game can hold.
const MAX_CALLS: usize = 4096;

/// The most methods to show between a method and its call to itself.
const MAX_SHOWN: usize = 8;

/// A method that an object or a trait has.
pub struct Method<'a> {
    /// The trait it comes from, or `None` if it is its own.
    pub source: Option<&'a str>,
    /// In an object, with `self` replaced.
    pub decl: ast::Method,
}

/// Of `those` traits, the ones that no other of them has.
pub fn left<'a>(reach: &Reach<'a>, those: &[&'a str]) -> Vec<&'a str> {
    those
        .iter()
        .copied()
        .filter(|name| !those.iter().any(|other| reach[other].contains(name)))
        .collect()
}

/// A method of an object: its index in [`Composition::objects`], and in
/// [`Composed::methods`].
type Node = (usize, usize);

impl<'a> Composition<'a> {
    /// The object, or trait, called `name`.
    fn find(&self, name: &str) -> Option<&Composed<'a>> {
        self.objects
            .iter()
            .chain(&self.traits)
            .find(|composed| composed.name == name)
    }

    /// The method that `NAME.name()` calls: its own, or the one its traits
    /// give it.
    fn method(&self, composed: &Composed, name: &str) -> Option<usize> {
        let mut methods = composed.methods.iter();
        let own = methods.position(|m| m.source.is_none() && m.decl.name.name == name);
        own.or_else(|| self.given(composed, name, |_| true))
    }

    /// The method that `supplier::name()` calls on it: the trait's own, or
    /// the one that trait's traits give it.
    fn supplied(&self, composed: &Composed, supplier: &str, name: &str) -> Option<usize> {
        let of = self.reach.get(supplier)?;
        let mut methods = composed.methods.iter();
        let own = methods.position(|m| m.source == Some(supplier) && m.decl.name.name == name);
        own.or_else(|| self.given(composed, name, |source| of.contains(source)))
    }

    /// The method called `name` of the traits that `among` is true of. If
    /// they disagree, which is reported, it is the first.
    fn given(
        &self,
        composed: &Composed,
        name: &str,
        among: impl Fn(&str) -> bool,
    ) -> Option<usize> {
        let named = |m: &Method| m.decl.name.name == name;
        let sources: Vec<&str> = composed
            .methods
            .iter()
            .filter(|m| named(m))
            .filter_map(|m| m.source)
            .filter(|source| among(source))
            .collect();
        let source = *left(&self.reach, &sources).first()?;
        let mut methods = composed.methods.iter();
        methods.position(|m| m.source == Some(source) && named(m))
    }

    /// The methods of an object that something can call: those it has once
    /// its own replace its traits', and those that its code names a trait
    /// for.
    fn callable(&self, object: usize) -> BTreeSet<usize> {
        let composed = &self.objects[object];
        let mut calls = Vec::new();
        for fragment in &composed.fragments {
            for handler in &fragment.decl.handlers {
                collect(&handler.body, &mut calls);
            }
        }
        let mut found: BTreeSet<usize> = composed
            .methods
            .iter()
            .filter_map(|m| self.method(composed, &m.decl.name.name))
            .collect();
        let mut waiting: Vec<usize> = found.iter().copied().collect();
        loop {
            for call in calls.drain(..) {
                if let Some((_, method)) = self.callee(object, call).filter(|c| c.0 == object)
                    && found.insert(method)
                {
                    waiting.push(method);
                }
            }
            let Some(method) = waiting.pop() else {
                return found;
            };
            collect(&composed.methods[method].decl.body, &mut calls);
        }
    }

    /// The method that `call`, in the code of `object`, runs, if there is
    /// one.
    fn callee(&self, object: usize, call: Called) -> Option<Node> {
        match call {
            Called::On(call) => {
                let mut objects = self.objects.iter();
                let on = objects.position(|o| o.name == call.receiver.name)?;
                Some((on, self.method(&self.objects[on], &call.method.name)?))
            }
            Called::Supplied(call) => {
                let (supplier, name) = (&call.supplier.name, &call.method.name);
                let method = self.supplied(&self.objects[object], supplier, name)?;
                Some((object, method))
            }
        }
    }

    /// Reports each method that calls itself, directly or through others.
    fn circles(&self, diagnostics: &mut Vec<Diagnostic>) {
        // Whether each method found is still being followed.
        let mut active: HashMap<Node, bool> = HashMap::new();
        for object in 0..self.objects.len() {
            for method in self.callable(object) {
                let first = (object, method);
                if active.contains_key(&first) {
                    continue;
                }
                active.insert(first, true);
                // The methods being followed, each with the call that led to
                // it, and its own calls, last first.
                let mut path = vec![(first, None, self.calls(first))];
                while let Some((node, _, calls)) = path.last_mut() {
                    let node = *node;
                    let Some((callee, at)) = calls.pop() else {
                        active.insert(node, false);
                        path.pop();
                        continue;
                    };
                    match active.get(&callee) {
                        Some(false) => {}
                        None => {
                            active.insert(callee, true);
                            path.push((callee, Some(at), self.calls(callee)));
                        }
                        Some(true) => {
                            let start = path.iter().position(|(node, ..)| *node == callee);
                            let start = start.expect("a method being followed");
                            let through = path[start + 1..]
                                .iter()
                                .map(|&(node, at, _)| (node, at.expect("a call")));
                            diagnostics.push(self.calls_itself(callee, node, at, through));
                        }
                    }
                }
            }
        }
    }

    /// The methods that a method calls, and the calls, last first.
    fn calls(&self, (object, method): Node) -> Vec<(Node, Span)> {
        let mut calls = Vec::new();
        collect(&self.objects[object].methods[method].decl.body, &mut calls);
        calls
            .into_iter()
            .rev()
            .filter_map(|call| Some((self.callee(object, call)?, call.span())))
            .collect()
    }

    /// The error for `callee`, which is called at `at` in `caller`, which it
    /// calls `through` others.
    fn calls_itself(
        &self,
        callee: Node,
        caller: Node,
        at: Span,
        mut through: impl Iterator<Item = (Node, Span)>,
    ) -> Diagnostic {
        let name = |(object, method): Node| {
            let composed = &self.objects[object];
            let method = &composed.methods[method];
            let name = &method.decl.name.name;
            match method.source {
                Some(source) => format!("`{source}::{name}` of object `{}`", composed.name),
                None => format!("`{name}` of object `{}`", composed.name),
            }
        };
        let error =
            Diagnostic::error(format!("method {} calls itself", name(callee))).with_span(at);
        let shown = through.by_ref().take(MAX_SHOWN);
        let error = shown.fold(error, |error, (node, at)| {
            error.with_note_at(at, format!("it calls {} here", name(node)))
        });
        let error = match through.count() {
            0 => error,
            more => error.with_note(format!("and so on, through {more} more")),
        };
        let composed = &self.objects[caller.0];
        let error = match composed.methods[caller.1].source {
            Some(source) => given(error, composed, source),
            None => error,
        };
        error.with_note(
            "a method's code is copied to each place that calls it, so it cannot call itself",
        )
    }
}

/// A call to a method that is not built in, or that may not be.
#[derive(Clone, Copy)]
enum Called<'s> {
    On(&'s MethodCall),
    Supplied(&'s SuppliedCall),
}

impl Called<'_> {
    fn span(self) -> Span {
        match self {
            Called::On(call) => call.span,
            Called::Supplied(call) => call.span,
        }
    }
}

/// Adds the calls in `stmts` to `found`, in order.
fn collect<'s>(stmts: &'s [ast::Stmt], found: &mut Vec<Called<'s>>) {
    for stmt in stmts {
        match stmt {
            ast::Stmt::Method(call) => found.push(Called::On(call)),
            ast::Stmt::Supplied(call) => found.push(Called::Supplied(call)),
            ast::Stmt::If(chain) => {
                for branch in &chain.branches {
                    collect(&branch.body, found);
                }
                collect(chain.otherwise.as_deref().unwrap_or_default(), found);
            }
            ast::Stmt::Block(block) => collect(&block.body, found),
            ast::Stmt::With(with) => collect(&with.body, found),
            ast::Stmt::Call(_)
            | ast::Stmt::Assign(_)
            | ast::Stmt::SetProperty(_)
            | ast::Stmt::Binding(_) => {}
        }
    }
}

/// Checks every method by itself: each trait's own, and each object's that
/// something can call. `world` is what any code can use. Returns their
/// statements, so that their values can be checked too.
pub fn check<'a>(
    composition: &'a Composition<'a>,
    scope: &mut Scope<'a>,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Unattached> {
    let before = diagnostics.len();
    composition.circles(diagnostics);
    scope.circular = diagnostics.len() > before;
    let mut unattached = Vec::new();
    // Errors in a trait are not reported again for each object.
    let mut in_traits: Vec<Span> = Vec::new();
    let mut reported: Vec<Span> = Vec::new();
    let objects = composition.objects.iter().enumerate();
    let objects = objects.map(|(index, object)| (object, composition.callable(index)));
    let traits = composition.traits.iter().map(|decl| {
        let own = decl.methods.iter().take_while(|m| m.source.is_none());
        (decl, (0..own.count()).collect())
    });
    for (composed, methods) in traits.chain(objects) {
        if methods.is_empty() || composed.name == "ego" {
            continue;
        }
        // What only a method uses is used by what calls it.
        let assigned = vec![Cell::new(false); world.assigned.len()];
        let ego_views = RefCell::new(Vec::new());
        let named = composed
            .is_trait
            .then(|| trait_names(world.names, world.views, composed));
        let (names, views) = match &named {
            Some((names, views)) => (names, views),
            None => (world.names, world.views),
        };
        let world = World {
            names,
            views,
            assigned: &assigned,
            ego_views: &ego_views,
            ego_drawn: composed.is_trait || world.ego_drawn,
            event: METHOD,
            in_method: true,
            expanding: false,
            ..*world
        };
        if composed.is_trait {
            scope.set_trait(Some((composed, Class::Any)));
        } else {
            scope.set_unattached(true);
        }
        for index in methods {
            let method = &composed.methods[index];
            scope.enter_object(composed.name);
            scope.set_source(method.source);
            let before = diagnostics.len();
            let (body, _) = block(&method.decl.body, scope, &world, diagnostics);
            unattached.push(Unattached {
                body,
                locals: scope.locals(),
            });
            let mut found = diagnostics.split_off(before);
            if let Some(source) = method.source {
                found.retain(|found| {
                    !found.is_error() || !in_traits.iter().any(|&at| Some(at) == found.span)
                });
                found = found
                    .into_iter()
                    .map(|found| given(found, composed, source))
                    .collect();
            }
            let spans = found.iter().filter(|found| found.is_error());
            let spans = spans.filter_map(|found| found.span);
            if composed.is_trait {
                in_traits.extend(spans);
            } else {
                reported.extend(spans);
            }
            diagnostics.extend(found);
        }
        scope.set_trait(None);
    }
    reported.extend(in_traits);
    scope.method_errors = reported;
    unattached
}

/// Checks `OBJECT.METHOD();`, where the method is not a built-in one.
pub fn call<'a>(
    call: &MethodCall,
    scope: &mut Scope<'a>,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    let composition = scope.composition;
    let (receiver, name) = (&call.receiver, call.method.name.as_str());
    let nothing = Some(Stmt::Call {
        body: Vec::new(),
        span: call.span,
    });
    let composed = match scope.objects().names.get(receiver.name.as_str()) {
        Some(&(Kind::Object, _)) if receiver.name == "ego" => None,
        // What a trait's property stands for is checked for each object.
        Some(&(Kind::Object, _))
            if receiver.name != "self"
                && matches!(
                    scope.objects().classes.get(receiver.name.as_str()),
                    Some(Class::Any)
                ) =>
        {
            // No method takes any, whichever it is.
            return no_args(name, &call.args, call.span, diagnostics)
                .then_some(nothing)
                .flatten();
        }
        Some(&(Kind::Object, _)) => composition.find(scope.owner(receiver)),
        Some(&(kind, declared)) if exists(composition, name) => {
            let error = Diagnostic::error("a method can only be called on an object")
                .with_span(receiver.span)
                .with_label(format!(
                    "`{}` is {} {}",
                    receiver.name,
                    kind.article(),
                    kind.noun()
                ))
                .with_note_at(declared, "declared here");
            diagnostics.push(if kind == Kind::Trait {
                error.with_note(format!(
                    "in an object that has the trait, `{}::{name}();` calls the one it supplies",
                    receiver.name
                ))
            } else {
                error
            });
            return None;
        }
        None if exists(composition, name) => {
            diagnostics.push(no_object(receiver));
            return None;
        }
        _ => None,
    };
    let Some(composed) = composed else {
        diagnostics.push(unknown_method(call));
        return None;
    };
    let Some(method) = composition.method(composed, name) else {
        // A trait it lists that is not found, which is reported, may have
        // it.
        if !composed.incomplete {
            diagnostics.push(if exists(composition, name) {
                Diagnostic::error(format!(
                    "{} has no method `{name}`",
                    kind_of(composed.name, composed.is_trait)
                ))
                .with_span(call.method.span)
                .with_note_at(
                    composed.span,
                    format!("`{}` is declared here", composed.name),
                )
            } else {
                unknown_method(call)
            });
        }
        return None;
    };
    if !no_args(name, &call.args, call.span, diagnostics) {
        return None;
    }
    if !world.expanding {
        return nothing;
    }
    copy(composed, method, call.span, scope, world, diagnostics)
}

/// Checks `TRAIT::METHOD();`.
pub fn supplied<'a>(
    call: &SuppliedCall,
    scope: &mut Scope<'a>,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    const WHERE: &str = "`TRAIT::METHOD();` calls the method that a trait supplies, in the \
                         methods and handlers of an object or a trait that has it";
    let composition = scope.composition;
    let (supplier, name) = (&call.supplier, call.method.name.as_str());
    let Some(of) = composition.reach.get(supplier.name.as_str()) else {
        // One with the name of an object is reported where it is declared.
        diagnostics.push(super::traits::not_a_trait(supplier, world.names));
        return None;
    };
    let Some((object, source)) = scope.current() else {
        diagnostics.push(
            Diagnostic::error(format!("`{}::{name}` cannot be called here", supplier.name))
                .with_span(call.span)
                .with_note(WHERE)
                .with_note(format!(
                    "elsewhere, `OBJECT.{name}();` calls the method of an object"
                )),
        );
        return None;
    };
    let composed = composition.find(object).expect("what is being checked");
    let has = match source {
        Some(source) => composition.reach[source].contains(supplier.name.as_str()),
        None => composed.traits.contains(&supplier.name.as_str()),
    };
    if !has {
        let who = source.unwrap_or(composed.name);
        let error = Diagnostic::error(format!(
            "{} does not have trait `{}`",
            kind_of(who, source.is_some() || composed.is_trait),
            supplier.name
        ))
        .with_span(supplier.span);
        diagnostics.push(if who == supplier.name {
            error.with_note(format!(
                "in the trait itself, `self.{name}();` calls the method the object has"
            ))
        } else {
            error.with_note(WHERE)
        });
        return None;
    }
    let Some(method) = composition.supplied(composed, &supplier.name, name) else {
        let declared = composition.find(&supplier.name).expect("a trait");
        let mut all =
            std::iter::once(declared).chain(of.iter().filter_map(|t| composition.find(t)));
        if !all.any(|one| one.incomplete) {
            diagnostics.push(
                Diagnostic::error(format!("trait `{}` has no method `{name}`", supplier.name))
                    .with_span(call.method.span)
                    .with_note_at(
                        declared.span,
                        format!("`{}` is declared here", supplier.name),
                    ),
            );
        }
        return None;
    };
    if !no_args(name, &call.args, call.span, diagnostics) {
        return None;
    }
    if !world.expanding {
        return Some(Stmt::Call {
            body: Vec::new(),
            span: call.span,
        });
    }
    copy(composed, method, call.span, scope, world, diagnostics)
}

/// Whether anything has a method called `name`.
pub fn exists(composition: &Composition, name: &str) -> bool {
    let mut all = composition.objects.iter().chain(&composition.traits);
    all.any(|composed| composed.methods.iter().any(|m| m.decl.name.name == name))
}

/// Reports a method used as a value.
pub fn no_value(call: &MethodCall) -> Diagnostic {
    let (receiver, name) = (&call.receiver.name, &call.method.name);
    Diagnostic::error(format!(
        "`{name}` returns nothing, so it cannot be used as a value"
    ))
    .with_span(call.method.span)
    .with_note(format!("it is a statement, `{receiver}.{name}();`"))
}

fn no_args(name: &str, args: &[ast::Expr], span: Span, diagnostics: &mut Vec<Diagnostic>) -> bool {
    if !args.is_empty() {
        diagnostics.push(
            Diagnostic::error(format!("`{name}` takes no arguments"))
                .with_span(span)
                .with_note("only built-in methods have parameters so far"),
        );
    }
    args.is_empty()
}

/// Checks a method's statements where `span` calls it.
fn copy<'a>(
    composed: &'a Composed<'a>,
    index: usize,
    span: Span,
    scope: &mut Scope<'a>,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    let id = (composed.name, index);
    // One that calls itself has been reported.
    if scope.calling.contains(&id) {
        return None;
    }
    if too_deep(span, scope, diagnostics) {
        return None;
    }
    scope.calls += 1;
    if scope.calls > MAX_CALLS {
        // Once for each handler.
        if scope.calls == MAX_CALLS + 1 {
            diagnostics.push(
                Diagnostic::error("too many method calls in one handler")
                    .with_span(span)
                    .with_note(format!(
                        "a method's code is copied to each place that calls it; a handler can \
                         run at most {MAX_CALLS} calls, with those in the methods it calls"
                    )),
            );
        }
        return None;
    }
    let method = &composed.methods[index];
    let caller = scope.enter_method(composed.name, method.source);
    scope.calling.push(id);
    let before = diagnostics.len();
    let world = World {
        in_method: true,
        ..*world
    };
    let (body, ok) = block(&method.decl.body, scope, &world, diagnostics);
    scope.calling.pop();
    scope.leave_method(caller);
    let mut found = diagnostics.split_off(before);
    found.retain(|found| {
        found.is_error() && !scope.method_errors.iter().any(|&at| Some(at) == found.span)
    });
    let found = found.into_iter();
    diagnostics.extend(found.map(|found| called(found, span)));
    ok.then_some(Stmt::Call { body, span })
}

/// Whether a method's body, or a block in it, at `span` would be nested too
/// deeply where the method is called, which is reported. The parser has
/// checked blocks where they are written.
fn too_deep(span: Span, scope: &Scope, diagnostics: &mut Vec<Diagnostic>) -> bool {
    let deep = scope.nesting() >= MAX_NESTING;
    // Methods may call each other so because of one that calls itself.
    if deep && !scope.circular {
        diagnostics.push(
            Diagnostic::error("blocks are nested too deeply once methods are called")
                .with_span(span)
                .with_note(format!(
                    "a method's code is copied to each place that calls it, where blocks can be \
                     nested at most {MAX_NESTING} deep"
                )),
        );
    }
    deep
}

/// The same for a block that starts at `span`, if it is in a method that is
/// being copied.
pub fn block_too_deep(span: Span, scope: &Scope, diagnostics: &mut Vec<Diagnostic>) -> bool {
    !scope.calling.is_empty() && too_deep(span, scope, diagnostics)
}

/// A note for a call without a receiver, `name();`, if what is being checked
/// has a method of that name.
pub fn needs_self(name: &Ident, scope: &Scope) -> Option<String> {
    let (object, _) = scope.current()?;
    let composed = scope.composition.find(object)?;
    scope.composition.method(composed, &name.name)?;
    let name = &name.name;
    Some(format!("`self.{name}();` calls the method"))
}
