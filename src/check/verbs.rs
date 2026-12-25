//! Checks the verbs the author declares: their names, and the sentences the
//! player can type for them.

use std::collections::HashMap;

use crate::ast::{DefaultBlock, Expr, Handler, Ident, Item, Program, StrPart, VerbDecl};
use crate::diagnostic::Diagnostic;
use crate::game::{
    self, Command, CommandHandler, Game, Handled, MAX_PLACES, Managed, Part, Sentence,
};
use crate::source::Span;

use super::{Class, Kind, ManagedClass, Objects, WORD_NOTE, is_word, listed};

/// The names of events, which `on` uses, so a verb cannot have them.
const EVENTS: &[&str] = &[
    "enter", "exit", "draw", "key", "walk_end", "play_end", "touch",
];

/// The verbs that are already declared.
const BUILT_IN: &[&str] = &["take", "drop", "inventory"];

/// A verb whose `default` block has not been checked yet.
pub struct Verb<'a> {
    pub name: &'a str,
    pub span: Span,
    pub sentences: Vec<Sentence>,
    pub default: &'a DefaultBlock,
}

/// What handlers need to know about the verbs the program declares.
#[derive(Default)]
pub struct Declared<'a>(HashMap<&'a str, DeclaredVerb>);

struct DeclaredVerb {
    /// Its index in [`game::Game::verbs`], or `None` if its declaration has an
    /// error, which has been reported.
    index: Option<usize>,
    /// The places for objects in its sentences, if it has a valid one.
    places: Option<Vec<Part>>,
}

impl Declared<'_> {
    /// Whether `on NAME` responds to a command, a built-in one or one the
    /// program declares.
    pub fn responds(&self, name: &str) -> bool {
        BUILT_IN.contains(&name) || self.0.contains_key(name)
    }

    /// Whether the program declares verb `name`.
    pub fn declares(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }
}

/// What the program declares about commands.
pub struct Checked<'a> {
    pub verbs: Vec<Verb<'a>>,
    /// The sentences added to `take` and `drop`, in source order.
    pub added: Vec<(Command, Sentence)>,
    pub declared: Declared<'a>,
}

/// Checks the program's verbs, in the order of their first declarations,
/// each with all its fragments. `managed` is the managed objects, whose words
/// decide which sentences could match the same line. A verb with an error,
/// which is reported, is left out.
pub fn check<'a>(
    program: &'a Program,
    managed: &[Managed],
    diagnostics: &mut Vec<Diagnostic>,
) -> Checked<'a> {
    let mut decls: Vec<Vec<&VerbDecl>> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    // The fragments of `take` and `drop`.
    let mut reopened: [(Command, Vec<&VerbDecl>); 2] =
        [Command::Take, Command::Drop].map(|command| (command, Vec::new()));
    for item in &program.items {
        let Item::Verb(verb) = item else { continue };
        let name = verb.name.name.as_str();
        if let Some(error) = reserved(verb) {
            diagnostics.push(error);
            continue;
        }
        let built_in = match name {
            "take" => Some(0),
            "drop" => Some(1),
            _ => None,
        };
        if let Some(at) = built_in {
            reopened[at].1.push(verb);
            continue;
        }
        let at = *index.entry(name).or_insert_with(|| {
            decls.push(Vec::new());
            decls.len() - 1
        });
        decls[at].push(verb);
    }
    let mut verbs = Vec::new();
    let mut declared = Declared::default();
    // The sentences without errors of their own, wherever they are declared.
    let mut all = Vec::new();
    for fragments in &decls {
        let name = &fragments[0].name;
        let sentences = sentences(fragments, None, diagnostics);
        let default = default_block(fragments, diagnostics);
        all.extend(sentences.iter().cloned());
        let places = sentences
            .first()
            .map(|sentence| sentence.places().cloned().collect());
        declared.0.insert(
            &name.name,
            DeclaredVerb {
                index: default.map(|_| verbs.len()),
                places,
            },
        );
        if let Some(default) = default {
            verbs.push(Verb {
                name: &name.name,
                span: name.span,
                sentences,
                default,
            });
        }
    }
    let mut added = Vec::new();
    for (command, fragments) in &reopened {
        for block in fragments.iter().flat_map(|fragment| &fragment.defaults) {
            let name = &fragments[0].name.name;
            diagnostics.push(
                Diagnostic::error(format!("`{name}` cannot be given a `default` block"))
                    .with_span(block.span)
                    .with_note("it is built in, with a `default` of its own")
                    .with_note(format!(
                        "an object, a room or an area can have an `on {name}` handler instead"
                    )),
            );
        }
        if !fragments.is_empty() {
            let sentences = sentences(fragments, Some(*command), diagnostics);
            all.extend(sentences.iter().cloned());
            added.extend(sentences.into_iter().map(|sentence| (*command, sentence)));
        }
    }
    added.sort_by_key(|(_, sentence)| sentence.span.start);
    all.sort_by_key(|sentence| sentence.span.start);
    ambiguous(&all, managed, diagnostics);
    Checked {
        verbs,
        added,
        declared,
    }
}

