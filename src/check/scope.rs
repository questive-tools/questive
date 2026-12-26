//! Bindings: their scopes, mutability and initializers, and the types of the
//! expressions that use them.
//!
//! A binding is visible from the end of its declaration to the end of its
//! scope: the game for a global binding, its area for an area binding, its
//! room for a room binding, and the enclosing block for a local binding,
//! declared in a handler or a block. Source positions decide visibility,
//! so a binding is not visible in a handler, room or area written before
//! it, or in its own initializer.
//!
//! A binding may shadow one of the same name in an enclosing scope: an
//! area binding a global or a binding of an enclosing area, a room binding
//! any of those, and a local any binding outside its block. A name is
//! looked up in the innermost block first, then outwards, then in the room,
//! the areas from the innermost outwards, and the game. Declaring a name
//! twice in the same scope is an error.
//!
//! An object's own bindings last for the whole game, as global ones do. Its
//! handlers see them from their declarations onwards, shadowing global
//! bindings. Everything else names the object, as in `lantern.$lit`, and
//! can do so before the object is declared, except in the initializers of
//! global bindings and of objects', which are worked out in source order.

use std::cell::Cell;
use std::collections::HashMap;

use crate::ast::{self, AreaDecl, BinaryOp, Ident, Item, Program, PropertyType, RoomDecl};
use crate::diagnostic::Diagnostic;
use crate::game::{self, Binding, Expr, Local, Type, Var};
use crate::source::Span;

use super::traits::{Composed, Composition, Reach, StateVar};
use super::{Kind, Objects};

/// Explains a first value that cannot be worked out.
const NEED_EACH_OTHER: &str = "its first value needs this one, so neither can be worked out";

/// A declared binding, as the checker sees it.
struct Decl {
    /// The name, including its `$`.
    span: Span,
    /// The `var` or `let` keyword.
    keyword: Span,
    mutable: bool,
    /// The type, or `None` if the initializer has an error, which has been
    /// reported. Uses of the binding are then not type checked, to avoid
    /// cascading errors.
    ty: Option<Type>,
    /// Where the binding becomes visible: the end of its declaration.
    visible_from: usize,
    /// Whether anything refers to it.
    used: Cell<bool>,
}

impl Decl {
    /// A binding whose initializer has not been checked yet.
    fn new(binding: &ast::Binding) -> Self {
        Decl {
            span: binding.name.span,
            keyword: binding.keyword,
            mutable: binding.mutable,
            ty: None,
            visible_from: binding.value.span().end,
            used: Cell::new(false),
        }
    }
}

/// The bindings of one scope. The list keeps declaration order, which gives
/// the bindings' indexes; the maps find them by name in constant time.
#[derive(Default)]
struct Bindings<'a> {
    /// The bindings checked so far, in declaration order.
    list: Vec<Decl>,
    /// Indexes into `list` by name. A name declared more than once keeps
    /// its first declaration.
    index: HashMap<&'a str, usize>,
    /// Every binding of the scope, checked or not, by name: the first
    /// declaration's name. This explains uses before a declaration.
    declared: HashMap<&'a str, Span>,
}

impl<'a> Bindings<'a> {
    /// A scope that will declare `bindings`, in order.
    fn new(bindings: impl IntoIterator<Item = &'a ast::Binding>) -> Self {
        let mut declared = HashMap::new();
        for binding in bindings {
            declared
                .entry(binding.name.name.as_str())
                .or_insert(binding.name.span);
        }
        Bindings {
            declared,
            ..Bindings::default()
        }
    }

    /// The index of the binding named `name` that is visible at `at`.
    fn visible(&self, name: &str, at: usize) -> Option<usize> {
        self.index
            .get(name)
            .copied()
            .filter(|&index| self.list[index].visible_from <= at)
    }

    /// Declares `binding`, whose initializer has not been checked yet.
    /// Returns the first declaration's name if the name is declared again.
    fn declare(&mut self, binding: &'a ast::Binding) -> Option<Span> {
        let first = self
            .index
            .get(binding.name.name.as_str())
            .map(|&i| self.list[i].span);
        self.index
            .entry(&binding.name.name)
            .or_insert(self.list.len());
        self.list.push(Decl::new(binding));
        first
    }

    /// Sets the type of the binding declared last.
    fn set_last_type(&mut self, ty: Option<Type>) {
        self.list.last_mut().expect("a declared binding").ty = ty;
    }
}

/// The bindings of an object or a trait, by name.
#[derive(Default)]
struct State<'a> {
    is_trait: bool,
    vars: HashMap<&'a str, StateDecl<'a>>,
}

struct StateDecl<'a> {
    /// The trait that declares it, or `None` if it is the object's own.
    source: Option<&'a str>,
    /// Whether it has the same name as another, which is reported.
    clashes: bool,
    /// The name, including its `$`.
    span: Span,
    /// The end of its declaration.
    visible_from: usize,
    /// Its index into the list of [`Scope::globals`], once its first value
    /// has been checked.
    index: Option<usize>,
}

/// A global binding, or one of an object or a trait, to be checked.
struct Unit<'a> {
    /// The object's or trait's name, and the binding.
    state: Option<(&'a Composed<'a>, &'a StateVar<'a>)>,
    binding: &'a ast::Binding,
}

/// A block of a handler, or the handler's own body, being checked.
#[derive(Default)]
struct Frame<'a> {
    /// The block's local bindings declared so far, by name: indexes into
    /// [`Scope::locals`].
    names: HashMap<&'a str, usize>,
    /// Every binding declared directly in the block, checked or not, by
    /// name: the first declaration's name. This explains uses before a
    /// declaration.
    declared: HashMap<&'a str, Span>,
}

/// Where a method is called, to go back to after it.
pub struct Caller<'a> {
    object: Option<&'a str>,
    source: Option<&'a str>,
    chain: Vec<usize>,
    room: Bindings<'a>,
    room_name: Option<&'a str>,
    frames: Vec<Frame<'a>>,
    ended: HashMap<&'a str, Span>,
}

