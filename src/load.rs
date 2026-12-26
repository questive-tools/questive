//! Loading a program from its main source file and the files it imports.
//!
//! `use foo::bar;` imports `foo/bar.qv`, relative to the main file's
//! directory, wherever the `use` is written. The first `use` of a file
//! places the file's declarations at that point, so the program's effective
//! declaration order is a depth-first walk of its imports, in source order.
//! A later `use` of a file that has been loaded adds nothing, and a `use` of
//! a file that is still being loaded, the main file included, is a circular
//! import.
//!
//! `use std::foo::bar;` imports `foo/bar.qv` from the standard library
//! instead (see [`crate::library`]), whose files can only import each other.
//!
//! Each file is placed in the [`SourceMap`] in pieces, split after each of
//! its imports, with the imported files' pieces in between, so that the
//! offsets of spans increase in effective declaration order (see
//! [`crate::source`]). A file is parsed twice: once on its own, to find its
//! imports, and again once its pieces have been placed, to give its syntax
//! tree spans in the program's address space. Both parses read the same
//! tokens, so they agree.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

use crate::ast::{Item, Program, Use};
use crate::diagnostic::{Diagnostic, Report};
use crate::lexer::{self, Token};
use crate::library::{self, Library};
use crate::parser;
use crate::source::{FileId, Local, SourceFile, SourceMap, Span};

/// Where the program's files come from.
pub trait Host {
    /// Reads the source file at `path`, a relative path with `/` as the
    /// separator, from the main source file's directory. Returns the file's
    /// identity, which is the same for every path that reaches the same
    /// file, such as its canonical path, and its contents.
    fn read_source(&mut self, path: &str) -> io::Result<(PathBuf, Vec<u8>)>;

    /// The standard library to import from.
    fn library(&self) -> &Library {
        &Library::BuiltIn
    }
}

/// The main source file of a program.
pub struct Main<'a> {
    /// The name diagnostics show for it.
    pub name: &'a str,
    /// Its identity, as [`Host::read_source`] would give it.
    pub identity: PathBuf,
    pub bytes: &'a [u8],
}

/// The first component of paths reserved for the standard library. Only
/// paths that continue after it, as in `std::verbs`, are reserved: `use
/// std;` imports a project's own `std.qv`.
const STD: &str = "std";

/// How deeply imports can be nested: the main file can import a file that
/// imports another, and so on, down to this many files below the main file.
/// Loading and expanding imports recurse once for each level, so the limit
/// keeps a long chain of imports from exhausting the compiler's stack. It is
/// a limit of the compiler, not of the language.
pub const MAX_IMPORT_DEPTH: usize = 64;

/// A loaded program.
pub struct Loaded {
    /// The program, with each import replaced by the declarations of the
    /// file it imports the first time.
    pub program: Program,
    /// The identity of each file, by [`FileId::index`].
    pub identities: Vec<PathBuf>,
}

/// Loads the main source file and every file it imports.
///
/// Returns the program, which is `None` if any file has an error, and the
/// report of all diagnostics. The report's map has the main file first.
pub fn load(main: Main, host: &mut dyn Host) -> (Option<Loaded>, Report) {
    let file = match SourceFile::decode(main.name, main.bytes) {
        Ok(file) => file,
        Err(error) => return (None, error.into_report()),
    };
    let mut loader = Loader {
        host,
        files: SourceMap::new(),
        loading: HashMap::new(),
        stack: Vec::new(),
        programs: Vec::new(),
        identities: Vec::new(),
        in_library: Vec::new(),
        imported: HashMap::new(),
        diagnostics: Vec::new(),
    };
    let id = loader.add(file, main.identity.clone(), false);
    loader
        .loading
        .insert((false, main.identity), State::Loading(id));
    loader.stack.push((id, None));
    loader.visit(id);
    let mut program = None;
    if !loader.diagnostics.iter().any(Diagnostic::is_error) {
        let items = loader.expand(id);
        loader.check_traits(&items);
        if !loader.diagnostics.iter().any(Diagnostic::is_error) {
            program = Some(Loaded {
                program: Program { items },
                identities: loader.identities,
            });
        }
    }
    (program, Report::new(loader.files, loader.diagnostics))
}