/// An error for a declaration of a verb whose name it cannot have.
fn reserved(verb: &VerbDecl) -> Option<Diagnostic> {
    let name = verb.name.name.as_str();
    let error = if EVENTS.contains(&name) {
        Diagnostic::error(format!(
            "`{name}` is an event, so a verb cannot have its name"
        ))
        .with_note(format!("`on {name}` handles the event"))
    } else if name == "inventory" {
        Diagnostic::error("`inventory` is built in, and cannot be reopened")
            .with_note("typing `inventory` or `i` always shows what the player carries")
    } else {
        return None;
    };
    Some(error.with_span(verb.name.span))
}

/// The one `default` block of a verb, given its fragments.
fn default_block<'a>(
    fragments: &[&'a VerbDecl],
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<&'a DefaultBlock> {
    let name = &fragments[0].name;
    let mut blocks = fragments.iter().flat_map(|fragment| &fragment.defaults);
    let first = blocks.next();
    if let Some(first) = first {
        for block in blocks {
            diagnostics.push(
                Diagnostic::error(format!(
                    "verb `{}` has more than one `default` block",
                    name.name
                ))
                .with_span(block.span)
                .with_note_at(first.span, "first block is here")
                .with_note("a verb has one `default`, in whichever of its fragments"),
            );
        }
    } else {
        diagnostics.push(
            Diagnostic::error(format!("verb `{}` has no `default` block", name.name))
                .with_span(name.span)
                .with_note("`default { ... }` is what the verb does when nothing else responds"),
        );
    }
    first
}

