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

use crate::ast::{self, AreaDecl, BinaryOp, Ident, Item, Program, RoomDecl};
use crate::diagnostic::Diagnostic;
use crate::game::{Binding, Expr, Local, Type, Var};
use crate::source::Span;

use super::{Kind, Objects};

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

/// An object's own bindings, by name.
#[derive(Default)]
struct State<'a> {
    /// Those whose initializers have been checked: indexes into the list of
    /// [`Scope::globals`].
    index: HashMap<&'a str, usize>,
    /// Every one, checked or not: the first declaration's name.
    declared: HashMap<&'a str, Span>,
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

/// The bindings declared so far: the game's and the areas', and those of
/// the room being checked, if any, and of the blocks being checked in its
/// handler or in an area's handler.
pub struct Scope<'a> {
    /// The global bindings. The list also holds the objects' own, which are
    /// only found by name in `states`.
    globals: Bindings<'a>,
    /// The bindings of each object that has any, by its name.
    states: HashMap<&'a str, State<'a>>,
    /// The object whose bindings or handlers are being checked.
    object: Option<&'a str>,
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
}

impl<'a> Scope<'a> {
    /// A scope for checking `program`, whose areas and rooms, in the order
    /// of their first declarations, are `areas` and `rooms`, each given by
    /// its fragments in declaration order. No bindings are declared yet.
    pub fn new(program: &'a Program, areas: &[&[&'a AreaDecl]], rooms: &[&[&'a RoomDecl]]) -> Self {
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
        let mut states: HashMap<&str, State> = HashMap::new();
        for item in &program.items {
            // `ego` cannot have any, which is reported.
            if let Item::Object(object) = item
                && object.name.name != "ego"
            {
                for binding in &object.bindings {
                    let state = states.entry(&object.name.name).or_default();
                    let name = &binding.name;
                    state.declared.entry(&name.name).or_insert(name.span);
                }
            }
        }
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
            object: None,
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
        }
    }

    /// Gives the declarations method calls refer to, which must be known
    /// before any expression is checked.
    pub(super) fn set_objects(&mut self, objects: Objects<'a>) {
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

    /// Checks a game-global binding and declares it. Global bindings must be
    /// declared in source order.
    pub fn global(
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

    /// Checks a binding of object `object` and declares it, in source order
    /// among the global bindings.
    pub fn object_binding(
        &mut self,
        object: &'a str,
        binding: &'a ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Binding> {
        self.object = Some(object);
        let checked = self.initializer(binding, diagnostics);
        self.object = None;
        let mut decl = Decl::new(binding);
        decl.ty = checked.as_ref().map(|(_, ty)| *ty);
        let index = self.globals.list.len();
        self.globals.list.push(decl);
        // Found from here on, so not in its own initializer.
        let name = &binding.name;
        let state = self.states.get_mut(object).expect("an object's bindings");
        if state.index.contains_key(name.name.as_str()) {
            diagnostics.push(redeclared(name, state.declared[name.name.as_str()]));
        } else {
            state.index.insert(&name.name, index);
        }
        checked.map(|(value, ty)| Binding {
            object: true,
            ..new_binding(binding, ty, value)
        })
    }

    /// Whether anything checked so far refers to global binding `index`.
    pub fn used(&self, index: usize) -> bool {
        self.globals.list[index].used.get()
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

    /// Starts checking the handlers of object `object`, which see only its
    /// own bindings and the global ones.
    pub fn enter_object(&mut self, object: &'a str) {
        self.enter_verb();
        self.object = Some(object);
    }

    /// Starts checking a verb's `default` block, which sees only the global
    /// bindings.
    pub fn enter_verb(&mut self) {
        self.enter_area(Vec::new());
    }

    fn enter(&mut self, chain: Vec<usize>) {
        self.object = None;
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
                        let own = self.object.and_then(|object| self.states.get(object));
                        own.and_then(|state| state.index.get(name.name.as_str()).copied())
                            .filter(|&index| self.globals.list[index].visible_from <= at)
                            .or_else(|| self.globals.visible(&name.name, at))
                            .map(|index| (Var::Global(index), &self.globals.list[index]))
                    }),
            },
        };
        let Some((var, decl)) = found else {
            diagnostics.push(self.not_found(name));
            return None;
        };
        decl.used.set(true);
        Some((var, decl))
    }

    /// Finds the binding `object.name` refers to.
    fn object_var(
        &self,
        object: &Ident,
        name: &Ident,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Var, &Decl)> {
        let state = self.states.get(object.name.as_str());
        let index = state.and_then(|state| state.index.get(name.name.as_str()));
        // A name declared as something else too has been reported.
        if let Some(&index) = index {
            let decl = &self.globals.list[index];
            decl.used.set(true);
            return Some((Var::Global(index), decl));
        }
        diagnostics.push(self.no_object_var(object, name));
        None
    }

    #[cold]
    #[inline(never)]
    fn no_object_var(&self, object: &Ident, name: &Ident) -> Diagnostic {
        let written = format!("{}.{}", object.name, name.name);
        let state = self.states.get(object.name.as_str());
        if let Some(&span) = state.and_then(|state| state.declared.get(name.name.as_str())) {
            // It is not checked yet, so this is an initializer.
            let error = Diagnostic::error(format!("cannot use `{written}` here"))
                .with_span(object.span.to(name.span));
            return if span.start < name.span.start {
                error.with_note("a variable cannot be used in its own initializer")
            } else {
                error
                    .with_note_at(span, format!("`{}` is declared later, here", name.name))
                    .with_note(
                        "the first values of global variables and of objects' are worked out in \
                         the order they are declared",
                    )
            };
        }
        match self.objects.names.get(object.name.as_str()) {
            Some(&(Kind::Object, declared)) => {
                let error =
                    Diagnostic::error(format!("`{}` has no variable `{}`", object.name, name.name))
                        .with_span(name.span)
                        .with_note_at(declared, format!("`{}` is declared here", object.name));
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
            None => Diagnostic::error(format!("cannot find object `{}`", object.name))
                .with_span(object.span),
        }
    }

    fn not_found(&self, name: &Ident) -> Diagnostic {
        let error =
            Diagnostic::error(format!("cannot find variable `{}`", name.name)).with_span(name.span);
        let at = name.span.start;
        let key = name.name.as_str();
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
                let own = self.object.and_then(|object| self.states.get(object));
                own.and_then(|state| state.declared.get(key))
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
            .filter_map(|(object, state)| Some((state.declared.get(key)?, object)))
            .min_by_key(|(span, _)| span.start);
        if area.is_none()
            && let Some((&span, object)) = object
        {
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
        | Item::Room(_)
        | Item::Picture(_)
        | Item::View(_)
        | Item::Verb(_)
        | Item::Area(_)
        | Item::Use(_) => None,
    })
}

fn new_binding(binding: &ast::Binding, ty: Type, value: Expr) -> Binding {
    Binding {
        name: binding.name.name.clone(),
        span: binding.name.span,
        mutable: binding.mutable,
        ty,
        value,
        object: false,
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