/// The bindings declared so far: the game's and the areas', and those of
/// the room being checked, if any, and of the blocks being checked in its
/// handler or in an area's handler.
pub struct Scope<'a> {
    /// The global bindings. The list also holds the objects' own, which are
    /// only found by name in `states`.
    globals: Bindings<'a>,
    /// The bindings of each object that has any, by its name.
    states: HashMap<&'a str, State<'a>>,
    /// Every object and trait, and their methods.
    pub composition: &'a Composition<'a>,
    /// Every trait each trait has.
    reach: &'a Reach<'a>,
    /// Whether any method calls itself, which is reported.
    pub circular: bool,
    /// Where the methods have errors by themselves.
    pub method_errors: Vec<Span>,
    /// The methods being checked where they are called, outermost first: the
    /// object of each, and its index in [`Composed::methods`].
    pub calling: Vec<(&'a str, usize)>,
    /// How many calls the handler being checked runs so far.
    pub calls: usize,
    /// How many blocks enclose the method being checked where it is called.
    outside: usize,
    /// The object or trait whose bindings or handlers are being checked.
    object: Option<&'a str>,
    /// The trait they come from, if it is another.
    source: Option<&'a str>,
    /// Whether first values are being checked, which can only use what is
    /// declared before them.
    initializing: bool,
    /// Whether a trait is being checked by itself, so that what it uses is
    /// not used by the game.
    unattached: bool,
    /// The bindings of each area, by index into the game's areas.
    areas: Vec<Bindings<'a>>,
    /// The name of each area.
    area_names: Vec<&'a str>,
    /// The areas enclosing the room or area handler being checked,
    /// outermost first. While an area's bindings and handlers are checked,
    /// it is the last.
    chain: Vec<usize>,
    /// For each area binding name, the areas declaring it, and where, for
    /// notes about a binding used outside its area.
    area_vars: HashMap<&'a str, Vec<(usize, Span)>>,
    /// The bindings of the room being checked.
    room: Bindings<'a>,
    /// The name of the room being checked.
    room_name: Option<&'a str>,
    /// For each room binding name, the first two rooms declaring it, and
    /// where, for notes about a binding used outside its room. Two are
    /// enough to find one that is not the current room.
    rooms: HashMap<&'a str, [Option<(&'a str, Span)>; 2]>,
    /// The local bindings of the room or area being checked, in
    /// declaration order, and their names.
    locals: Vec<Decl>,
    local_names: Vec<&'a str>,
    /// The blocks being checked, outermost first.
    frames: Vec<Frame<'a>>,
    /// The local bindings of blocks that have ended, by name: the last one
    /// declared. This explains uses after a block.
    ended: HashMap<&'a str, Span>,
    /// The declarations method calls refer to, once known.
    objects: Objects<'a>,
    /// Whether `ego` declares a view, which [`Objects::ego_drawn`] says too,
    /// except while a trait is checked by itself.
    ego_drawn: bool,
    /// What `self` adds to them.
    symbols: Vec<&'a str>,
}