/// The valid sentences of a verb, given its fragments, or those added to
/// `built_in`.
fn sentences(
    fragments: &[&VerbDecl],
    built_in: Option<Command>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Sentence> {
    let name = &fragments[0].name;
    let mut sentences: Vec<Sentence> = Vec::new();
    let mut given = false;
    for property in fragments.iter().flat_map(|fragment| &fragment.properties) {
        if property.name.name != "grammar" {
            diagnostics.push(
                Diagnostic::error(format!("verbs have no property `{}`", property.name.name))
                    .with_span(property.name.span)
                    .with_note(if built_in.is_some() {
                        "only sentences can be added to it, with `grammar`"
                    } else {
                        "a verb has a `grammar` and a `default` block"
                    }),
            );
            continue;
        }
        given = true;
        for value in std::iter::once(&property.value).chain(&property.more) {
            let sentence = match sentence(value) {
                Ok(sentence) => sentence,
                Err(error) => {
                    diagnostics.push(error);
                    continue;
                }
            };
            if let Some(command) = built_in {
                let place = command.place();
                if !sentence.places().eq(place) {
                    let place = place.expect("`inventory` is not reopened");
                    diagnostics.push(
                        Diagnostic::error(format!(
                            "a sentence of `{}` must name one `{place}`",
                            name.name
                        ))
                        .with_span(sentence.span)
                        .with_label(format!("this names {}", places(&sentence)))
                        .with_note(format!(
                            "it means the same as `{} {place}`, which is built in",
                            name.name
                        )),
                    );
                    continue;
                }
            } else if let Some(first) = sentences.first()
                && !first.places().eq(sentence.places())
            {
                diagnostics.push(
                    Diagnostic::error(format!(
                        "every sentence of `{}` must name the same objects",
                        name.name
                    ))
                    .with_span(sentence.span)
                    .with_label(format!("this names {}", places(&sentence)))
                    .with_note_at(first.span, format!("this names {}", places(first)))
                    .with_note(
                        "a verb's sentences have the same `<object>` and `<held>`, in the same \
                         order, so that what responds always means the same thing",
                    ),
                );
                continue;
            }
            sentences.push(sentence);
        }
    }
    if !given && built_in.is_none() {
        diagnostics.push(
            Diagnostic::error(format!("verb `{}` has no `grammar`", name.name))
                .with_span(name.span)
                .with_note(
                    "`grammar` is the sentences the player can type, such as \
                     `grammar = \"look at <object>\";`",
                ),
        );
    }
    sentences
}

/// The places for objects in a sentence, in prose.
fn places(sentence: &Sentence) -> String {
    if sentence.places().next().is_none() {
        "no object".to_string()
    } else {
        let places: Vec<String> = sentence.places().map(|part| format!("`{part}`")).collect();
        places.join(" then ")
    }
}

/// One sentence of a `grammar`.
fn sentence(value: &Expr) -> Result<Sentence, Diagnostic> {
    let Expr::Str { parts, span } = value else {
        return Err(Diagnostic::error("each sentence must be a string literal")
            .with_span(value.span())
            .with_note(
                "`grammar` is a list of string literals, such as \
                 `grammar = \"look\", \"look around\";`",
            ));
    };
    let mut text = String::new();
    for part in parts {
        match part {
            StrPart::Text(written) => text.push_str(&written.text),
            StrPart::Var(name) => {
                return Err(Diagnostic::error("a sentence cannot interpolate a binding")
                    .with_span(name.span)
                    .with_note(
                        "the sentences the player can type are fixed when the game is \
                             compiled",
                    ));
            }
        }
    }
    let error = |message: String| Diagnostic::error(message).with_span(*span);
    let mut sentence = Vec::new();
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        let part = match word {
            "<object>" => Part::Object,
            "<held>" => Part::Held,
            _ if is_word(word) => Part::Word(word.to_ascii_lowercase()),
            _ if word.starts_with('<') => {
                return Err(
                    error(format!("`{word}` is not a place for an object")).with_note(PLACES_NOTE)
                );
            }
            _ => {
                return Err(error(format!("`{word}` is not a word the player can type"))
                    .with_note(WORD_NOTE)
                    .with_note(PLACES_NOTE));
            }
        };
        if let Part::Word(word) = &part
            && game::IGNORED_WORDS.contains(&word.as_str())
        {
            return Err(error(format!(
                "`{word}` is ignored in commands, so it cannot be in a sentence"
            ))
            .with_note(format!(
                "{} are ignored wherever they appear, so the player can still type them",
                listed(game::IGNORED_WORDS.iter().copied())
            )));
        }
        sentence.push(part);
    }
    let sentence = Sentence {
        parts: sentence,
        span: *span,
    };
    match sentence.parts.first() {
        None => Err(error("a sentence cannot be empty".to_string())),
        Some(Part::Object | Part::Held) => {
            Err(error("a sentence must start with a word".to_string())
                .with_note("the player says what to do before what to do it to"))
        }
        Some(Part::Word(_)) if sentence.places().count() > MAX_PLACES => Err(error(format!(
            "a sentence can name at most {MAX_PLACES} objects"
        ))
        .with_note(format!("this names {}", sentence.places().count()))),
        Some(Part::Word(_)) => Ok(sentence),
    }
}

const PLACES_NOTE: &str = "`<object>` stands for an object the player names, and `<held>` for one \
                           that must be carried";