/// How far a file has been loaded.
#[derive(Clone, Copy)]
enum State {
    /// It is one of the files whose imports lead to the current one.
    Loading(FileId),
    /// It has been loaded, or it could not be.
    Loaded,
}

struct Loader<'h> {
    host: &'h mut dyn Host,
    files: SourceMap,
    /// The state of each file, by whether it is built in and its identity.
    /// The host does not know the built-in files' identities, so one of its
    /// own files could have the same.
    loading: HashMap<(bool, PathBuf), State>,
    /// The files being loaded, from the main file on, each with the span of
    /// the `use` that imported it.
    stack: Vec<(FileId, Option<Span>)>,
    /// Each file's syntax tree, if it parsed, by [`FileId::index`].
    programs: Vec<Option<Program>>,
    /// Each file's identity, by [`FileId::index`].
    identities: Vec<PathBuf>,
    /// Whether each file was imported from the standard library, by
    /// [`FileId::index`].
    in_library: Vec<bool>,
    /// The file each first import imports, by the start of its span.
    imported: HashMap<usize, FileId>,
    diagnostics: Vec<Diagnostic>,
}

impl Loader<'_> {
    fn add(&mut self, file: SourceFile, identity: PathBuf, in_library: bool) -> FileId {
        self.programs.push(None);
        self.identities.push(identity);
        self.in_library.push(in_library);
        self.files.add(file)
    }

    /// Places and parses a file, loading the files it imports as their
    /// imports are reached.
    fn visit(&mut self, id: FileId) {
        let file = self.files.file(id);
        let len = file.text().len();
        let tokens = match lexer::lex(file) {
            Ok(tokens) => tokens,
            Err(error) => {
                self.files.place(id, Local::new(0, len));
                self.diagnostics.push(error.locate(&self.files, id));
                return;
            }
        };
        let Some(imports) = imports(file, &tokens) else {
            // Parsing it in place reports its error in the program's map.
            self.files.place(id, Local::new(0, len));
            if let Err(diagnostic) = parse(&self.files, &tokens, id) {
                self.diagnostics.push(diagnostic);
            }
            return;
        };
        let mut start = 0;
        for import in imports {
            self.files.place(id, Local::new(start, import.span.end));
            start = import.span.end;
            let span = self.files.span(id, import.span);
            self.import(&import.path, span);
        }
        self.files.place(id, Local::new(start, len));
        match parse(&self.files, &tokens, id) {
            Ok(program) => self.programs[id.index()] = Some(program),
            Err(diagnostic) => self.diagnostics.push(diagnostic),
        }
    }

    /// Loads the file a `use` at `span` imports, unless it has been loaded
    /// already.
    fn import(&mut self, path: &[String], span: Span) {
        let (current, _) = *self.stack.last().expect("the main file is loading");
        let from_library = path.len() > 1 && path[0] == STD;
        let read = if from_library {
            self.read_library(&path[1..], span)
        } else if self.in_library[current.index()] {
            Err(
                Diagnostic::error("the standard library cannot import other files")
                    .with_span(span)
                    .with_label("this is not a path in the library")
                    .with_note("its files import each other with `use std::...;`"),
            )
        } else {
            self.read_source(path, span)
        };
        let Read {
            name,
            identity,
            bytes,
        } = match read {
            Ok(read) => read,
            Err(diagnostic) => {
                self.diagnostics.push(diagnostic);
                return;
            }
        };
        let built_in = from_library && *self.host.library() == Library::BuiltIn;
        let key = (built_in, identity.clone());
        match self.loading.get(&key) {
            Some(&State::Loading(id)) => {
                let cycle = self.cycle(id, span);
                self.diagnostics.push(cycle);
                return;
            }
            Some(State::Loaded) => return,
            None => {}
        }
        // The main file is at depth 0, and the file imported here is one
        // below the file importing it.
        if self.stack.len() > MAX_IMPORT_DEPTH {
            self.diagnostics.push(
                Diagnostic::error(format!("`{name}` is imported too deeply"))
                    .with_span(span)
                    .with_label(format!(
                        "`{}` is already {} imports below the main file",
                        self.files.file(current).name(),
                        MAX_IMPORT_DEPTH
                    ))
                    .with_note(format!(
                        "imports can be nested at most {MAX_IMPORT_DEPTH} deep"
                    )),
            );
            return;
        }
        let id = match SourceFile::decode(name, &bytes) {
            Ok(file) => self.add(file, identity, from_library),
            Err(error) => {
                let (_, diagnostic) = error.place(&mut self.files);
                self.programs.push(None);
                self.identities.push(identity);
                self.in_library.push(from_library);
                self.diagnostics.push(diagnostic);
                self.loading.insert(key, State::Loaded);
                return;
            }
        };
        self.imported.insert(span.start, id);
        self.loading.insert(key.clone(), State::Loading(id));
        self.stack.push((id, Some(span)));
        self.visit(id);
        self.stack.pop();
        self.loading.insert(key, State::Loaded);
    }

    /// Reads one of the project's own files for a `use` at `span`.
    fn read_source(&mut self, path: &[String], span: Span) -> Result<Read, Diagnostic> {
        let name = format!("{}.qv", path.join("/"));
        match self.host.read_source(&name) {
            Ok((identity, bytes)) => Ok(Read {
                name,
                identity,
                bytes,
            }),
            Err(error) => Err(Diagnostic::error(format!("cannot read `{name}`"))
                .with_span(span)
                .with_label(error.to_string())
                .with_note("a `use` path is relative to the main source file's directory")),
        }
    }

    /// Reads a file of the standard library for a `use` at `span`, whose
    /// path is `path` after `std`.
    fn read_library(&self, path: &[String], span: Span) -> Result<Read, Diagnostic> {
        let library = self.host.library();
        let module = path.join("/");
        let name = library.file_name(&module);
        match (library.read(&module), library) {
            (Ok((identity, bytes)), _) => Ok(Read {
                name,
                identity,
                bytes,
            }),
            (Err(_), Library::BuiltIn) => {
                let modules: Vec<_> = library::built_in_modules()
                    .map(|module| format!("`{module}`"))
                    .collect();
                Err(Diagnostic::error(format!(
                    "the standard library has no module `{STD}::{}`",
                    path.join("::")
                ))
                .with_span(span)
                .with_note(format!("its modules are: {}", modules.join(", "))))
            }
            (Err(error), Library::Directory(_)) => {
                Err(Diagnostic::error(format!("cannot read `{name}`"))
                    .with_span(span)
                    .with_label(error.to_string())
                    .with_note(
                        "the library given with `--std-dir` replaces all of the built-in one",
                    ))
            }
        }
    }

    /// An error for a `use` at `span` of `id`, which is being loaded.
    fn cycle(&self, id: FileId, span: Span) -> Diagnostic {
        let name = |id: FileId| self.files.file(id).name().to_string();
        let (current, _) = *self.stack.last().expect("the main file is loading");
        let mut diagnostic = Diagnostic::error(format!("circular import of `{}`", name(id)))
            .with_span(span)
            .with_label(format!("`{}` imports `{}` here", name(current), name(id)));
        let from = self
            .stack
            .iter()
            .position(|&(file, _)| file == id)
            .expect("a loading file is on the stack");
        for pair in self.stack[from..].windows(2) {
            let ((parent, _), (child, Some(at))) = (pair[0], pair[1]) else {
                unreachable!("only the main file has no import");
            };
            diagnostic = diagnostic.with_note_at(
                at,
                format!("`{}` imports `{}` here", name(parent), name(child)),
            );
        }
        diagnostic.with_note("files cannot import each other in a cycle")
    }

    /// Reports each trait of the project's own that has the name of one in
    /// the standard library, which it would otherwise reopen.
    fn check_traits(&mut self, items: &[Item]) {
        let traits = items.iter().filter_map(|item| match item {
            Item::Trait(decl) => Some(&decl.name),
            _ => None,
        });
        let (library, own): (Vec<_>, Vec<_>) = traits.partition(|name| {
            let file = self.files.file_of(name.span).expect("a declared name");
            self.in_library[file.index()]
        });
        for name in own {
            let Some(first) = library.iter().find(|first| first.name == name.name) else {
                continue;
            };
            self.diagnostics.push(
                Diagnostic::error(format!(
                    "the standard library already has a trait `{}`",
                    name.name
                ))
                .with_span(name.span)
                .with_note_at(first.span, "it is declared here, and cannot be reopened")
                .with_note(format!(
                    "a trait with another name can have it, as in `trait My{0} : {0} {{ ... }}`",
                    name.name
                )),
            );
        }
    }

    /// The declarations of a file, with each first import replaced by the
    /// imported file's declarations.
    fn expand(&mut self, id: FileId) -> Vec<Item> {
        let program = self.programs[id.index()]
            .take()
            .expect("every file parsed when there are no errors");
        let mut items = Vec::new();
        for item in program.items {
            match item {
                Item::Use(import) => {
                    if let Some(&child) = self.imported.get(&import.span.start) {
                        items.extend(self.expand(child));
                    }
                }
                item => items.push(item),
            }
        }
        items
    }
}