impl<'a> Scope<'a> {
    /// A scope for checking `program`, whose areas and rooms, in the order
    /// of their first declarations, are `areas` and `rooms`, each given by
    /// its fragments in declaration order. No bindings are declared yet.
    pub fn new(
        program: &'a Program,
        composition: &'a Composition<'a>,
        areas: &[&[&'a AreaDecl]],
        rooms: &[&[&'a RoomDecl]],
    ) -> Self {
        let globals = bindings(&program.items);
        let area_bindings = |fragments: &[&'a AreaDecl]| {
            fragments
                .iter()
                .flat_map(|fragment| bindings(&fragment.items))
                .collect::<Vec<_>>()
        };
        let mut area_vars: HashMap<&str, Vec<(usize, Span)>> = HashMap::new();
        for (index, &area) in areas.iter().enumerate() {
            for binding in area_bindings(area) {
                area_vars
                    .entry(&binding.name.name)
                    .or_default()
                    .push((index, binding.name.span));
            }
        }
        let states = composition
            .objects
            .iter()
            .chain(&composition.traits)
            .map(|composed| {
                let vars = composed.state.iter().map(|var| {
                    let name = &var.binding.name;
                    let decl = StateDecl {
                        source: var.source,
                        clashes: var.clashes,
                        span: name.span,
                        visible_from: var.binding.value.span().end,
                        index: None,
                    };
                    (name.name.as_str(), decl)
                });
                let state = State {
                    is_trait: composed.is_trait,
                    vars: vars.collect(),
                };
                (composed.name, state)
            })
            .collect();
        let room_decls = rooms;
        let mut rooms: HashMap<&str, [Option<(&str, Span)>; 2]> = HashMap::new();
        for room in room_decls.iter().flat_map(|fragments| fragments.iter()) {
            for binding in &room.bindings {
                let found = rooms.entry(&binding.name.name).or_default();
                let place = Some((room.name.name.as_str(), binding.name.span));
                match found {
                    [None, _] => found[0] = place,
                    [Some((first, _)), None] if *first != room.name.name => found[1] = place,
                    _ => {}
                }
            }
        }
        Scope {
            globals: Bindings::new(globals),
            states,
            composition,
            reach: &composition.reach,
            circular: false,
            method_errors: Vec::new(),
            calling: Vec::new(),
            calls: 0,
            outside: 0,
            object: None,
            source: None,
            initializing: false,
            unattached: false,
            areas: areas
                .iter()
                .map(|&area| Bindings::new(area_bindings(area)))
                .collect(),
            area_names: areas
                .iter()
                .map(|area| area[0].name.name.as_str())
                .collect(),
            chain: Vec::new(),
            area_vars,
            room: Bindings::default(),
            room_name: None,
            rooms,
            locals: Vec::new(),
            local_names: Vec::new(),
            frames: Vec::new(),
            ended: HashMap::new(),
            objects: Objects::default(),
            ego_drawn: false,
            symbols: Vec::new(),
        }
    }

    /// Gives the declarations method calls refer to, which must be known
    /// before any expression is checked.
    pub(super) fn set_objects(&mut self, objects: Objects<'a>) {
        self.ego_drawn = objects.ego_drawn;
        self.objects = objects;
    }

    /// Says where the code checked next is, if it runs before a room has set
    /// up its objects (see [`Objects::unready`]).
    pub(super) fn set_unready(&mut self, place: Option<&'static str>) {
        self.objects.unready = place;
    }

    pub(super) fn objects(&self) -> &Objects<'a> {
        &self.objects
    }

    /// Checks the game's global bindings and those of every object and
    /// trait, and declares them. They are returned in the order they are
    /// initialized in, which is source order, unless the first value of one
    /// needs another that comes to it from a trait.
    pub fn globals(
        &mut self,
        program: &'a Program,
        composition: &'a Composition<'a>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<Binding> {
        let mut units: Vec<Unit> = bindings(&program.items)
            .map(|binding| Unit {
                state: None,
                binding,
            })
            .collect();
        let of = |composed: &'a Composed<'a>| {
            composed.state.iter().map(move |var| Unit {
                state: Some((composed, var)),
                binding: &var.binding,
            })
        };
        units.extend(composition.objects.iter().flat_map(of));
        units.sort_by_key(|unit| unit.binding.name.span.start);
        // A trait's own are only checked, so they come after everything the
        // game keeps.
        units.extend(composition.traits.iter().flat_map(of));
        let mut ids: HashMap<(Option<&str>, &str), usize> = HashMap::new();
        for (id, unit) in units.iter().enumerate() {
            let owner = unit.state.map(|(composed, _)| composed.name);
            ids.entry((owner, &unit.binding.name.name)).or_insert(id);
        }
        let mut started = vec![false; units.len()];
        let mut order = Vec::new();
        for id in 0..units.len() {
            self.order(id, &units, &ids, &mut started, &mut order);
        }
        self.initializing = true;
        let globals = order
            .into_iter()
            .filter_map(|id| {
                let unit = &units[id];
                match unit.state {
                    None => self.global(unit.binding, diagnostics),
                    Some((composed, var)) => self.state_binding(composed, var, diagnostics),
                }
            })
            .collect();
        self.initializing = false;
        globals
    }

    /// Adds unit `id` to `order`, after every unit its first value needs.
    fn order(
        &self,
        id: usize,
        units: &[Unit],
        ids: &HashMap<(Option<&str>, &str), usize>,
        started: &mut [bool],
        order: &mut Vec<usize>,
    ) {
        if std::mem::replace(&mut started[id], true) {
            return;
        }
        let unit = &units[id];
        let owner = unit.state.map(|(composed, _)| composed.name);
        let source = unit.state.and_then(|(_, var)| var.source);
        let firsts = unit.state.iter().flat_map(|(_, var)| &var.firsts);
        let values = firsts.map(|(value, source)| (value, *source));
        for (value, source) in std::iter::once((&unit.binding.value, source)).chain(values) {
            let mut names = Vec::new();
            names_in(value, &mut names);
            for (object, name) in names {
                let key = name.name.as_str();
                let at = name.span.start;
                let own = owner.filter(|_| object.is_none_or(|object| object.name == "self"));
                let needed = match (own, object) {
                    (Some(owner), _)
                        if self.states[owner]
                            .vars
                            .get(key)
                            .is_some_and(|decl| self.sees(source, decl, at)) =>
                    {
                        ids.get(&(Some(owner), key))
                    }
                    (_, None) => ids.get(&(None, key)),
                    (_, Some(object)) => ids.get(&(Some(object.name.as_str()), key)),
                };
                // One declared later cannot be used, unless it is seen as
                // coming from a trait.
                if let Some(&needed) = needed
                    && (own.is_some() || units[needed].binding.name.span.start < at)
                {
                    self.order(needed, units, ids, started, order);
                }
            }
        }
        order.push(id);
    }

    /// Whether code of an object at `at`, from the trait `source` or, if it
    /// is `None`, the object's own, sees one of the object's bindings by its
    /// plain name: its own from its declaration onwards, and those of the
    /// traits it has everywhere.
    fn sees(&self, source: Option<&str>, decl: &StateDecl, at: usize) -> bool {
        match (source, decl.source) {
            _ if decl.clashes => true,
            (source, declared) if source == declared => decl.visible_from <= at,
            (None, _) => true,
            (Some(_), None) => false,
            (Some(source), Some(declared)) => self.reach[source].contains(declared),
        }
    }

    /// Checks a game-global binding and declares it. Global bindings must be
    /// declared in source order.
    fn global(
        &mut self,
        binding: &'a ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Binding> {
        // Declared first, so that a use in its own initializer is explained.
        if let Some(first) = self.globals.declare(binding) {
            diagnostics.push(redeclared(&binding.name, first));
        }
        let checked = self.initializer(binding, diagnostics);
        self.globals
            .set_last_type(checked.as_ref().map(|(_, ty)| *ty));
        checked.map(|(value, ty)| new_binding(binding, ty, value))
    }

    /// Checks a binding of an object or a trait, and its first values, and
    /// declares it.
    fn state_binding(
        &mut self,
        composed: &'a Composed<'a>,
        var: &'a StateVar<'a>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Binding> {
        // Its value must be known, which is checked when it is folded, so
        // nothing needs to be said about asking for an object.
        let unready = self.objects.unready.take();
        self.object = Some(composed.name);
        self.source = var.source;
        let class = self.objects.classes.get(composed.name).copied();
        self.set_self(Some((composed, class.unwrap_or(super::ANY_CLASS))));
        let checked = self.initializer(&var.binding, diagnostics);
        let mut values = Vec::new();
        for (first, source) in &var.firsts {
            self.source = *source;
            let Some((value, found)) = self.typed(first, diagnostics) else {
                continue;
            };
            match &checked {
                Some((_, ty)) if *ty != found => {
                    diagnostics.push(mismatch(first.span(), *ty, found).with_note_at(
                        var.binding.name.span,
                        format!("`{}` is {}", var.binding.name.name, ty.noun()),
                    ))
                }
                _ => values.push(value),
            }
        }
        (self.object, self.source) = (None, None);
        self.set_self(None);
        self.objects.unready = unready;
        let mut decl = Decl::new(&var.binding);
        // It may be the other of its name that is meant.
        decl.ty = checked.as_ref().map(|(_, ty)| *ty).filter(|_| !var.clashes);
        let index = self.globals.list.len();
        self.globals.list.push(decl);
        // Found from here on, so not in its own first value.
        let state = self.states.get_mut(composed.name).expect("its bindings");
        let name = var.binding.name.name.as_str();
        state.vars.get_mut(name).expect("the binding").index = Some(index);
        let (value, ty) = checked?;
        let mut values = values.into_iter();
        Some(Binding {
            value: values.next().unwrap_or(value),
            others: values.collect(),
            owner: Some(game::Owner {
                name: composed.name.to_string(),
                span: composed.span,
                traits: composed
                    .traits
                    .iter()
                    .map(|name| name.to_string())
                    .collect(),
            }),
            ..new_binding(
                &var.binding,
                ty,
                Expr::Bool {
                    value: false,
                    span: var.binding.name.span,
                },
            )
        })
    }

    /// Whether anything in the game refers to global binding `index`. What
    /// is in a trait by itself does not count.
    pub fn used(&self, index: usize) -> bool {
        self.globals.list[index].used.get()
    }

    /// Starts checking the handlers or methods of a trait by itself, in which
    /// `self` stands for any object of the given class that has it, or ends
    /// it. Whether `ego` has a view is only checked for those objects, so
    /// here it does.
    pub(super) fn set_trait(&mut self, composed: Option<(&'a Composed<'a>, super::Class)>) {
        self.objects.ego_drawn = composed.is_some() || self.ego_drawn;
        self.unattached = composed.is_some();
        self.set_self(composed);
    }

    /// Says whether what is checked next is not itself in the game.
    pub fn set_unattached(&mut self, unattached: bool) {
        self.unattached = unattached;
    }

    /// Starts checking a method of `object`, from trait `source` if it is
    /// given, where a handler calls it: it sees only the object's bindings
    /// and the global ones. Its local bindings are the handler's too.
    pub fn enter_method(&mut self, object: &'a str, source: Option<&'a str>) -> Caller<'a> {
        self.outside += self.frames.len();
        Caller {
            object: self.object.replace(object),
            source: std::mem::replace(&mut self.source, source),
            chain: std::mem::take(&mut self.chain),
            room: std::mem::take(&mut self.room),
            room_name: self.room_name.take(),
            frames: std::mem::take(&mut self.frames),
            ended: std::mem::take(&mut self.ended),
        }
    }

    /// Goes back to where a method is called.
    pub fn leave_method(&mut self, caller: Caller<'a>) {
        self.outside -= caller.frames.len();
        self.object = caller.object;
        self.source = caller.source;
        self.chain = caller.chain;
        self.room = caller.room;
        self.room_name = caller.room_name;
        self.frames = caller.frames;
        self.ended = caller.ended;
    }

    /// How many blocks enclose what is being checked, with those of the
    /// methods' callers.
    pub fn nesting(&self) -> usize {
        self.outside + self.frames.len()
    }

    /// The object or trait being checked, and the trait that the code comes
    /// from if it is another.
    pub fn current(&self) -> Option<(&'a str, Option<&'a str>)> {
        Some((self.object?, self.source))
    }

    /// Says what `self` is in the code checked next, and its class.
    fn set_self(&mut self, declared: Option<(&'a Composed<'a>, super::Class)>) {
        let objects = &mut self.objects;
        for name in std::mem::take(&mut self.symbols) {
            objects.names.remove(name);
            objects.classes.remove(name);
            objects.rooms.remove(name);
        }
        let Some((composed, class)) = declared else {
            return;
        };
        objects.names.insert("self", (Kind::Object, composed.span));
        objects.classes.insert("self", class);
        self.symbols.push("self");
        // Its own properties, if they stand for what each object gives.
        for symbol in &composed.symbols {
            let name = symbol.name.as_str();
            objects.names.insert(name, (symbol.kind, symbol.span));
            match symbol.kind {
                Kind::Object => {
                    objects.classes.insert(name, super::Class::Any);
                }
                Kind::Room => {
                    objects.rooms.insert(name, game::ANY);
                }
                _ => {}
            }
            self.symbols.push(name);
        }
    }

    /// Starts checking the room whose fragments are `room`, in the areas
    /// `chain`, outermost first. Its bindings, from all of its fragments,
    /// are then declared with [`Scope::room_binding`].
    pub fn enter_room(&mut self, room: &[&'a RoomDecl], chain: Vec<usize>) {
        self.room = Bindings::new(room.iter().flat_map(|fragment| &fragment.bindings));
        self.room_name = Some(&room[0].name.name);
        self.enter(chain);
    }

    /// Starts checking the last area of `chain`, the areas enclosing it
    /// and the area itself, outermost first. Its bindings are then
    /// declared with [`Scope::area_binding`], and its handlers checked.
    /// Its areas must have been checked first.
    pub fn enter_area(&mut self, chain: Vec<usize>) {
        self.room = Bindings::default();
        self.room_name = None;
        self.enter(chain);
    }

    /// Starts checking the handlers of object or trait `object`, which see
    /// only its bindings and the global ones.
    pub fn enter_object(&mut self, object: &'a str) {
        self.enter_verb();
        self.object = Some(object);
    }

    /// Says which trait the object's handlers checked next come from, if
    /// any.
    pub fn set_source(&mut self, source: Option<&'a str>) {
        self.source = source;
    }

    /// Starts checking a verb's `default` block, which sees only the global
    /// bindings.
    pub fn enter_verb(&mut self) {
        self.enter_area(Vec::new());
    }

    fn enter(&mut self, chain: Vec<usize>) {
        (self.object, self.source) = (None, None);
        self.chain = chain;
        self.locals.clear();
        self.local_names.clear();
        self.ended.clear();
    }

    /// The local bindings of the current room or area, in declaration
    /// order. A binding whose initializer has an error is given a type
    /// anyway: the error means that there is no game.
    pub fn locals(&self) -> Vec<Local> {
        self.locals
            .iter()
            .zip(&self.local_names)
            .map(|(decl, name)| Local {
                name: (*name).to_string(),
                span: decl.span,
                mutable: decl.mutable,
                ty: decl.ty.unwrap_or(Type::Int),
            })
            .collect()
    }

    /// Starts checking a block whose statements are `body`. It must be
    /// ended with [`Scope::leave_block`].
    pub fn enter_block(&mut self, body: &'a [ast::Stmt]) {
        let mut declared = HashMap::new();
        for stmt in body {
            if let ast::Stmt::Binding(binding) = stmt {
                declared
                    .entry(binding.name.name.as_str())
                    .or_insert(binding.name.span);
            }
        }
        self.frames.push(Frame {
            names: HashMap::new(),
            declared,
        });
    }

    /// Ends the block being checked: its bindings are no longer visible.
    pub fn leave_block(&mut self) {
        let frame = self.frames.pop().expect("a block being checked");
        for (name, index) in frame.names {
            self.ended.insert(name, self.locals[index].span);
        }
    }

    /// Checks a binding declared in the block being checked, and declares
    /// it. Returns the binding's index in the room's local bindings, and
    /// its checked initializer. The initializer is checked before the
    /// binding is declared, so a name in it refers to an outer binding.
    pub fn local(
        &mut self,
        binding: &'a ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(usize, Expr)> {
        let checked = self.initializer(binding, diagnostics);
        let name = binding.name.name.as_str();
        let frame = self.frames.last().expect("a block being checked");
        if let Some(&first) = frame.names.get(name) {
            diagnostics.push(redeclared(&binding.name, self.locals[first].span));
            return None;
        }
        let index = self.locals.len();
        let mut decl = Decl::new(binding);
        decl.ty = checked.as_ref().map(|(_, ty)| *ty);
        self.locals.push(decl);
        self.local_names.push(name);
        self.frames
            .last_mut()
            .expect("a block being checked")
            .names
            .insert(name, index);
        checked.map(|(value, _)| (index, value))
    }

    /// Checks a binding of the current room and declares it. A room's
    /// bindings must be declared in source order.
    pub fn room_binding(
        &mut self,
        binding: &'a ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Binding> {
        let name = &binding.name;
        // A room binding may shadow a global binding.
        if let Some(first) = self.room.declare(binding) {
            diagnostics.push(redeclared(name, first));
        }
        let checked = self.initializer(binding, diagnostics);
        self.room.set_last_type(checked.as_ref().map(|(_, ty)| *ty));
        checked.map(|(value, ty)| new_binding(binding, ty, value))
    }

    /// Checks a binding of the current area and declares it. An area's
    /// bindings must be declared in source order.
    pub fn area_binding(
        &mut self,
        binding: &'a ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Binding> {
        let area = *self.chain.last().expect("an area being checked");
        // An area binding may shadow a global or an enclosing area's.
        if let Some(first) = self.areas[area].declare(binding) {
            diagnostics.push(redeclared(&binding.name, first));
        }
        let checked = self.initializer(binding, diagnostics);
        self.areas[area].set_last_type(checked.as_ref().map(|(_, ty)| *ty));
        checked.map(|(value, ty)| new_binding(binding, ty, value))
    }

    fn initializer(
        &self,
        binding: &ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Expr, Type)> {
        self.typed(&binding.value, diagnostics)
    }

    /// Checks an expression in a handler, which must have type `want`.
    /// `why` explains the requirement, in a note.
    pub fn expect(
        &self,
        expr: &ast::Expr,
        want: Type,
        why: &str,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Expr> {
        let (checked, ty) = self.typed(expr, diagnostics)?;
        if ty != want {
            diagnostics.push(mismatch(expr.span(), want, ty).with_note(why));
            return None;
        }
        Some(checked)
    }

    /// Checks a binding interpolated in a string literal in a handler,
    /// which is resolved as the same binding would be in an expression
    /// there, and may be an integer or a boolean.
    pub fn interpolation(
        &self,
        name: &Ident,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Expr, Type)> {
        let (var, decl) = self.lookup(name, diagnostics)?;
        Some((
            Expr::Var {
                var,
                span: name.span,
            },
            decl.ty?,
        ))
    }

    /// Checks an assignment statement in a handler.
    pub fn assign(
        &self,
        assign: &ast::Assign,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Var, Expr)> {
        let target = &assign.target;
        let found = match &assign.object {
            Some(object) => self.object_var(object, target, diagnostics),
            None => self.lookup(target, diagnostics),
        };
        let written = match &assign.object {
            Some(object) => &format!("{}.{}", object.name, target.name),
            None => &target.name,
        };
        let value = self.typed(&assign.value, diagnostics);
        let (var, decl) = found?;
        if !decl.mutable {
            diagnostics.push(
                Diagnostic::error(format!("cannot assign to `{written}`"))
                    .with_span(assign.target_span())
                    .with_note_at(
                        decl.keyword,
                        "it is declared with `let`, so it is immutable",
                    )
                    .with_note("declare it with `var` to be able to assign to it"),
            );
            return None;
        }
        let ty = decl.ty?;
        if let Some(op) = assign.op
            && ty != Type::Int
        {
            diagnostics.push(
                Diagnostic::error(format!(
                    "`{}=` takes integers, but `{written}` is {}",
                    op.symbol(),
                    ty.noun()
                ))
                .with_span(assign.op_span)
                .with_note_at(decl.span, "declared here"),
            );
            return None;
        }
        let (value, value_ty) = value?;
        if value_ty != ty {
            diagnostics.push(
                mismatch(assign.value.span(), ty, value_ty)
                    .with_note_at(decl.span, format!("`{written}` is {}", ty.noun())),
            );
            return None;
        }
        Some((var, value))
    }

    /// Finds the binding `name` refers to.
    fn lookup(&self, name: &Ident, diagnostics: &mut Vec<Diagnostic>) -> Option<(Var, &Decl)> {
        let at = name.span.start;
        let local = self
            .frames
            .iter()
            .rev()
            .find_map(|frame| frame.names.get(name.name.as_str()));
        let found = match local {
            Some(&index) => Some((Var::Local(index), &self.locals[index])),
            None => match self.room.visible(&name.name, at) {
                Some(index) => Some((Var::Room(index), &self.room.list[index])),
                None => self
                    .chain
                    .iter()
                    .rev()
                    .find_map(|&area| {
                        let bindings = &self.areas[area];
                        bindings
                            .visible(&name.name, at)
                            .map(|index| (Var::Area(area, index), &bindings.list[index]))
                    })
                    .or_else(|| {
                        let index = match self.own(name) {
                            Some(decl) => decl.index,
                            None => self.globals.visible(&name.name, at),
                        };
                        index.map(|index| (Var::Global(index), &self.globals.list[index]))
                    }),
            },
        };
        let Some((var, decl)) = found else {
            diagnostics.push(self.not_found(name));
            return None;
        };
        self.mark(decl);
        Some((var, decl))
    }

    fn mark(&self, decl: &Decl) {
        if !self.unattached {
            decl.used.set(true);
        }
    }

    /// The binding of the object or trait being checked that `name` refers
    /// to, if any.
    fn own(&self, name: &Ident) -> Option<&StateDecl<'a>> {
        self.states[self.object?]
            .vars
            .get(name.name.as_str())
            .filter(|decl| self.sees(self.source, decl, name.span.start))
    }

    /// The name of the object or trait whose bindings `object.$NAME` means,
    /// where `self` in a first value or in a trait is the one being checked.
    pub fn owner<'s>(&self, object: &'s Ident) -> &'s str
    where
        'a: 's,
    {
        match self.object {
            Some(own) if object.name == "self" => own,
            _ => &object.name,
        }
    }

    /// Finds the binding `object.name` refers to.
    fn object_var(
        &self,
        object: &Ident,
        name: &Ident,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Var, &Decl)> {
        let owner = self.owner(object);
        let state = self.states.get(owner);
        let decl = state
            .filter(|state| !state.is_trait || object.name == "self")
            .and_then(|state| state.vars.get(name.name.as_str()));
        let ready = |decl: &&StateDecl| {
            !self.initializing
                || decl.span.start < name.span.start
                || (self.object == Some(owner) && decl.source.is_some())
        };
        // A name declared as something else too has been reported.
        if let Some(index) = decl.filter(ready).and_then(|decl| decl.index) {
            let decl = &self.globals.list[index];
            self.mark(decl);
            return Some((Var::Global(index), decl));
        }
        diagnostics.push(self.no_object_var(object, name, decl));
        None
    }

    #[cold]
    #[inline(never)]
    fn no_object_var(&self, object: &Ident, name: &Ident, decl: Option<&StateDecl>) -> Diagnostic {
        let written = format!("{}.{}", object.name, name.name);
        if let Some(decl) = decl {
            let span = decl.span;
            // It is not checked yet, so this is an initializer.
            let error = Diagnostic::error(format!("cannot use `{written}` here"))
                .with_span(object.span.to(name.span));
            return if name.span.start < decl.visible_from && span.start < name.span.start {
                error.with_note("a variable cannot be used in its own initializer")
            } else if decl.source.is_some() && self.object == Some(self.owner(object))
                || span.start < name.span.start
            {
                error.with_note_at(span, NEED_EACH_OTHER)
            } else {
                error
                    .with_note_at(span, format!("`{}` is declared later, here", name.name))
                    .with_note(
                        "the first values of global variables and of objects' are worked out in \
                         the order they are declared",
                    )
            };
        }
        match self.objects.names.get(self.owner(object)) {
            Some(&(kind, declared))
                if kind == Kind::Object || (kind == Kind::Trait && object.name == "self") =>
            {
                let error =
                    Diagnostic::error(format!("`{}` has no variable `{}`", object.name, name.name))
                        .with_span(name.span)
                        .with_note_at(
                            declared,
                            format!("`{}` is declared here", self.owner(object)),
                        );
                match self.globals.declared.get(name.name.as_str()) {
                    Some(&global) => error.with_note_at(
                        global,
                        format!("`{}` is a global variable, used by itself", name.name),
                    ),
                    None => error,
                }
            }
            Some(&(kind, declared)) => {
                Diagnostic::error("only an object's variable can be used through its name")
                    .with_span(object.span)
                    .with_label(format!(
                        "`{}` is {} {}",
                        object.name,
                        kind.article(),
                        kind.noun()
                    ))
                    .with_note_at(declared, "declared here")
            }
            None => super::no_object(object),
        }
    }

    fn not_found(&self, name: &Ident) -> Diagnostic {
        let error =
            Diagnostic::error(format!("cannot find variable `{}`", name.name)).with_span(name.span);
        let at = name.span.start;
        let key = name.name.as_str();
        if let Some(decl) = self.own(name) {
            return Diagnostic::error(format!("cannot use `{}` here", name.name))
                .with_span(name.span)
                .with_note_at(decl.span, NEED_EACH_OTHER);
        }
        let declared = self
            .frames
            .iter()
            .rev()
            .find_map(|frame| frame.declared.get(key));
        if declared.is_none()
            && let Some(&span) = self.ended.get(key)
            && span.start < at
        {
            return error
                .with_note_at(span, format!("`{}` is declared in a block here", name.name))
                .with_note("a variable declared in a block can only be used inside it");
        }
        let declared = declared
            .or_else(|| self.room.declared.get(key))
            .or_else(|| {
                self.chain
                    .iter()
                    .rev()
                    .find_map(|&area| self.areas[area].declared.get(key))
            })
            .or_else(|| {
                let own = self
                    .object
                    .and_then(|object| self.states[object].vars.get(key));
                own.filter(|decl| decl.source == self.source)
                    .map(|decl| &decl.span)
            })
            .or_else(|| self.globals.declared.get(key));
        if let Some(&span) = declared {
            // A binding declared before the use, but not visible there, is
            // being declared.
            return if span.start < at {
                error.with_note("a variable cannot be used in its own initializer")
            } else {
                error
                    .with_note_at(span, format!("`{}` is declared later, here", name.name))
                    .with_note("a variable can only be used after its declaration")
            };
        }
        let elsewhere = self
            .rooms
            .get(name.name.as_str())
            .into_iter()
            .flatten()
            .flatten()
            .find(|(room, _)| Some(*room) != self.room_name);
        if let Some((room, span)) = elsewhere {
            return error
                .with_note_at(
                    *span,
                    format!("a variable `{}` is declared in room `{room}`", name.name),
                )
                .with_note("a room variable can only be used in its own room");
        }
        let area = self
            .area_vars
            .get(key)
            .into_iter()
            .flatten()
            .find(|(area, _)| !self.chain.contains(area));
        // The first declared, as a map has no order of its own.
        let object = self
            .states
            .iter()
            .filter_map(|(object, state)| Some((state, state.vars.get(key)?, object)))
            // Only where it is declared.
            .filter(|(_, decl, _)| decl.source.is_none())
            .min_by_key(|(_, decl, _)| decl.span.start);
        if area.is_none()
            && let Some((state, decl, object)) = object
        {
            let span = decl.span;
            let in_trait = self.object.is_some_and(|name| self.states[name].is_trait);
            if in_trait && !state.is_trait {
                return error
                    .with_note_at(
                        span,
                        format!(
                            "a variable `{}` is declared in object `{object}`",
                            name.name
                        ),
                    )
                    .with_note(
                        "a trait uses its own variables, and those of the traits it has, but \
                         not those of the objects that have it",
                    );
            }
            if state.is_trait {
                return error
                    .with_note_at(
                        span,
                        format!("a variable `{}` is declared in trait `{object}`", name.name),
                    )
                    .with_note(format!(
                        "an object with the trait has one of its own; name the object, as in \
                         `OBJECT.{}`",
                        name.name
                    ));
            }
            return error
                .with_note_at(
                    span,
                    format!("a variable `{}` is declared in object `{object}`", name.name),
                )
                .with_note(format!(
                    "outside the object, write `{object}.{}`; to print it, copy it to a `let` first",
                    name.name
                ));
        }
        match area {
            Some(&(area, span)) => error
                .with_note_at(
                    span,
                    format!(
                        "a variable `{}` is declared in area `{}`",
                        name.name, self.area_names[area]
                    ),
                )
                .with_note(
                    "an area variable can only be used in its area, and in the rooms and \
                     areas declared in it",
                ),
            None => error,
        }
    }

    /// Checks an expression and finds its type. Returns `None` if it has an
    /// error, which has been reported.
    fn typed(&self, expr: &ast::Expr, diagnostics: &mut Vec<Diagnostic>) -> Option<(Expr, Type)> {
        match expr {
            ast::Expr::Int { digits, span } => Some((
                Expr::Int {
                    digits: digits.clone(),
                    span: *span,
                },
                Type::Int,
            )),
            ast::Expr::Given {
                name,
                ty: PropertyType::Integer,
            } => Some((Expr::Given { span: name.span }, Type::Int)),
            ast::Expr::Given { name, .. } => {
                not_a_value(diagnostics, name.span, None);
                None
            }
            ast::Expr::Bool { value, span } => Some((
                Expr::Bool {
                    value: *value,
                    span: *span,
                },
                Type::Bool,
            )),
            ast::Expr::Var(name) => {
                let (var, decl) = self.lookup(name, diagnostics)?;
                Some((
                    Expr::Var {
                        var,
                        span: name.span,
                    },
                    decl.ty?,
                ))
            }
            ast::Expr::ObjectVar { object, name } => {
                let (var, decl) = self.object_var(object, name, diagnostics)?;
                Some((
                    Expr::Var {
                        var,
                        span: expr.span(),
                    },
                    decl.ty?,
                ))
            }
            ast::Expr::Group { inner, .. } => self.typed(inner, diagnostics),
            ast::Expr::Not { op_span, operand } => self.not(*op_span, operand, diagnostics),
            ast::Expr::Binary {
                op,
                op_span,
                lhs,
                rhs,
            } => self.binary(*op, *op_span, lhs, rhs, diagnostics),
            ast::Expr::Str { span, .. } => {
                not_a_value(diagnostics, *span, None);
                None
            }
            ast::Expr::Name(name) => {
                not_a_value(diagnostics, name.span, Some(&name.name));
                None
            }
            ast::Expr::Method(call) if call.method.name == "has_loop" => {
                Some((super::loop_query(call, self, diagnostics)?, Type::Bool))
            }
            ast::Expr::Method(call)
                if !super::methods::BUILT_IN.contains(&call.method.name.as_str())
                    && super::methods::exists(self.composition, &call.method.name) =>
            {
                diagnostics.push(super::methods::no_value(call));
                None
            }
            ast::Expr::Method(call) => {
                let expr = super::query(call, &self.objects, diagnostics)?;
                let ty = match expr {
                    Expr::Ego { query, .. } | Expr::Object { query, .. } => query.ty(),
                    _ => Type::Bool,
                };
                Some((expr, ty))
            }
        }
    }

    // Expressions are checked recursively, as deeply as the parser allows,
    // so the recursive functions keep their stack frames small: errors are
    // built in separate functions.

    fn not(
        &self,
        op_span: Span,
        operand: &ast::Expr,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Expr, Type)> {
        let (checked, ty) = self.typed(operand, diagnostics)?;
        if ty != Type::Bool {
            wrong_operand(
                diagnostics,
                operand.span(),
                Type::Bool,
                ty,
                "`!` takes a boolean",
            );
            return None;
        }
        Some((
            Expr::Not {
                operand: Box::new(checked),
                span: op_span.to(operand.span()),
            },
            Type::Bool,
        ))
    }

    fn binary(
        &self,
        op: BinaryOp,
        op_span: Span,
        lhs: &ast::Expr,
        rhs: &ast::Expr,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Expr, Type)> {
        let left = self.typed(lhs, diagnostics);
        let right = self.typed(rhs, diagnostics);
        let (operands, result) = match op {
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => {
                (Some(Type::Int), Type::Int)
            }
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                (Some(Type::Int), Type::Bool)
            }
            BinaryOp::And | BinaryOp::Or => (Some(Type::Bool), Type::Bool),
            BinaryOp::Eq | BinaryOp::Ne => (None, Type::Bool),
        };
        let mut ok = true;
        if let Some(want) = operands {
            for (side, checked) in [(lhs, &left), (rhs, &right)] {
                if let Some((_, ty)) = checked
                    && *ty != want
                {
                    wrong_operand_of(diagnostics, side.span(), want, *ty, op);
                    ok = false;
                }
            }
        }
        let (Some((left, left_ty)), Some((right, right_ty))) = (left, right) else {
            return None;
        };
        if operands.is_none() && left_ty != right_ty {
            different_types(diagnostics, op, op_span, left_ty, right_ty);
            ok = false;
        }
        ok.then(|| {
            (
                Expr::Binary {
                    op,
                    lhs: Box::new(left),
                    rhs: Box::new(right),
                    op_span,
                    span: lhs.span().to(rhs.span()),
                },
                result,
            )
        })
    }
}

#[cold]
#[inline(never)]
fn wrong_operand(
    diagnostics: &mut Vec<Diagnostic>,
    span: Span,
    want: Type,
    found: Type,
    why: &str,
) {
    diagnostics.push(mismatch(span, want, found).with_note(why));
}

#[cold]
#[inline(never)]
fn wrong_operand_of(
    diagnostics: &mut Vec<Diagnostic>,
    span: Span,
    want: Type,
    found: Type,
    op: BinaryOp,
) {
    let noun = if want == Type::Int {
        "integers"
    } else {
        "booleans"
    };
    let why = format!("`{}` takes {noun}", op.symbol());
    wrong_operand(diagnostics, span, want, found, &why);
}

#[cold]
#[inline(never)]
fn different_types(
    diagnostics: &mut Vec<Diagnostic>,
    op: BinaryOp,
    op_span: Span,
    left: Type,
    right: Type,
) {
    diagnostics.push(
        Diagnostic::error(format!(
            "`{}` cannot compare {} with {}",
            op.symbol(),
            left.noun(),
            right.noun()
        ))
        .with_span(op_span)
        .with_note("both sides of a comparison must have the same type"),
    );
}

/// Reports a string literal, if `name` is `None`, or a bare name used as a
/// value.
#[cold]
#[inline(never)]
fn not_a_value(diagnostics: &mut Vec<Diagnostic>, span: Span, name: Option<&str>) {
    diagnostics.push(match name {
        None => Diagnostic::error("expected an integer or a boolean, found a string literal")
            .with_span(span)
            .with_note("strings can only be printed so far"),
        Some(name) => Diagnostic::error(format!("`{name}` is not a value"))
            .with_span(span)
            .with_note(
                "values are integers, `true`, `false` and variables, whose names start with `$`",
            ),
    });
}

/// The bindings among `items`, in order.
fn bindings(items: &[Item]) -> impl Iterator<Item = &ast::Binding> {
    items.iter().filter_map(|item| match item {
        Item::Binding(binding) => Some(binding),
        Item::Object(_)
        | Item::Trait(_)
        | Item::Room(_)
        | Item::Picture(_)
        | Item::View(_)
        | Item::Verb(_)
        | Item::Area(_)
        | Item::Use(_) => None,
    })
}

/// The names of the variables `expr` uses, and the object each is used
/// through, if any.
fn names_in<'e>(expr: &'e ast::Expr, names: &mut Vec<(Option<&'e Ident>, &'e Ident)>) {
    match expr {
        ast::Expr::Var(name) => names.push((None, name)),
        ast::Expr::ObjectVar { object, name } => names.push((Some(object), name)),
        ast::Expr::Not { operand, .. } => names_in(operand, names),
        ast::Expr::Binary { lhs, rhs, .. } => {
            names_in(lhs, names);
            names_in(rhs, names);
        }
        ast::Expr::Group { inner, .. } => names_in(inner, names),
        ast::Expr::Method(call) => {
            for arg in &call.args {
                names_in(arg, names);
            }
        }
        ast::Expr::Str { .. }
        | ast::Expr::Int { .. }
        | ast::Expr::Bool { .. }
        | ast::Expr::Given { .. }
        | ast::Expr::Name(_) => {}
    }
}

fn new_binding(binding: &ast::Binding, ty: Type, value: Expr) -> Binding {
    Binding {
        name: binding.name.name.clone(),
        span: binding.name.span,
        mutable: binding.mutable,
        ty,
        value,
        others: Vec::new(),
        owner: None,
        used: true,
    }
}

fn redeclared(name: &Ident, first: Span) -> Diagnostic {
    Diagnostic::error(format!("`{}` is declared more than once", name.name))
        .with_span(name.span)
        .with_note_at(first, "first declared here")
}

fn mismatch(span: Span, want: Type, found: Type) -> Diagnostic {
    Diagnostic::error(format!("expected {}, found {}", want.noun(), found.noun())).with_span(span)
}