/// Reports each of `sentences`, which are in source order, that could match
/// the same line as an earlier one or a built-in command.
fn ambiguous(sentences: &[Sentence], managed: &[Managed], diagnostics: &mut Vec<Diagnostic>) {
    // Where each object's word is given, and the object's name.
    let nouns: HashMap<&str, (&str, Span)> = managed
        .iter()
        .flat_map(|object| {
            let name = object.name.as_str();
            let words = object.words.iter();
            words.map(move |word| (word.text.as_str(), (name, word.span)))
        })
        .collect();
    let built_in: Vec<Sentence> = game::COMMAND_WORDS
        .iter()
        .map(|&(word, command)| {
            let mut parts = vec![Part::Word(word.to_string())];
            parts.extend(command.place().cloned());
            Sentence {
                parts,
                span: Span::new(0, 0),
            }
        })
        .collect();
    // Every sentence starts with a word, so only those with the same first
    // word can match the same line.
    let mut earlier: HashMap<&Part, Vec<(&Sentence, bool)>> = HashMap::new();
    for sentence in &built_in {
        let same = earlier.entry(&sentence.parts[0]).or_default();
        same.push((sentence, true));
    }
    for sentence in sentences {
        let same = earlier.entry(&sentence.parts[0]).or_default();
        let clash = same.iter().find_map(|&(first, built_in)| {
            Some((first, built_in, overlap(first, sentence, &nouns)?))
        });
        if let Some((first, built_in, shared)) = clash {
            let mut error = Diagnostic::error(if built_in {
                format!("`{sentence}` can match the same line as the built-in `{first}`")
            } else {
                format!("`{sentence}` can match the same line as `{first}`")
            })
            .with_span(sentence.span);
            if !built_in {
                error = error.with_note_at(first.span, "the first sentence is here");
            }
            for word in shared {
                let (object, span) = nouns[word];
                error = error.with_note_at(span, format!("`{word}` is a word of `{object}`"));
            }
            diagnostics.push(error.with_note("a line the player types can mean only one thing"));
        }
        same.push((sentence, false));
    }
}

/// Whether some line matches both sentences: if so, the objects' words that
/// stand in one where the other names an object.
fn overlap<'a>(
    a: &'a Sentence,
    b: &'a Sentence,
    nouns: &HashMap<&str, (&str, Span)>,
) -> Option<Vec<&'a str>> {
    if a.parts.len() != b.parts.len() {
        return None;
    }
    let mut shared = Vec::new();
    for pair in a.parts.iter().zip(&b.parts) {
        match pair {
            (Part::Word(a), Part::Word(b)) if a == b => {}
            (Part::Word(_), Part::Word(_)) => return None,
            (Part::Word(word), _) | (_, Part::Word(word)) => {
                nouns.get(word.as_str())?;
                shared.push(word.as_str());
            }
            _ => {}
        }
    }
    Some(shared)
}

/// Whose handler an `on VERB` in an object is.
pub struct Response {
    /// The verb, an index into [`game::Game::verbs`].
    pub verb: usize,
    /// The second object, if the handler is for one, an index into
    /// [`game::Game::managed`].
    pub second: Option<usize>,
}