/// A file that has been read.
struct Read {
    /// The name diagnostics show for it.
    name: String,
    identity: PathBuf,
    bytes: Vec<u8>,
}

/// An import found by parsing a file on its own, at a local range.
struct Import {
    path: Vec<String>,
    span: Local,
}

/// The imports of a file, in order, found by parsing it on its own, or
/// `None` if it does not parse.
fn imports(file: &SourceFile, tokens: &[Token<Local>]) -> Option<Vec<Import>> {
    let alone = SourceMap::from(SourceFile::new(file.name(), file.text()));
    let program = parse(&alone, tokens, alone.main_id()).ok()?;
    let imports = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Use(Use { path, span }) => Some(Import {
                path: path.iter().map(|name| name.name.clone()).collect(),
                span: alone.resolve(*span).expect("a span of the file").1,
            }),
            _ => None,
        })
        .collect();
    Some(imports)
}

/// Parses a file's tokens, once the file has been placed in `files`.
fn parse(files: &SourceMap, tokens: &[Token<Local>], id: FileId) -> Result<Program, Diagnostic> {
    parser::parse(files, &lexer::place(tokens, files, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Source files in memory, by path from the main file's directory. A
    /// path in `aliases` reaches the file at another path, as a symbolic
    /// link would.
    struct Memory {
        files: Vec<(String, Vec<u8>)>,
        aliases: Vec<(&'static str, &'static str)>,
        /// The paths read, in order.
        read: Vec<String>,
    }

    impl Host for Memory {
        fn read_source(&mut self, path: &str) -> io::Result<(PathBuf, Vec<u8>)> {
            self.read.push(path.to_string());
            let path = self
                .aliases
                .iter()
                .find(|(alias, _)| *alias == path)
                .map_or(path, |&(_, target)| target);
            let (name, bytes) = self
                .files
                .iter()
                .find(|(name, _)| name == path)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"))?;
            Ok((PathBuf::from(name), bytes.clone()))
        }
    }

    fn memory(files: &[(&str, &str)]) -> Memory {
        Memory {
            files: files
                .iter()
                .map(|&(name, text)| (name.to_string(), text.as_bytes().to_vec()))
                .collect(),
            aliases: Vec::new(),
            read: Vec::new(),
        }
    }

    /// Loads `main.qv` from `host`.
    fn load_main(host: &mut Memory) -> (Option<Program>, Report) {
        let (loaded, report) = load_identities(host);
        (loaded.map(|loaded| loaded.program), report)
    }

    fn load_identities(host: &mut Memory) -> (Option<Loaded>, Report) {
        let (_, bytes) = host.read_source("main.qv").unwrap();
        host.read.clear();
        let main = Main {
            name: "main.qv",
            identity: PathBuf::from("main.qv"),
            bytes: &bytes,
        };
        load(main, host)
    }

    /// The names of a program's top-level declarations, in order.
    fn names(program: &Program) -> Vec<&str> {
        program
            .items
            .iter()
            .map(|item| match item {
                Item::Room(room) => room.name.name.as_str(),
                Item::Area(area) => area.name.name.as_str(),
                Item::Object(decl) | Item::Trait(decl) => decl.name.name.as_str(),
                Item::Verb(verb) => verb.name.name.as_str(),
                Item::Picture(decl) | Item::View(decl) => decl.name.name.as_str(),
                Item::Binding(binding) => binding.name.name.as_str(),
                Item::Use(_) => panic!("an import is left in the program"),
            })
            .collect()
    }

    fn rendered(report: &Report) -> String {
        report.render()
    }

    #[test]
    fn imports_are_placed_where_first_used() {
        let mut host = memory(&[
            (
                "main.qv",
                "let $stages = 4;\nuse world::island;\nroom m {}\nuse world::island;\nroom n {}\n",
            ),
            ("world/island.qv", "room beach {}\nroom cove {}\n"),
        ]);
        let (program, report) = load_main(&mut host);
        assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
        let program = program.unwrap();
        assert_eq!(names(&program), ["$stages", "beach", "cove", "m", "n"]);
        // Read once for each `use`, and loaded once.
        assert_eq!(host.read, ["world/island.qv", "world/island.qv"]);
        // Spans increase in effective declaration order, and read the text
        // of the right file.
        let spans: Vec<Span> = program
            .items
            .iter()
            .map(|item| match item {
                Item::Room(room) => room.name.span,
                Item::Binding(binding) => binding.name.span,
                _ => unreachable!(),
            })
            .collect();
        assert!(spans.windows(2).all(|pair| pair[0].start < pair[1].start));
        let texts: Vec<&str> = spans.iter().map(|&span| report.files.slice(span)).collect();
        assert_eq!(texts, ["$stages", "beach", "cove", "m", "n"]);
        let (file, _) = report.files.resolve(spans[1]).unwrap();
        assert_eq!(file.name(), "world/island.qv");
    }

    #[test]
    fn a_diamond_places_the_shared_file_at_its_first_import() {
        let mut host = memory(&[
            ("main.qv", "use a;\nuse b;\nroom m {}\n"),
            ("a.qv", "room a1 {}\nuse shared;\nroom a2 {}\n"),
            ("b.qv", "use shared;\nroom b1 {}\n"),
            ("shared.qv", "room s {}\n"),
        ]);
        let (program, report) = load_main(&mut host);
        assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
        assert_eq!(names(&program.unwrap()), ["a1", "s", "a2", "b1", "m"]);
    }

    #[test]
    fn aliases_of_one_file_load_it_once() {
        let mut host = memory(&[
            ("main.qv", "use world::island;\nuse island;\nroom m {}\n"),
            ("world/island.qv", "room beach {}\n"),
        ]);
        host.aliases.push(("island.qv", "world/island.qv"));
        let (program, report) = load_main(&mut host);
        assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
        assert_eq!(names(&program.unwrap()), ["beach", "m"]);
        // Diagnostics name the file by the path of its first import.
        assert_eq!(
            report
                .files
                .files()
                .map(SourceFile::name)
                .collect::<Vec<_>>(),
            ["main.qv", "world/island.qv"]
        );
    }

    #[test]
    fn importing_the_main_file_is_circular() {
        let mut host = memory(&[("main.qv", "room m {}\nuse main;\n")]);
        let (program, report) = load_main(&mut host);
        assert!(program.is_none());
        assert_eq!(
            rendered(&report),
            "\
error: circular import of `main.qv`
 --> main.qv:2:1
  |
2 | use main;
  | ^^^^^^^^^ `main.qv` imports `main.qv` here
  = note: files cannot import each other in a cycle
"
        );
    }

    #[test]
    fn indirect_cycles_show_their_imports() {
        let mut host = memory(&[
            ("main.qv", "use a;\n"),
            ("a.qv", "use b;\n"),
            ("b.qv", "room b {}\nuse a;\n"),
        ]);
        let (program, report) = load_main(&mut host);
        assert!(program.is_none());
        assert_eq!(
            rendered(&report),
            "\
error: circular import of `a.qv`
 --> b.qv:2:1
  |
2 | use a;
  | ^^^^^^ `b.qv` imports `a.qv` here
note: `a.qv` imports `b.qv` here
 --> a.qv:1:1
  |
1 | use b;
  | ^^^^^^
  = note: files cannot import each other in a cycle
"
        );
    }

    #[test]
    fn import_errors_are_located_at_the_use() {
        let mut host = memory(&[(
            "main.qv",
            "use missing;\nuse std::missing;\nuse also::missing;\n",
        )]);
        let (program, report) = load_main(&mut host);
        assert!(program.is_none());
        let errors: Vec<(&str, &str)> = report
            .diagnostics
            .iter()
            .map(|d| (d.message.as_str(), report.files.slice(d.span.unwrap())))
            .collect();
        assert_eq!(
            errors,
            [
                ("cannot read `missing.qv`", "use missing;"),
                (
                    "the standard library has no module `std::missing`",
                    "use std::missing;"
                ),
                ("cannot read `also/missing.qv`", "use also::missing;"),
            ]
        );
        // The library is not among the project's files.
        assert_eq!(host.read, ["missing.qv", "also/missing.qv"]);
    }

    #[test]
    fn only_paths_inside_std_are_reserved() {
        let mut host = memory(&[
            (
                "main.qv",
                "use std;
use std::std;
room m {}
",
            ),
            (
                "std.qv",
                "room s {}
",
            ),
            (
                "std/std.qv",
                "room t {}
",
            ),
        ]);
        let (program, report) = load_main(&mut host);
        assert!(program.is_none());
        let errors: Vec<(&str, &str)> = report
            .diagnostics
            .iter()
            .map(|d| (d.message.as_str(), report.files.slice(d.span.unwrap())))
            .collect();
        assert_eq!(
            errors,
            [(
                "the standard library has no module `std::std`",
                "use std::std;"
            )]
        );
        assert_eq!(host.read, ["std.qv"]);

        let mut host = memory(&[
            (
                "main.qv",
                "use std;
room m {}
",
            ),
            (
                "std.qv",
                "room s {}
",
            ),
        ]);
        let (program, report) = load_main(&mut host);
        assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
        assert_eq!(names(&program.unwrap()), ["s", "m"]);
    }

    #[test]
    fn the_library_is_imported_where_first_used() {
        let mut host = memory(&[
            (
                "main.qv",
                "use other;\nroom m {}\nuse std::verbs::look;\nuse std::verbs::look;\n",
            ),
            ("other.qv", "room o {}\nuse std::verbs::look;\n"),
            // A project's own file does not take a module's place, and is
            // not the same file.
            ("std/verbs/look.qv", "room s {}\n"),
        ]);
        let (loaded, report) = load_identities(&mut host);
        assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
        let program = loaded.unwrap().program;
        assert_eq!(names(&program), ["o", "look", "m"]);
        let Item::Verb(look) = &program.items[1] else {
            panic!("not a verb");
        };
        let file = report.files.file_of(look.name.span).unwrap();
        assert_eq!(report.files.file(file).name(), "std/verbs/look.qv");
        assert_eq!(host.read, ["other.qv"]);
    }

    #[test]
    fn a_main_file_is_not_a_built_in_one_with_the_same_path() {
        let text = b"use std::verbs::look;\nroom m {}\n";
        let main = Main {
            name: "look.qv",
            identity: PathBuf::from("std/verbs/look.qv"),
            bytes: text,
        };
        let (loaded, report) = load(main, &mut memory(&[]));
        assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
        assert_eq!(names(&loaded.unwrap().program), ["look", "m"]);
    }

    #[test]
    fn a_library_trait_is_not_reopened() {
        // Wherever the import is.
        for (main, other) in [
            (
                "use std::traits::described;\ntrait Described {}\n",
                "room o {}\n",
            ),
            (
                "trait Described {}\nuse std::traits::described;\n",
                "room o {}\n",
            ),
            (
                "use other;\ntrait Described {}\n",
                "use std::traits::described;\n",
            ),
        ] {
            let mut host = memory(&[("main.qv", main), ("other.qv", other)]);
            let (program, report) = load_main(&mut host);
            assert!(program.is_none(), "{main}");
            assert_eq!(report.diagnostics.len(), 1, "{main}");
            let found = &report.diagnostics[0];
            assert_eq!(
                found.message,
                "the standard library already has a trait `Described`"
            );
            let place = |span: Span| {
                let file = report.files.file(report.files.file_of(span).unwrap());
                (file.name().to_string(), report.files.slice(span))
            };
            let at = ("main.qv".to_string(), "Described");
            assert_eq!(place(found.span.unwrap()), at);
            let first = found.notes[0].span.unwrap();
            let at = ("std/traits/described.qv".to_string(), "Described");
            assert_eq!(place(first), at);
        }
    }

    #[test]
    fn other_traits_can_be_declared_and_reopened() {
        for main in [
            // One that has the library's, and is reopened.
            "use std::traits::described;\ntrait MyDescribed : Described {}\ntrait MyDescribed {}\n",
            // One with the name of a library trait that is not imported.
            "use std::verbs::examine;\ntrait Described {}\ntrait Described {}\n",
        ] {
            let (program, report) = load_main(&mut memory(&[("main.qv", main)]));
            assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
            assert!(program.is_some());
        }
    }

    #[test]
    fn a_missing_module_lists_those_there_are() {
        let mut host = memory(&[("main.qv", "use std::verbs;\n")]);
        let (program, report) = load_main(&mut host);
        assert!(program.is_none());
        let rendered = rendered(&report);
        let (error, modules) = rendered.split_once("  = note: ").unwrap();
        assert_eq!(
            error,
            "\
error: the standard library has no module `std::verbs`
 --> main.qv:1:1
  |
1 | use std::verbs;
  | ^^^^^^^^^^^^^^^
"
        );
        assert!(modules.starts_with("its modules are: `std::"), "{modules}");
        assert!(modules.contains(", `std::verbs::look`"), "{modules}");
    }

    /// A chain of imports `main.qv`, `f1.qv`, ..., `f{depth}.qv`, each
    /// declaring a room after its import.
    fn chain(depth: usize) -> Memory {
        let mut files = vec![("main.qv".to_string(), "use f1;\nroom m {}\n".to_string())];
        for level in 1..=depth {
            let text = if level < depth {
                format!("use f{};\nroom r{level} {{}}\n", level + 1)
            } else {
                format!("room r{level} {{}}\n")
            };
            files.push((format!("f{level}.qv"), text));
        }
        Memory {
            files: files
                .into_iter()
                .map(|(name, text)| (name, text.into_bytes()))
                .collect(),
            aliases: Vec::new(),
            read: Vec::new(),
        }
    }

    #[test]
    fn imports_can_be_nested_to_the_maximum_depth() {
        let mut host = chain(MAX_IMPORT_DEPTH);
        let (program, report) = load_main(&mut host);
        assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
        let names = names(&program.unwrap()).len();
        assert_eq!(names, MAX_IMPORT_DEPTH + 1);
    }

    #[test]
    fn imports_nested_beyond_the_maximum_depth_are_errors() {
        let mut host = chain(MAX_IMPORT_DEPTH + 1);
        let (program, report) = load_main(&mut host);
        assert!(program.is_none());
        let [error] = &report.diagnostics[..] else {
            panic!("{}", rendered(&report));
        };
        let deepest = format!("f{}.qv", MAX_IMPORT_DEPTH + 1);
        assert_eq!(error.message, format!("`{deepest}` is imported too deeply"));
        let span = error.span.unwrap();
        assert_eq!(
            report.files.slice(span),
            format!("use f{};", MAX_IMPORT_DEPTH + 1)
        );
        let (file, _) = report.files.resolve(span).unwrap();
        assert_eq!(file.name(), format!("f{MAX_IMPORT_DEPTH}.qv"));
        // The file beyond the limit is read, to find whether it is already
        // loaded, but not loaded.
        assert_eq!(report.files.files().count(), MAX_IMPORT_DEPTH + 1);
    }

    #[test]
    fn the_depth_limit_does_not_hide_cycles_or_loaded_files() {
        // The deepest file imports the main file, which is circular, and a
        // file the main file has loaded, which adds nothing.
        let mut host = chain(MAX_IMPORT_DEPTH);
        host.files[0].1 = b"use done;\nuse f1;\nroom m {}\n".to_vec();
        host.files.last_mut().unwrap().1 = b"use main;\nuse done;\nroom deepest {}\n".to_vec();
        host.files
            .push(("done.qv".to_string(), b"room done {}\n".to_vec()));
        let (program, report) = load_main(&mut host);
        assert!(program.is_none());
        let messages: Vec<&str> = report
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert_eq!(messages, ["circular import of `main.qv`"]);
    }

    #[test]
    fn errors_in_imported_files_are_located_there() {
        for (text, location) in [
            ("room a {\n  # }\n", "a.qv:2:3"),
            ("room a {\n  x }\n", "a.qv:2:5"),
            ("room a {}\nroom b { area c {} }\n", "a.qv:2:15"),
        ] {
            let mut host = memory(&[("main.qv", "room m {}\nuse a;\n"), ("a.qv", text)]);
            let (program, report) = load_main(&mut host);
            assert!(program.is_none());
            let shown = rendered(&report);
            assert!(shown.contains(&format!("--> {location}\n")), "{shown}");
        }
    }

    #[test]
    fn invalid_utf8_in_an_imported_file_is_located_there() {
        let mut host = memory(&[("main.qv", "use a;\nroom m {}\n")]);
        host.files
            .push(("a.qv".to_string(), b"room a {}\n// \xFF\n".to_vec()));
        let (program, report) = load_main(&mut host);
        assert!(program.is_none());
        assert_eq!(
            rendered(&report),
            "\
error: source is not valid UTF-8
 --> a.qv:2:4
  |
2 | // 
  |    ^ invalid byte sequence starts here
"
        );
    }

    #[test]
    fn imported_files_can_import_others_after_errors_elsewhere() {
        // A missing file does not stop the rest of the program loading, so
        // that every error is reported.
        let mut host = memory(&[
            ("main.qv", "use missing;\nuse a;\n"),
            ("a.qv", "room a { # }\n"),
        ]);
        let (_, report) = load_main(&mut host);
        let messages: Vec<&str> = report
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert_eq!(
            messages,
            ["cannot read `missing.qv`", "unexpected character `#`"]
        );
    }

    #[test]
    fn use_paths_are_parsed() {
        let mut host = memory(&[("main.qv", "use a::b2::_c;\n"), ("a/b2/_c.qv", "")]);
        let (program, report) = load_main(&mut host);
        assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
        assert!(program.unwrap().items.is_empty());
        for (text, message) in [
            ("use;", "expected a file name, found `;`"),
            ("use a::;", "expected a file or directory name, found `;`"),
            ("use a b;", "expected `::` or `;`, found `b`"),
            ("use a:b;", "expected `::` or `;`, found `:`"),
            (
                "use true;",
                "`true` is reserved and cannot be used as a name",
            ),
            (
                "area x { use a; }",
                "`use` is only allowed at the top level of a file",
            ),
            (
                "room x { use a; }",
                "`use` is only allowed at the top level of a file",
            ),
            ("import \"a.qv\";", "`import` is not a Questive declaration"),
        ] {
            let mut host = memory(&[("main.qv", text)]);
            let (_, report) = load_main(&mut host);
            let messages: Vec<&str> = report
                .diagnostics
                .iter()
                .map(|d| d.message.as_str())
                .collect();
            assert_eq!(messages, [message], "{text}");
        }
    }

    /// Checks `main.qv` with `world.qv` beside it, and returns the
    /// rendered diagnostics.
    fn check_with_world(main: &str, world: &str) -> String {
        let mut host = memory(&[("main.qv", main), ("world.qv", world)]);
        let (program, mut report) = load_main(&mut host);
        let mut read = |_, _: &str| Err(io::Error::from(io::ErrorKind::NotFound));
        let (_, diagnostics) = crate::check::check(&program.unwrap(), &mut read);
        report.diagnostics.extend(diagnostics);
        rendered(&report)
    }

    #[test]
    fn bindings_are_visible_after_the_import_that_declares_them() {
        let world = "var $count = 0;\n";
        let after =
            "object ego { location = r; }\nuse world;\nroom r { on enter { $count += 1; } }\n";
        assert_eq!(check_with_world(after, world), "");
        let before =
            "object ego { location = r; }\nroom r { on enter { $count += 1; } }\nuse world;\n";
        assert_eq!(
            check_with_world(before, world),
            "\
error: cannot find variable `$count`
 --> main.qv:2:21
  |
2 | room r { on enter { $count += 1; } }
  |                     ^^^^^^
note: `$count` is declared later, here
 --> world.qv:1:5
  |
1 | var $count = 0;
  |     ^^^^^^
  = note: a variable can only be used after its declaration
"
        );
    }

    #[test]
    fn a_room_property_named_use_is_not_an_import() {
        let mut host = memory(&[("main.qv", "room x { use = 1; }")]);
        let (program, report) = load_main(&mut host);
        assert!(report.diagnostics.is_empty(), "{}", rendered(&report));
        let program = program.unwrap();
        let Item::Room(room) = &program.items[0] else {
            panic!("expected a room");
        };
        assert_eq!(room.properties[0].name.name, "use");
    }
}