/// Checks an `on VERB` or `on VERB(OBJECT)` handler of the object called
/// `owner`, for a verb the program declares, apart from its body. `seen` is
/// where the fragment already has one for each verb and second object.
///
/// Returns `None` after an error that leaves the body unchecked, and
/// `Some(None)` if the verb's or an object's declaration has an error, which
/// has been reported.
pub fn handler<'a>(
    handler: &'a Handler,
    (owner, label): (&str, &str),
    class: ManagedClass,
    declared: &Declared,
    seen: &mut HashMap<(&'a str, Option<&'a str>), Span>,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Option<Response>> {
    let name = handler.event.name.as_str();
    let verb = &declared.0[name];
    let span = handler.on.to(handler.event.span);
    let places = verb.places.as_deref();
    if places.is_some_and(<[Part]>::is_empty) {
        diagnostics.push(
            Diagnostic::error(format!(
                "`{name}` names no object, so an object cannot respond to it"
            ))
            .with_span(span)
            .with_note("an object responds to a verb whose sentences have `<object>` or `<held>`"),
        );
        return None;
    }
    let second = match &handler.args {
        None => None,
        Some(args) => {
            if places.is_some_and(|places| places.len() < 2) {
                diagnostics.push(
                    Diagnostic::error(format!(
                        "`{name}` names one object, so `on {name}` takes no argument"
                    ))
                    .with_span(args.span)
                    .with_note("the argument is the second object the player names"),
                );
                return None;
            }
            let [Expr::Name(second)] = &args.values[..] else {
                diagnostics.push(
                    Diagnostic::error(format!("`on {name}` takes one object"))
                        .with_span(args.span)
                        .with_note(format!(
                            "write `on {name}(OBJECT)`, with the second object the player names, \
                             or `on {name}` for any"
                        )),
                );
                return None;
            };
            Some((second, managed(second, name, objects, diagnostics)?))
        }
    };
    let written = match second {
        Some((second, _)) => format!("on {name}({})", second.name),
        None => format!("on {name}"),
    };
    let key = (name, second.map(|(second, _)| second.name.as_str()));
    if let Some(&first) = seen.get(&key) {
        diagnostics.push(
            Diagnostic::error(format!("{label} has more than one `{written}` handler"))
                .with_span(span)
                .with_note_at(first, "first handler is here")
                .with_note(
                    "an object can have one handler for each verb and second object in each of its \
                 fragments",
                ),
        );
        return None;
    }
    seen.insert(key, span);
    // The first object that can never be where the verb needs it.
    let named = [
        Some((owner, class)),
        second.map(|(second, class)| (second.name.as_str(), class)),
    ];
    let never = named.into_iter().enumerate().find_map(|(index, named)| {
        let (object, class) = named?;
        let held = places.is_some_and(|places| places[index] == Part::Held);
        if !class.words {
            Some((
                object,
                "words",
                "the player names an object with one of its `words`",
            ))
        } else if held && !class.portable {
            Some((object, "name", super::PORTABLE_NOTE))
        } else {
            None
        }
    });
    if let Some((object, lacks, why)) = never {
        diagnostics.push(
            Diagnostic::warning(format!(
                "object `{object}` has no `{lacks}`, so this `{written}` never runs"
            ))
            .with_span(span)
            .with_note(why),
        );
    }
    let second = match second {
        Some((_, class)) => match class.index {
            Some(index) => Some(index),
            None => return Some(None),
        },
        None => None,
    };
    Some(verb.index.map(|verb| Response { verb, second }))
}

/// The managed object called `name`, which `on VERB` is for.
fn managed(
    name: &Ident,
    verb: &str,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ManagedClass> {
    let error = match objects.classes.get(name.name.as_str()) {
        Some(Class::Managed(class)) => return Some(*class),
        Some(Class::Any) => return Some(super::ANY_OBJECT),
        Some(Class::Unmanaged(_)) => Diagnostic::error(format!(
            "`on {verb}` cannot be for `{}`, which is unmanaged",
            name.name
        ))
        .with_note("the player can only name managed objects"),
        None if name.name == "ego" => Diagnostic::error(format!("`on {verb}` cannot be for `ego`"))
            .with_note("the player can only name managed objects"),
        None => match objects.names.get(name.name.as_str()) {
            Some(&(kind, declared)) if kind != Kind::Object => Diagnostic::error(format!(
                "`on {verb}` takes an object, and `{}` is {} {}",
                name.name,
                kind.article(),
                kind.noun()
            ))
            .with_note_at(declared, "declared here"),
            _ => super::no_object(name),
        },
    };
    diagnostics.push(error.with_span(name.span));
    None
}

/// Checks an `on VERB`, `on take` or `on drop` handler in a room or an area,
/// `owner`, such as "room `beach`", apart from its body. `seen` is where the
/// fragment already has one for each command.
///
/// Returns `None` after an error that leaves the body unchecked, and
/// `Some(None)` if the verb's declaration has an error, which has been
/// reported.
pub fn room_handler<'a>(
    handler: &'a Handler,
    owner: &str,
    declared: &Declared,
    seen: &mut HashMap<&'a str, Span>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Option<Handled>> {
    let name = handler.event.name.as_str();
    let span = handler.on.to(handler.event.span);
    if name == "inventory" {
        diagnostics.push(on_inventory(handler));
        return None;
    }
    if let Some(args) = &handler.args {
        diagnostics.push(
            Diagnostic::error(format!(
                "`on {name}` takes no argument in a room or an area"
            ))
            .with_span(args.span)
            .with_note("it responds whatever objects the player names")
            .with_note("only an object's handler can be for one second object"),
        );
        return None;
    }
    if let Some(&first) = seen.get(name) {
        diagnostics.push(
            Diagnostic::error(format!("{owner} has more than one `on {name}` handler"))
                .with_span(span)
                .with_note_at(first, "first handler is here")
                .with_note(super::ONE_HANDLER_NOTE),
        );
        return None;
    }
    seen.insert(name, span);
    Some(match name {
        "take" => Some(Handled::BuiltIn(Command::Take)),
        "drop" => Some(Handled::BuiltIn(Command::Drop)),
        _ => declared.0[name].index.map(Handled::Verb),
    })
}

/// An error for an `on inventory` handler, wherever it is.
pub fn on_inventory(handler: &Handler) -> Diagnostic {
    Diagnostic::error("`inventory` is built in, and cannot be handled")
        .with_span(handler.on.to(handler.event.span))
        .with_note("typing `inventory` or `i` always shows what the player carries")
}

/// Warns about each handler of a room or an area for a command that never
/// runs, whatever is typed: every object the player can name has its own, or
/// every room in the area has a more specific one. Where objects are is not
/// considered, as handlers can move them. An area without rooms is not warned
/// about, as none of its handlers runs.
pub fn unreachable(game: &Game) -> Vec<Diagnostic> {
    let mut warnings = Vec::new();
    let mut check = |owner: String, area: Option<usize>, handler: &CommandHandler| {
        let command = handler.command;
        let name = match command {
            Handled::BuiltIn(Command::Take) => "take",
            Handled::BuiltIn(Command::Drop) => "drop",
            Handled::BuiltIn(Command::Inventory) => "inventory",
            Handled::Verb(verb) => &game.verbs[verb].name,
        };
        let warning = Diagnostic::warning(format!("`on {name}` in {owner} never runs"))
            .with_span(handler.span);
        if !game.left_to_rooms(command) {
            let places = game.command_places(command);
            // Only a portable object is taken.
            let first = match command {
                Handled::BuiltIn(_) => &Part::Held,
                Handled::Verb(_) => places[0],
            };
            let nameable = game.nameable(first).next().is_some()
                && places
                    .get(1)
                    .is_none_or(|second| game.nameable(second).next().is_some());
            warnings.push(warning.with_note(if nameable {
                "every object it could be for has a handler of its own"
            } else {
                "the game has no object this command could be for"
            }));
        } else if let Some(area) = area
            && let Some(first) = shadowed(game, area, command)
        {
            warnings.push(
                warning
                    .with_note(format!(
                        "every room in the area has a more specific `on {name}`, its own or that \
                         of an area nested in this one"
                    ))
                    .with_note_at(first, "such as this one"),
            );
        }
    };
    for (index, area) in game.areas.iter().enumerate() {
        for handler in &area.on_command {
            check(format!("area `{}`", area.name), Some(index), handler);
        }
    }
    for room in &game.rooms {
        for handler in &room.on_command {
            check(format!("room `{}`", room.name), None, handler);
        }
    }
    warnings
}

/// If every room in area `area`, and there is one, has a more specific handler
/// for `command` than the area's, where the first room's is.
fn shadowed(game: &Game, area: usize, command: Handled) -> Option<Span> {
    let find = |handlers: &[CommandHandler]| {
        let handler = handlers.iter().find(|handler| handler.command == command)?;
        Some(handler.span)
    };
    let mut first = None;
    for room in &game.rooms {
        let chain = game.chain(room.area);
        let Some(at) = chain.iter().position(|&enclosing| enclosing == area) else {
            continue;
        };
        let nested = chain[at + 1..].iter().rev();
        let specific = find(&room.on_command).or_else(|| {
            nested
                .map(|&area| &game.areas[area])
                .find_map(|area| find(&area.on_command))
        })?;
        first.get_or_insert(specific);
    }
    first
}
