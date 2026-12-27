# Questive design

Status: initial design; not a frozen language specification.

## Purpose

Questive is an object-oriented language and toolchain for creating parser-driven graphical adventure games for classic interpreters. It takes inspiration from Inform 6's world model and standard library, and Sierra's AGI and SCI games.

Authors should describe a world of interacting objects rather than manually allocating interpreter variables, flags, and resource numbers or repeatedly implementing common adventure mechanics.

The motivating games are Uncle Fatty (originally implemented in Inform 6 for the Z-machine) and Arizona Fish Story. Questive is an independent, reusable toolchain, not a game-specific framework.

## Project identity

- Language and project: Questive
- Compiler: `qvc`
- Source extension: `.qv`
- Implementation: Rust
- Repository: `questive-tools/questive`
- Future website: `questive.wdlabs.com`

The website is not a prerequisite for compiler development. Manifest naming and CLI syntax remain provisional.

## Goals

- Declarative rooms, objects, actors, properties, traits, and relationships.
- Reusable standard-library behavior, with game-specific overrides.
- Text grammar and object-aware action dispatch.
- First-class graphics, animation, movement, and spatial interaction.
- Stock interpreter compatibility, including original DOS interpreters and real vintage hardware.
- Compile-time resolution and optimization wherever practical.
- Symbolic resource and runtime-state allocation, with useful diagnostics.
- Command-line-first, reproducible builds on modern development systems.
- Engine-independent language concepts where sensible, with explicit target capabilities and low-level escape hatches.

## Scope and non-goals

The MVP targets AGI 2 and demonstrates a small playable adventure on an original interpreter. AGI 3 and additional platform profiles follow. SCI0 is a possible longer-term backend, explicitly outside the MVP.

The project focuses on typed commands as the primary means of interacting with the world. Mouse or joystick movement, menus, and other auxiliary input are compatible with this goal. Point-and-click adventure authoring is out of scope.

Questive is not a universal adventure engine, a replacement interpreter, or an attempt to guarantee source compatibility between AGI and SCI. It does not aim to implement the entire Inform parser on AGI or automatically translate Inform 6 games.

## Source conventions

Questive uses a single variable sigil: `$`. Local variables, global variables, and parameters use it regardless of type, scope, lifetime, or target storage representation. Boolean variables have no special flag sigil; future collections retain the same sigil when indexed. Named world objects, properties, methods, functions, types, and resource identifiers are not sigil-prefixed.

Source uses four spaces for indentation, not tabs. Whitespace and line breaks are not syntactically significant outside constructs such as literals and line comments. Braces delimit blocks; statements that require terminators use explicit semicolons. There is no automatic semicolon insertion.

- Variables and parameters: `$snake_case`.
- Named objects, rooms, areas, properties, functions, methods, actions, and resources: `snake_case`.
- Traits and types: `PascalCase`.

The formatter [`qvfmt`](qvfmt.md) applies the layout conventions; the compiler accepts any valid layout and does not diagnose stylistic deviations. Whether a future linter checks the naming conventions remains open.

### Source encoding and text repertoire

Questive source files use UTF-8; invalid UTF-8 is a source-located compilation error. An optional UTF-8 byte-order mark at the beginning of a file is ignored. Both LF and CRLF line endings are accepted. M1 identifiers are restricted to ASCII, with the exact identifier grammar determined by the lexer specification; comments may contain any valid Unicode text. Diagnostic columns count Unicode scalar values rather than UTF-8 bytes (internal source spans may use byte offsets). For invalid UTF-8, report the position of the first invalid sequence using the valid prefix to determine its line and column.

The frontend and engine-independent semantic representation retain strings as Unicode text; target-native encoding belongs to target-specific lowering or serialization.

M1 supports printable ASCII (U+0020 through U+007E) in emitted message strings, except that the AGI 2 target rejects `%` (see [Percent signs on AGI 2](#percent-signs-on-agi-2)). Characters outside the supported repertoire must produce source-located compilation errors rather than silent substitution, transliteration, or truncation. This is a limitation of the initial implementation, not a permanent restriction on Questive strings. This output repertoire is not the same as the set of characters expressible in M1 source string literals. Double quotes delimit string literals and cannot appear in their contents yet. M1 reserved backslash for future escape syntax. Since #52, a string literal can show the values of bindings, and `\$` and `\\` write a dollar sign and a backslash; any other backslash is still a source-located error (see [String interpolation](#string-interpolation)). Other escapes, including one for a double quote, and additional control characters remain open decisions.

Extended native character mapping (including CP437), interpreter/display-context compatibility testing, and distinct diagnostics for unrepresentable characters versus potentially unreliable rendering are post-MVP work tracked in #9.

### Integer literals

Accepted for M2 (#23), for `ego`'s starting position: an integer literal is a sequence of decimal digits, such as `0`, `80` or `140`. It has no sign, so negative numbers cannot be written yet. Only `0` itself may start with `0`: a leading zero, as in `080`, is an error, keeping that form open for other number bases. A literal may not run straight into a name, so `12abc` is an error.

A literal is kept exactly as written, however large, until it is used; its meaning and range are set by that use and by the target, as for `ego`'s coordinates on AGI. A value outside the range is a source-located error, never replaced by another value. M4 gives integers a type and arithmetic (see [Values and expressions](#values-and-expressions)).

### Values and expressions

Accepted for M4 (#37):

- **Types.** There are two types, integers and booleans, and they are distinct. `true` and `false` are the boolean literals. There are no type annotations yet: a binding's type is fixed by its initializer. There are no implicit conversions and no truthiness: an integer where a boolean is required, or a boolean where an integer is required, is a source-located error.
- **Reserved words.** Other keywords are recognized by their position, but `true`, `false` and `with` are reserved everywhere: they cannot name an object, room, resource, property, event or function, and using one as a name is a source-located error. `$true`, `$false` and `$with` are ordinary variable names, because the sigil makes them unambiguous.
- **Integers.** The language does not prescribe a representation or a bit width; the target does. On AGI, integers are the interpreter's unsigned 8-bit values, 0 to 255. A later SCI target is expected to use 16-bit values, with the same source syntax. Literals stay exact until the target checks them, and every compile-time-known value (see below), such as `200 + 100` or a literal divisor of zero, is checked too: if it is outside the target's range, or divides by zero, it is a source-located error. There are no negative literals and no unary minus.
- **Compile-time-known values.** Exactly these expressions are compile-time known: integer and boolean literals; uses of a `let` binding whose initializer is compile-time known; and an operator applied to compile-time-known operands, except that `false && B` and `true || B` are known whatever `B` is, because `B` is not evaluated. Parentheses do not change whether an expression is known. Nothing else is: a `var` binding is never compile-time known, even where its value could be proved, so `var $a = 255; var $b = $a + 1;` is valid and wraps at run time on AGI, while `let $a = 255; var $b = $a + 1;` is a compile-time range error. Compile-time-known values are worked out exactly, and only they are checked against the target's range or for a zero divisor at compile time. A compiler may prove more for optimization, for example to leave out a run-time division check, but that must never change which programs are accepted, or turn target-defined run-time arithmetic into a compile-time error.
- **Operators.** Arithmetic: `+`, `-`, `*`, `/` and `%`. Comparison: `==`, `!=`, `<`, `<=`, `>` and `>=`. Logic: `!`, `&&` and `||`. Parentheses group. Precedence and associativity are conventional, from highest to lowest: `!`; `*`, `/` and `%`; `+` and `-`; `<`, `<=`, `>` and `>=`; `==` and `!=`; `&&`; `||`. Binary operators associate to the left. `&&` and `||` evaluate left to right and stop as soon as the result is known.
- **Typing rules.** Arithmetic and ordering take integers. `==` and `!=` take two values of the same type. `!`, `&&`, `||` and conditions take booleans. An assignment's value must have the binding's type.
- **Overflow.** When run-time arithmetic leaves the target's range, the result is defined by the target, which must document it. AGI wraps modulo 256: `255 + 1` is 0 and `0 - 1` is 255.
- **Division by zero.** For `/` and `%`, and so for `/=` and `%=`, a zero divisor is an error, whatever the target's integer representation or overflow behaviour. A compile-time-known zero divisor, in an expression that is evaluated, is a source-located compile-time error. A divisor that is known not to be zero needs no check. Otherwise, the generated code tests the divisor before dividing; if it is zero, the game shows `Questive runtime error: division by zero.` and quits cleanly through the interpreter's normal quit, never by letting the CPU's divide-error interrupt crash the interpreter. `/` and `%` may share the message and the code that handles it. Checks and constant folding keep the evaluation order: in `if $divisor != 0 && $score / $divisor > 5 { ... }`, the division is not evaluated when `$divisor` is zero, so it is not a compile-time error either. Only `&&` and `||` exempt an operand this way: statements are always checked, even in a branch that can never run, such as `if false { ... }`. Compile-time-known values outside the target's range are found the same way. There is no syntax for handling the error.

Functions, their parameters and return types are not part of this decision.

### Conditionals

Accepted for M4 (#37): `if` takes a boolean condition without parentheses, and braces around each branch are required. `else if` and `else` are optional:

```text
if $visits == 1 {
    print("You are on a sandy beach on Gull Island.");
} else if $visits < 5 {
    print("The beach again.");
} else {
    print("Your favourite beach.");
}
```

Parentheses in a condition are ordinary grouping, so `if ($visits == 1) { ... }` is also valid.

## Bindings and lexical scope

Variables must be explicitly declared before use. `var` declares a mutable binding; `let` declares an immutable binding. An immutable binding may have a runtime-computed value; it need not be a compile-time constant. The compiler may fold constant expressions and eliminate unnecessary storage. A separate named-constant mechanism, if needed, remains open.

```text
let $bonus = 5;
var $score = 0;

{
    var $score = 10;
    $score += $bonus;
}

$score += $bonus;
```

Bindings are lexically scoped, following Perl and Rust in spirit. Nested scopes may shadow outer bindings. Redeclaring a binding in the same scope is an error, regardless of whether either declaration uses `let` or `var`. Assigning to an immutable binding or using an undeclared variable is an error. A binding is not visible before its declaration, even in an earlier handler or fragment of a reopened named scope.

Accepted for M4 (#37), as a first step:

- Every `var` and `let` declaration has an initializer, which fixes the binding's type.
- Declarations are game-global, at the top level of a source file, or directly in a room. Handlers and conditional blocks may read and assign the bindings they can see, but cannot declare their own, and a room binding cannot have the name of a global binding visible at its declaration. Different rooms may declare bindings with the same name. M5 adds local declarations and shadowing, which lift both restrictions (see below), and M6 adds area bindings (see [Areas and runtime lifetime](#areas-and-runtime-lifetime)).
- An initializer may refer only to bindings declared before it that it can see. A `var` initializer may use earlier `var` and `let` bindings; a `let` initializer may use only earlier `let` bindings. So `let $a = 1; var $b = $a + 1;` and `let $a = 1; let $b = $a + 1;` are valid, and `var $a = 1; let $b = $a + 1;` is an error. This does not make `let` a compile-time constant: run-time values for immutable bindings remain possible later. M5 lifts this restriction (see below).
- Assignment uses `=`, and the compound assignments `+=`, `-=`, `*=`, `/=` and `%=`, which have the typing and division rules of their operators.
- Global bindings are initialized in declaration order when a game starts or restarts. Room bindings are initialized in declaration order on every entry to their room, including self-transitions, before its `on enter` runs (see [Room bindings](#room-bindings)). Restoring a saved game restores the saved values, without initializing anything or running `on enter`.

Accepted for M5 (#49), lexical scoping and shadowing:

- **Local declarations.** `var` and `let` may also be declared in a handler and in any block of statements: the blocks of `if`, `else if` and `else`, and standalone blocks. A local binding is visible from the end of its declaration to the end of the block that contains it.
- **Standalone blocks.** A bare `{ ... }` is a statement inside handlers and other statement blocks. It introduces a lexical scope, so authors can delimit a local binding's lifetime explicitly, as in the example above.
- **Shadowing.** A binding may shadow a binding of the same name in an enclosing scope: a room binding may shadow a global, and a local may shadow a room or global binding or one in an enclosing block. Shadowing bindings are distinct lexical identities, and may differ in type and mutability: an integer may be shadowed by a boolean, or a `var` by a `let`. Where the shadowing binding's scope ends, the name refers to the outer binding again, with its value unchanged unless it was assigned through another visible name. Intentional shadowing is silent: there are no shadowing warnings, and M5 introduces no warning subsystem. An unused-binding warning may be considered later.
- **Same-scope redeclaration** remains an error, whether either declaration uses `var` or `let`. Questive does not follow Rust in allowing a block to declare a name again.
- **Initializers that name the shadowed binding.** An initializer is resolved in the environment before its binding is introduced. With an outer `var $score = 10;`, an inner `var $score = $score + 1;` initializes the inner binding to 11 and leaves the outer one unchanged. If no outer binding of that name is visible, the reference is an undeclared-variable error.
- **Run-time-computed immutable bindings.** In every scope, global, room and local, a `let` initializer may use any visible earlier `var` or `let` binding, as this section's opening paragraph intends. `let` means immutable, not compile-time constant. An initializer is evaluated once, when its binding is initialized, and the binding keeps the result: it is a snapshot, not an alias or a continuously evaluated expression. After `var $a = 10; let $b = $a + 1;`, `$b` is 11, and stays 11 if `$a` is later assigned 20. The [compile-time-known rules](#values-and-expressions) are unchanged: a `let` is compile-time known only if its initializer is. A run-time-computed `let` needs storage for its lifetime, like a `var`; assigning to it is a semantic error.
- **Declaration order in rooms.** Room bindings follow the same declaration-order rules as other scopes: a room binding may shadow a global, but a declaration or handler before it in the room still refers to the global. Lexical visibility is independent of run-time initialization order. In

  ```text
  var $score = 10;
  room beach {
      on enter {
          $score += 1;
      }
      var $score = 20;
  }
  ```

  the handler increments the global `$score`, even though the room's `$score` is initialized before the handler runs. This matters for reopened named scopes too.
- **Lifetime.** Handler locals live for each invocation of their handler, and block locals for each execution of their block: a local is initialized afresh every time its declaration is reached.

Scope and storage lifetime are distinct. Global bindings live for the game; area bindings live for each entry into their area; room bindings live for each entry into their room; parameters and function or event-handler locals live for their invocation; block locals live for each execution of their block. The backend may reuse storage when lifetimes or liveness do not overlap. For M4, the AGI backend's allocator is conservative and deterministic. It also allocates the temporary values needed to evaluate expressions, reusing them only where that is safe. It keeps all of these apart from the slots the interpreter reserves, the compiler's own bookkeeping and live bindings, and reports a source-located error when it runs out. AGI's globally allocated variables and flags must not dictate the language's lexical semantics. Recursion and escaping closures need not be supported by the initial AGI backend.

## Areas and runtime lifetime

An area is a named lexical scope shared by multiple rooms. Areas may be nested. Area bindings are initialized upon entering the area, retained during transitions within it, and discarded upon leaving it. Reentry initializes them again. Persistent state belongs in an enclosing scope whose lifetime covers the required transitions, or in game-global state.

```text
var $island_discovered = false;

area island {
    var $tide_level = 0;

    room beach {
        // ...
    }

    area caves {
        var $torch_remaining = 100;

        room cave_entrance {
            // ...
        }

        room underground_lake {
            // ...
        }
    }
}
```

Moving between cave rooms preserves both island and cave bindings. Moving from a cave to the beach discards cave bindings but retains island bindings. Returning to the caves initializes their bindings again. Moving out of the island discards both scopes. The active area chain is determined by the current room; transitions retain common ancestors, exit scopes from inner to outer, and enter new scopes from outer to inner.

Area reentry resets area bindings, not necessarily every world object associated with the area.

Accepted for M6 (#74):

- **Contents.** An area may contain `var` and `let` bindings, rooms, nested areas, and `on enter` and `on exit` handlers. Areas may appear at the top level and inside other areas. Objects, pictures and views stay top-level declarations: declaring them in an area is not supported yet. Area handlers follow the existing rules for handlers: they can read and assign the bindings visible to them, and declare locals and blocks of their own. As for rooms, each declaration of an area has at most one `on enter` and one `on exit` handler, and a second one is a source-located error. Since M7, each fragment of a reopened area can add handlers of its own (see [Open named declarations](#open-named-declarations)).
- **Declaration order.** The M5 rules apply throughout the area chain, including nested areas. A room, nested area or handler sees the bindings of its enclosing areas declared before it, and the globals. A room, nested area or handler declared before an area binding cannot see that binding; if an earlier enclosing binding of the same name is visible, the name refers to it. An area binding may shadow a global or an enclosing area's binding, and room, handler and block bindings may shadow area bindings. Redeclaring a name in the same area is an error.
- **Room names.** Rooms keep one game-wide namespace, wherever they are declared, and an exit names a room in another area by its bare name, as in `east = cave_entrance;`. Areas are lexical and lifetime scopes, not namespaces for world entities.
- **Area names.** An area's name is unique in the game, and shares the namespace of the other named world declarations. Declaring an area twice was a source-located error in M6, saying that reopening areas is not supported yet. M7 makes areas [open declarations](#open-named-declarations), so each declaration of the name adds to the same area.
- **Empty areas and top-level rooms.** Rooms outside every area are valid, with only the globals around them. An area with no rooms in it or in its nested areas is valid, and is never active. Empty areas and unreachable rooms may later be reported by warnings or linting, but are not errors, and M6 needs no warning subsystem.
- **Initializers.** An area binding's initializer may refer to earlier visible globals, bindings of enclosing areas and earlier bindings of the same area. It cannot refer to sibling or nested scopes, including the room being left, as none of them is in scope. It is evaluated on each entry to the area, when the lifecycle below reaches that area, and a run-time-computed `let` keeps its value as a snapshot, as M5 describes.
- **Start, restart and restore.** At the start of a game and on restart, the whole area chain of the starting room is entered, as in steps 3 to 7 below: the bindings of every area in the chain are initialized, outermost to innermost, the starting room's `on draw` runs and the room is shown, each area's `on enter` runs, outermost to innermost, and then the starting room's bindings are initialized and its `on enter` runs. Restoring a saved game initializes nothing and runs no handlers.

A transition between rooms computes the common prefix of the source and destination area chains, then:

1. Each area being left runs its `on exit` handler, innermost to outermost, while the old room is still displayed. The handler can use the area's own bindings, which are still live, and the enclosing bindings it can see. The area's bindings end when its handler completes.
2. The target performs the room change.
3. Each newly entered area, outermost to innermost, initializes its bindings.
4. The destination room's `on draw` handler runs, if it has one, once for this entry, and chooses the picture the room is shown with (see [Choosing a room's picture](#choosing-a-rooms-picture)).
5. The target shows the destination room, with its picture and `ego`.
6. Each newly entered area, outermost to innermost, runs its `on enter` handler.
7. The destination room initializes its bindings and then runs its `on enter` handler.

Each step sees the effects of the steps before it. Assignments made by an exit handler are visible to the later exit handlers and to the destination's initializers and handlers. Assignments made by `on draw` are visible to the areas' `on enter` handlers and to the room's initializers and `on enter`, and assignments made by an outer area's `on enter` are visible to the handlers of the areas entered after it and to the room's initializers and handlers. An area's initializers run before any `on enter` of the transition: if the island's `var $supplies = 5;` is increased by 2 in the island's `on enter`, a caves area entered in the same transition with `let $initial_supplies = $supplies;` takes the value 5, and the caves' `on enter` sees `$supplies` as 7.

Accepted for M6.5 (#86): steps 3 and 6 were one step in M6, in which each area initialized its bindings and ran its `on enter` before the next area was initialized, so `$initial_supplies` took the value 7. M6.5 initializes every newly entered area first, so that `on draw` sees the bindings of the areas being entered with their values for this visit, rather than values left over from an earlier one.

Common ancestors keep their bindings and run neither handler. Transitions between rooms with identical enclosing area chains, including self-transitions, run no area handlers; moving from a room in `island` to one in `island`'s nested `caves` still enters `caves`. Start and restart run only the entry steps, and restore runs none. An area's `on enter` runs before the room's, so on targets where a message is modal, such as AGI, a message printed by an area's `on enter` is dismissed before the room's own `on enter` shows anything. M6 adds no room exit handlers and no statement to change rooms.

### Room bindings

Accepted (#27): room-scoped binding lifetimes and self-transition semantics.

A room is the innermost re-enterable world scope. Bindings declared directly in a room (both `var` and `let`) are initialized afresh on each entry, retained while the player remains in that room, and discarded on exit. Initialization occurs on initial game entry as well as subsequent entries, after any newly entered enclosing area scopes have been initialized and their `on enter` handlers have run (see the [transition lifecycle](#areas-and-runtime-lifetime) accepted for M6), and before the room's `on enter` handler runs. This lifetime does not alter lexical visibility or declaration-before-use rules.

```text
area island {
    var $visits = 0;

    room beach {
        var $attempts = 1;

        on enter {
            $visits += 1;
            $attempts += 1;
        }
    }

    room harbor {
        var $attempts = 1;
    }
}
```

Moving from beach to harbor discards beach's bindings and initializes harbor's bindings while preserving the island's bindings. Returning to beach initializes its `$attempts` to 1 again, so its `on enter` handler increments it to 2 on every visit. In contrast, `$visits` accumulates across beach entries within the same island visit. The two `$attempts` declarations are distinct lexical bindings.

An explicit transition from a room to itself counts as leaving and reentering that room: discard its old bindings, initialize new ones, and run its ordinary entry handler. All enclosing areas remain active and retain their bindings, since the area chain is unchanged. Merely remaining in a room, executing another interpreter cycle, or redrawing its picture is not a transition and does not reset bindings.

This also applies to an edge-triggered transition back into the same room, such as a repeating desert or maze screen: each crossing represents a new room visit, even when the picture and room identity are unchanged. Room bindings reset, while enclosing area bindings and persistent properties can retain state such as the number of screens traversed. The room-transition design in M2 (#23) must preserve this distinction between an actual self-transition and a redraw or repositioning without a transition, even though binding support itself comes later.

Room bindings are distinct from room properties. Reentry resets lexical bindings, not the room's identity or persistent world state. A mutable room property, where supported, can retain its value across visits; state that must outlive a room visit may also be held in an enclosing area or global binding. The property declaration, mutation and initialization model remains subject to further design.

### Storage and saved games

Sibling area lifetimes and separate room-visit lifetimes do not overlap during ordinary room transitions, allowing the AGI backend to overlay physical variable and flag storage where safe. A conservative allocator can initially reserve separate slots without changing language semantics.

Restoring a saved game must restore the saved active area and room scopes and their binding values rather than treating restoration as ordinary entry or rerunning entry initialization. Restarting a game initializes fresh scopes as on a new game. Beyond the initialization order and area transition lifecycle above, escaping references, and the lifetime of objects or properties carried between areas require further design.

These are language lifetime semantics for future binding support, not a requirement to implement bindings in M2 (#23) or a change to the existing feature freeze.

Accepted for M5 (#49): the AGI backend allocates bindings conservatively and deterministically by lexical lifetime, without liveness analysis or spilling. Globals live for the game, room bindings for the current visit, handler locals for the invocation, block locals for each execution of their block, and temporaries only while needed. Slots are reused between sibling scopes whose lifetimes do not overlap, and after a block ends. A shadowed outer binding keeps its value and its storage while its own lifetime continues: shadowing it does not make it dead. Locals, live temporaries and live conditional bookkeeping are kept apart from each other and from the slots the interpreter and the backend reserve, and running out is a source-located error. A saved game may physically hold stale values in slots that locals used, but they must never be observable as live bindings: saving and restoring happen between handler invocations, and every later local declaration initializes its binding afresh.

Accepted for M6 (#74): the AGI backend may give every area binding storage of its own for the game, without overlaying sibling areas, which remains an allowed optimization. Allocation stays deterministic, apart from the slots of live bindings, temporaries, interpreter-reserved slots and the backend's own bookkeeping, and running out is a source-located error. Any state the backend keeps to follow the active area chain must survive saving and restoring, be reset on restart, and stay apart from those slots too.

## Open named declarations

Named world declarations are open and additive. Reopening an area, room, object, or trait extends its existing definition, identity, and lexical scope rather than creating another instance or scope.

```text
area island {
    var $fishing_attempts = 0;

    room beach {
        picture = beach_picture;
    }
}

area island {
    room beach {
        on enter {
            $fishing_attempts += 1;
        }
    }

    room harbor {
        picture = harbor_picture;
    }
}
```

There is one island scope and one beach room. Duplicate bindings in a reopened scope are same-scope redeclarations and are errors. Conflicting properties or methods should be rejected rather than silently overwritten.

Reopening does not hoist bindings. Reversing the two fragments in the example makes the reference to `$fishing_attempts` invalid unless it resolves to a previously declared enclosing binding. Forward references to named world objects and rooms are allowed, enabling bidirectional exits. Forward references to functions, methods, and types are proposed but remain subject to detailed language design.

Accepted for M7 (#75):

- **What can be reopened.** Areas, rooms and objects are open declarations: each declaration of the same name is a *fragment* of one declaration. Pictures and views are resources and are not open, so declaring one twice is an error (see [Picture and view resources](#picture-and-view-resources)). Traits are open too (see [Traits and object state](#traits-and-object-state)). Declaring one name as two different kinds of declaration remains an error.
- **Where fragments go.** Every fragment of a room or area is in the same enclosing area as its first declaration: all at the top level, or all directly inside the same area. To add a room to `caves`, nested in `island`, another fragment writes `area island { area caves { room ... } }`. An area's rooms and nested areas are therefore decided by lexical nesting alone, and a fragment anywhere else is a source-located error that points to the first declaration. Objects stay top-level declarations, as in M6.
- **Effective declaration order.** A program's declarations are ordered as written, with each imported file's declarations placed where it is first imported (see [Explicit imports and source order](#explicit-imports-and-source-order)). The fragments of one declaration keep their places in that order: merging them gives the declaration one identity and one scope, but moves nothing.
- **Bindings.** The bindings of all of a scope's fragments form one scope. Redeclaring a name in a later fragment is a same-scope redeclaration, and an error. A binding is visible from its declaration onwards, in effective declaration order, so a fragment sees the bindings declared in earlier fragments of its scope, and not those of later ones. Each handler, and each interpolation in it, is resolved where it is declared. With a global `var $count = 10;`, in

  ```text
  area island {
      room beach {
          on enter {
              print("$count");
          }
      }
  }

  area island {
      var $count = 20;

      room beach {
          on enter {
              print("$count");
          }
      }
  }
  ```

  entering the beach prints `10`, then `20`.
- **Initialization.** A scope's bindings, from all of its fragments, are initialized in effective declaration order at the step of the [transition lifecycle](#areas-and-runtime-lifetime) where the scope's bindings are initialized, before any of its handlers for that step run. Reopening adds no second initialization step. With

  ```text
  room beach {
      var $visits = 0;

      on enter {
          $visits += 1;
      }
  }

  room beach {
      let $initial_visits = $visits;

      on enter {
          print("Initial: $initial_visits");
          print("Current: $visits");
      }
  }
  ```

  entering the beach prints `Initial: 0`, then `Current: 1`.
- **Handlers.** A room or area may have several handlers for the same event, one in each of its fragments, and all of them run, in effective declaration order, at the event's step of the lifecycle, unless one moves `ego` to a room, which ends the rest (see [Moving ego to a room](#moving-ego-to-a-room)). A second handler for the same event in one fragment remains a source-located error. Each handler has its own local scope, so two handlers can each declare `var $n`. Restoring a game still runs no handler. Overriding or extending a handler, rather than adding to it, is left to traits, for objects (see [Traits and object state](#traits-and-object-state)).
- **`on draw`.** Every `on draw` handler of a room runs before the room is shown, and the picture chosen when the last of them ends is the one displayed: a later handler's assignment wins, and a handler that assigns no picture leaves the choice as it was. The restrictions on what `on draw` can do apply to each handler (see [Choosing a room's picture](#choosing-a-rooms-picture)).
- **Properties.** A property, such as a room's `picture`, an exit, or an object's `view`, `x` or `y`, may be set in only one fragment. Setting it in another is a source-located error that points to the first, even if the value is the same. This differs from a picture assigned in `on draw`, which is a statement. Rules about which properties a declaration needs or which go together, such as `ego` needing a `location`, apply to the merged declaration, not to each fragment, so `ego`'s `x` and `y` may be set in different fragments.

## Explicit imports and source order

Source files are included through explicit imports, processed in source order. Imports establish the effective declaration order across files; filesystem enumeration must not determine semantics.

```text
use world::island;
use puzzles::fishing;
use puzzles::harbor;
```

If a puzzle references a binding declared in the world file, the world file must be imported first. Imports do not introduce implicit namespaces or permit forward references to bindings. Reopened declarations across files share the same named scope.

The frontend may collect symbolic world declarations before resolving references, but it must preserve effective source positions for lexical binding resolution. Runtime initialization must not be confused with compile-time visibility.

Accepted for M7 (#75):

- **Syntax.** `use foo::bar;` imports the file `foo/bar.qv`. `::` separates directories, `.qv` is implicit, and each component follows the rules for names. `use` is allowed only at the top level of a source file, anywhere among its declarations, and not inside an area, room or handler.
- **Resolution.** A `use` path is resolved relative to the directory of the main source file, the one passed to `qvc`, wherever the `use` is written: `use puzzles::fishing;` in `world/island.qv` imports `puzzles/fishing.qv` beside the main file, not `world/puzzles/fishing.qv`. Only the main file and the files it imports, directly or indirectly, are compiled: no directory is scanned, and there is no project manifest. A file that is missing or cannot be read is a source-located error at the `use`.
- **The standard library.** Paths starting with `std::` are reserved for the Questive [standard library](#the-standard-library) (M11), and a project's own files cannot take their place.
- **Order.** The first `use` of a file places the file's declarations at that point, so the effective declaration order is the order of a walk through the imports, depth first, in source order. After `let $stages = 4; use world::island;`, the island file can use `$stages`. In a diamond, where two files both import a third, the third file is placed at the first `use` that reaches it, and the second file sees its declarations.
- **Import once.** A later `use` of a file that has been processed completely adds nothing. A `use` of a file that is still being processed, because it is one of the files whose imports led to this `use`, the main file included, is a circular import: a source-located error that shows the chain of imports. `qvc` also limits how deeply imports nest, to 64 files below the main file; a `use` beyond that is a source-located error. The limit belongs to the compiler, not the language, and does not apply to a `use` of a file already loaded.
- **File identity.** A file is identified by its canonical path on the host, after following symbolic links, so two `use` paths that reach the same file import it once. Diagnostics name a file by the path of the first `use` that reached it, relative to the main file's directory, such as `world/caves.qv:12:5`. An error in an imported file need not show the imports that reached it. Diagnosing `use` paths whose case differs from the file's name, which only work on case-insensitive filesystems, and identifying files by hard links remain open.
- **Directories of symbolic links.** A resource's `file` path is resolved from the directory of the canonical path of the source file that declares it, and `use` paths from the directory of the canonical path of the main file. Because a file is processed only once, resolving from the directory a link was reached through would depend on which link was imported first.
- **No namespaces.** Imports do not introduce namespaces or qualified names. Every file contributes to the same game, and [open declarations](#open-named-declarations) in different files are fragments of the same declaration. Namespaces, imports inside areas and conditional imports are not planned.

## The player object

The canonical name of the player-controlled actor is `ego`, following Sierra terminology. It is a named world object, not a variable, so it has no sigil. Game authors should be able to customize its properties and behavior. On AGI, its graphical representation maps to animated object 0; that mapping belongs to the backend rather than the language's object identity model.

```text
view ego_view {
    file = "art/ego.agv";
}

object ego : Player {
    location = lakeside;
    view = ego_view;
    x = 80;
    y = 140;
}
```

Views are declared and referenced as described in [Picture and view resources](#picture-and-view-resources), and the starting position as described in [Starting position](#starting-position). The `Player` trait remains illustrative: `ego` cannot have traits yet (see [Traits and object state](#traits-and-object-state)).

The exact declaration mechanism, including whether `ego` is a predefined library symbol or a reserved identifier, remains open. A standard-library `Player` trait, which has an `Actor` trait, is the proposed model.

### Starting location

Accepted for M1 (#2): the game begins with `ego` in the room named by its `location` property, and entering that room runs its `on enter` handler. A game must declare `ego` with a `location` that names a room; a missing `ego`, a missing `location`, or a `location` that is not a room is a source-located compile-time error.

The M1 compiler accepts `object ego` without a trait, because traits are not implemented yet. This does not settle the declaration mechanism described above.

### Starting position

Accepted for M2 (#23): `ego`'s `x` and `y` properties give its position when the game starts. Each is an [integer literal](#integer-literals), and they are set together: giving one without the other is a source-located error. An `ego` with a `view` must have a starting position, so there is no hidden default; an `ego` without a view may have one or not.

The position applies only at the start of a game. On later entries to a room, `ego` arrives as described in [Moving between rooms](#moving-between-rooms). The coordinates are the target's, as is the range of valid values: on AGI, `x` is the column of ego's left edge and `y` the row of its bottom edge, on the 160 × 168 picture. The AGI target's checks are described in [agi-backend.md](agi-backend.md#ego).

### Moving between rooms

Accepted for M2 (#23): the player moves `ego` from room to room by walking it off the edges of the screen.

```text
room beach {
    picture = beach_picture;
    east = cove;
}

room cove {
    picture = cove_picture;
    west = beach;
}
```

- A room's `north`, `south`, `east` and `west` properties each name the room that `ego` goes to when it walks off that edge of the room. Each is optional, and may name the room itself or a room declared later. A value that is not a room, or a property set twice, is a source-located error.
- The directions name the edges of the room as the player sees it: `east` and `west` are its right and left edges, `south` the edge nearest the player, at the bottom of the screen, and `north` the far edge. On AGI, `north` is the horizon, above which `ego` cannot walk.
- Walking off an edge that has an exit is a transition to the named room: the room's picture is shown, `ego` is drawn, and the room's `on enter` handler runs, on every entry. M6.5 lets the room choose its picture first (see [Choosing a room's picture](#choosing-a-rooms-picture)). An exit to the room itself is a real transition, a new visit to the room, as [Room bindings](#room-bindings) requires. At an edge without an exit, `ego` stops.
- `ego` arrives at the opposite edge of the new room, keeping its position along the edge: leaving east two-thirds of the way down the screen arrives at the west edge, two-thirds of the way down. There is no syntax for arrival positions. If the arrival point is somewhere `ego` cannot stand, the target moves it to a nearby place where it can, which need not be the nearest. `qvc` does not check arrival points against the destination's picture: an author keeps the edges with exits clear.
- `ego`'s `x` and `y` give its position only when the game starts, never on a transition. Since M8.7, `ego.move_to` can give it one (see [Moving ego to a room](#moving-ego-to-a-room)).
- Only the player's walking triggers an exit. [`ego.move_to`](#moving-ego-to-a-room) moves `ego` to a room, but it does not take an exit, so an exit can only be taken if `ego` has a view. Exits are still valid without one, as they describe the world, and may be taken by other means later; `qvc` warns that the player cannot walk through them.

Still open: exits that do not follow an edge, such as doors, and exits that depend on the game's state. M8.7 adds a statement to change rooms, with an optional arrival position (see [Moving ego to a room](#moving-ego-to-a-room)). The AGI details are in [agi-backend.md](agi-backend.md#moving-between-rooms).

### Moving ego to a room

Accepted for #143, as a fourth single exception to the [feature freeze](#tutorial-driven-development-and-feature-freeze), like [Keyboard shortcuts](#keyboard-shortcuts) for #122, and not a wider lifting of it. A game can move `ego` to a room as the player acts, for example to step through a set of rooms with a key, each with a background of its own, or to travel somewhere when an object is taken:

```text
room dawn {
    picture = dawn_picture;

    // F2 steps through the three rooms, and ego stays where it is.
    on key(F2) {
        ego.move_to(noon);
    }
}

room noon {
    picture = noon_picture;

    on key(F2) {
        ego.move_to(dusk);
    }
}

room dusk {
    picture = dusk_picture;

    on key(F2) {
        ego.move_to(dawn);
    }

    // F3 starts the visit again, with ego by the boat.
    on key(F3) {
        ego.move_to(dusk, 40, 150);
    }
}
```

**The statement.**

- `ego.move_to(ROOM);` and `ego.move_to(ROOM, X, Y);` are statements, extending objects' `move_to` (see [Moving objects and testing where they are](#moving-objects-and-testing-where-they-are)) to `ego`. `ROOM` names a room, which may be declared later, in any area, and may be the room the player is in. `X` and `Y` are compile-time-known integers, as for an object's `move_to` and for `show`, and are given together or not at all. Anything else as `ROOM`, including `ego` or an object, a coordinate that is not a known integer, or another number of arguments, is a source-located error.
- It is allowed in `on key`, `on take` and `on drop`, the handlers that run when the player acts, and in [`on walk_end` and `on play_end`](#scripted-reactions). In `on draw`, `on enter` and `on exit`, which run as rooms change, it is a source-located error, so that rooms cannot send `ego` between them as they are entered or left. Moving `ego` as a room is entered, for example through a trapdoor, may be designed later.

**What it does.**

- **A transition.** Moving `ego` to a room is a transition to it, as walking off an edge with an exit to it is: the areas being left run their `on exit`, innermost first, while the room being left is still shown, and the destination is entered as the [transition lifecycle](#areas-and-runtime-lifetime) describes. Moving to the room the player is in is a self-transition, a new visit to it, as an exit to the room itself is: its bindings start again and its `on draw` and `on enter` run, and its areas run no handlers, as none is left or entered.
- **It ends the moment.** The handler stops at `ego.move_to`: the statements after it do not run, and neither does anything else the player did in the same moment, such as the same key's other handlers, other keys pressed with it, or a typed command. In `on take` and `on drop`, the command ends with the handler: a `default()` before `ego.move_to` has run, and one after it does not.
- **Arrival.** Without coordinates, `ego` keeps its position: it arrives where it is when the move happens, which is after the areas being left have run their `on exit`. Those handlers cannot move `ego`, but they can change its view, which keeps its position. With coordinates, it arrives at `X` and `Y`. Either way, if `ego` cannot stand there, the target moves it to a nearby place where it can, which need not be the nearest, as for an exit; `qvc` does not check arrival points against the destination's picture.
- **Checking the coordinates.** `ego` may arrive with any view it can have (see [Changing ego's view](#changing-egos-view)), and, as below, with any of that view's loops and cels, so `X` and `Y` are checked against every cel of every loop of every view `ego` can have: an arrival point must fit the widest and the tallest of them. This is stricter than the [starting position](#starting-position), which is checked against the cel `ego` is first drawn with, as a game always starts with it. A point that fits cel 0 of loop 0 but not a wider cel later in the loop is an error, whose notes name the cel that does not fit. The coordinates form needs `ego` to have a view; without one, it is a source-located error, as for an object.
- **Everything else stays,** as after walking off an edge. The player keeps the inventory. `ego` keeps its view, unless the destination's `on draw` chooses another. It keeps the loop it shows, so it faces the same way, and the cel, unless the view it arrives with has fewer loops or cels, when it shows loop 0 or cel 0, as `set_view` does. Whether `ego` is walking, and which way, is unchanged, and a walking `ego`'s animation starts again with the cel it has. These are the target's own rules for a room change; any difference between targets, or between interpreters for one target, is recorded in the target's documentation as a limitation.
- **Saving, restoring and restarting.** Nothing is particular to it: a game saved after a move is saved in the room `ego` moved to, and restoring runs no handlers.

**On AGI.** Implementation notes, to be confirmed while implementing, with tests of: a move on the same cycle as `ego` touches an edge without an exit; moves from object handlers in rooms in different nested areas, with `default()` before and after the move; alternating the two forms, self-transitions and exits; and saving, restoring and restarting after each. Position, facing, cel and walking across a move are checked on 2.936 and ScummVM.

- **In a room's logic.** In `on key`, which is generated into each room's logic, `ego.move_to(ROOM)` runs the `on exit` of each area being left, innermost first, then `new.room(ROOM)`, as an exit does, with the room's own code for the areas' handlers and bindings.
- **Clearing `v2`.** `new.room` puts `ego` at the opposite edge when `v2` records that `ego` walked into an edge (`NewRoom` in Sierra's `NEWROOM.C`). The interpreter sets `v2` whenever `ego` touches an edge, whether or not the room has an exit there, and it is still set while that room's keys and logic 0's commands run. So the move sets `v2` to 0 after the `on exit` handlers and just before `new.room`, for both forms, and `ego` keeps its position, or is placed at `X` and `Y`, rather than at an edge. Exits taken by walking leave `v2` as it is, so they keep placing `ego` at the opposite edge.
- **From `on take` and `on drop`.** These run in logic 0, after the room's logic, in whichever room the player is in. The move does not run the areas' `on exit` there. It records the destination's room number in a variable, and calls the current room's logic again with `call.v(v0)`. Each room's logic starts, before its entry code, by testing that variable: if it is set, it clears it and makes the transition to that room as an `on key` move would, with the `on exit` handlers of the areas that room leaves, for each room the game's object handlers can move `ego` to. So every transition is made by the source room's logic, while the source room is shown, with the same code as the room's exits and keys. The variable is used only in games whose object handlers move `ego`.
- **Arrival coordinates.** With coordinates, the move also sets two variables to `X` and `Y`, and sets a flag, just before `new.room`. Every room's entry code tests the flag after `on draw` has chosen `ego`'s view and before `ego` is drawn: if it is set, it clears it at once and positions `ego` from the variables with `position.v`. So the coordinates are used by the one entry that follows the move: a later move without coordinates, or an exit, finds the flag clear. The flag is never set when a game is saved, as the entry follows the move in the same interpreter cycle, and a new game and restart clear it. The variables and flag are reserved only in games that use the coordinates form, so other games keep their capacity for bindings.
- **Ending the moment.** `new.room` ends the logic at once and clears the controllers, so nothing after it runs in that cycle, and logic 0 starts again without the typed line.
- **The script buffer.** Each visit starts with an empty script buffer, so stepping through rooms any number of times never fills it. The `on exit` handlers a room's logic can run for a move count in the room's script buffer entries like those of its exits, including those reached only from `on take` and `on drop`.

**Status.** Implemented for AGI 2, and tested with Sierra's interpreter 2.936, with ScummVM and on physical hardware (see [agi-backend.md](agi-backend.md#physical-hardware)). [Postcards from the island](examples/postcards/README.md) is an example.

### Changing ego's view

Accepted for #123, as a second single exception to the [feature freeze](#tutorial-driven-development-and-feature-freeze), like [Views from directories of PNG frames](#views-from-directories-of-png-frames) for #121, and not a wider lifting of it. A game can change the view `ego` is drawn with while it plays, without leaving the room, for example to change which character the player controls:

```text
view keeper_view {
    directory = "art/keeper/";
}

view diver_view {
    directory = "art/diver/";
}

object ego {
    location = shore;
    view = keeper_view;
    x = 80;
    y = 140;
}

var $diving = false;

room shore {
    on enter {
        if $diving {
            ego.set_view(diver_view);
        } else {
            ego.set_view(keeper_view);
        }
    }
}
```

**The statement.**

- `ego.set_view(NAME);` is a built-in method and a statement, allowed wherever statements are: in the handlers of rooms, areas and objects, including `on draw` (see [below](#changing-the-view-in-on-draw)). It follows the rule that operations on an object are methods (see [Built-in functions](#built-in-functions)), so it adds no new statement form.
- `ego` is the only receiver. `set_view` on any other object is a source-located error at the method name, for now: other objects' positions are checked when the game is compiled, against their declared views, and changing their views needs rules of its own.
- `NAME` names a view declaration, which may come later in the source. Anything else, or the wrong number of arguments, is a source-located error. There are no view-valued expressions, so a view is chosen with `if` and `else`, as a picture is.
- `ego` must declare a `view`. Calling `set_view` when it does not is a source-located error at the call, as `ego` would otherwise appear in the middle of the game with no declared starting position.

**Checks when compiling.** The views `ego` can have are its declared view and every view named by a `set_view`. Each is part of the game, as `ego`'s declared view is: it is packaged and numbered, and is not reported as unreferenced.

- Checks that concern a view itself apply to every view `ego` can have. A walking loop whose cels differ in width, for example, is warned about for each, located at the `set_view` argument for a view `ego` does not declare.
- `ego`'s starting position is checked only against the views `ego` can be placed with: its declared view, and each view named by a `set_view` in the starting room's `on draw`, which runs before `ego` is placed (see [below](#changing-the-view-in-on-draw)). The check is conservative: every such `set_view` counts, whatever conditions it is under. A view named only elsewhere is not checked against the starting position, as `ego` is somewhere else by the time it is given that view.
- Where `ego` stands when the view changes is only known as the game runs, so it is never checked when compiling.

**What changes.**

- Outside `on draw`, the new view takes effect at once: it is `ego`'s view from that statement on, for everything that follows, though the target may only draw it when it next updates the screen. On AGI that is at the end of the interpreter's cycle, so a message printed after `set_view` in the same handler appears over `ego` still drawn with its old view, which changes once the message is dismissed. Drawing `ego` at once, for example before such a message, is a possible later addition, if the target can do it reliably. Nothing else about `ego` changes: its room, the player's inventory, whether the player controls it, whether it is walking or standing and in which direction, and its position. The room is not entered again and its picture is not redrawn.
- `ego`'s position is anchored as always: `x` is the column of its left edge and `y` the row of its bottom edge. A wider view grows to the right, and a taller one upward.
- `ego` keeps the loop it is shown with if the new view has that loop, and otherwise shows loop 0.
- A walking `ego` keeps its cel if its loop in the new view has it, and otherwise shows cel 0; it goes on cycling through the cels of that loop. A view with [`walk_from = 1`](#keeping-the-standing-pose-out-of-the-walk) keeps cel 0 out of that cycle, and may start it again. A standing `ego` shows cel 0 of its loop in the new view at once, the standing pose, by the convention that [cel 0 is the standing pose](#views-from-directories-of-png-frames), and goes on standing until the player moves it.
- No other frames are made up. A view of one loop of one cel is valid, and `ego` then shows that cel whichever way it walks, and when it stands.
- Which loop `ego` faces as it walks depends on the new view's number of loops, by the target's rules: on AGI, four loops face right, left, down and up, loops 0 and 1 of a view with two or three face right and left, and the loop of a view with one never changes as `ego` walks. A view with five or more loops turns with loops 0 to 3, like a view with four, and walking never shows the others (see [Scripted reactions](#scripted-reactions)).
- **`set_view` chooses the loop from the loop shown,** not from a remembered direction. Switching to a view without that loop shows loop 0: `ego` standing facing left, given a view of one loop and then its first view again, stands facing right, in loop 0, until the player moves it. This is an accepted limitation. Giving the views a character switches between the same number of loops avoids it. [Scripted reactions](#scripted-reactions) add a separate, remembered facing, which `ego.is_facing` tests and `set_view` does not change. The two need not match: in this example, `ego.is_facing(west)` is still true while `ego` shows loop 0. One case differs: while a loop is locked by `ego.play`, `set_view` first releases it, which shows the loop for the remembered facing.
- Setting the view `ego` already has is harmless: it shows the same view and loop, and the same cel, or cel 0 if `ego` is standing.

**When the new view does not fit.** `ego` has no hitbox of its own: as always, the target tests `ego`'s current cel against the screen's edges, the room's obstacles and other objects. A larger cel may not fit where `ego` stands. The target then moves `ego` to a place where it fits, whether `ego` is walking or standing, as it does when `ego` arrives in a room (see [Moving between rooms](#moving-between-rooms)); the place need not be the nearest, and `ego` may be seen to jump. This is only guaranteed if such a place exists. An author must make sure that every view `ego` can have fits somewhere in each room where it can be given that view or arrive with it; if none fits anywhere, the target's behaviour is not defined, and on AGI the interpreter searches for a place without end, and the game stops responding. The same is already true of a view that fits nowhere in a room `ego` enters.

<a id="changing-the-view-in-on-draw"></a>**In `on draw`.** `on draw` prepares a room before it is shown, while the room being left may still be on the screen. There, `set_view` only chooses the view `ego` enters the room with, and is not applied to the scene being left: like a `picture` assignment in `on draw`, only the view chosen when the last `on draw` handler ends is used. Once every `on draw` handler has run, `ego` is set up for the room with that view, then placed, at its starting position on the first entry, at the opposite edge on later ones, and drawn. This holds on every entry to the room: the first, when the game starts or restarts, later ones and self-transitions.

**How long it lasts.** The view `ego` is given lasts until the next `set_view`, across every room transition, and is drawn on entering each room. It is saved with the game and restored with it. Starting or restarting the game gives `ego` its declared view again, before the starting room's `on draw` runs.

**On AGI 2.** `ego` is animated object 0. The backend keeps the number of `ego`'s current view in a variable of its own, which every room's entry uses to load and set the view, and which is saved, restored and reset on restart like the backend's other bookkeeping (see [Storage and saved games](#storage-and-saved-games)). Outside `on draw`, `set_view` sets that variable, loads the view (`load.view`) and sets it (`set.view`); in `on draw` it only sets the variable. The rest is the interpreter's own behaviour, from `VIEW.C`, `MOVEOBJS.C`, `FINDPOSN.C` and `CMOBJSBR.ASM` in Sierra's source:

- `set.view` keeps the object's loop and cel when the new view has them, and otherwise uses 0, as described above. Its position is kept, except that a cel that would cross the screen's right or top edge moves `ego` back inside at once. A standing `ego` already shows cel 0, which the code that keeps it standing sets every cycle it does not move, and every loop has a cel 0, so it shows cel 0 of its loop in the new view at once.
- `set.view` does not check the room's control lines or other objects. The interpreter tests the bottom row of `ego`'s cel against them, so a wider cel may reach a barrier, or an object `ego` may not overlap, that the narrower one did not. `MoveObjs` tests every animated, drawn object that is being updated, which `ego` always is, at each of its move steps, whether or not it moves. On the next step, it finds `ego` cannot be where it is, and `FindPosn` moves it, searching outward from its position in a spiral, the same search the interpreter uses when an object is drawn. The search has no limit, so it does not end if no place fits.
- `load.view` adds an entry to the script buffer, which records the resources the room has loaded so that restoring a game can reload them, only when the view is not already loaded. Entering a room clears the buffer.
- A loaded view stays in memory until the room changes. Switching among many large views in one room keeps them all loaded; `qvc` does not discard any, because AGI's `discard.view` also frees every resource loaded after the view.

**Script buffer accounting.** `qvc` already works out the most script buffer entries a visit to each room can record, and rejects a room that may record more than 50, counting 1 for each view the room loads (see [the AGI backend](agi-backend.md)). The views `ego` can be given extend that count, each distinct view counted once per visit, together with the room's other views, so that a view `ego` shares with another object, or is given more than once, is counted once:

- each view named by a `set_view` that can run during a visit to the room: in its `on draw` and its other handlers, the handlers of its areas, the `on exit` handlers that run before it is left, and the handlers of objects, which can run in any room;
- the view `ego` has when it enters, which may be any view `ego` can have; it counts as one more entry, unless every view `ego` can have is already counted for the room.

Switching any number of times between views the room has loaded adds no entries, so unlike a picture change, `set_view` may run in a handler that runs any number of times in a visit. A game whose rooms can give `ego` many different views can still use up the buffer, and the room is then a source-located error, as it is for too many picture changes. When this is implemented, [the AGI backend](agi-backend.md) describes it with the rest of the accounting.

**Testing.** The implementation is to be tested on the stock 2.936 interpreter and on ScummVM, with a small test game: switching repeatedly while walking and while standing, among views of different sizes, including one of one loop of one cel, and between views of two and four loops; switching while standing, to a view of one loop and back, without moving, which shows the facing limitation above; switching near the screen's edges, the room's control lines and other objects, while standing and while walking; switching in `on draw`, on the first entry and later ones; room transitions; saving, restoring and restarting; and rooms at the limit of the script buffer, with views shared between `ego` and other objects.

**Status.** Implemented for AGI 2, and tested with Sierra's interpreter 2.936, with ScummVM and on physical hardware (see [agi-backend.md](agi-backend.md#physical-hardware)). [The gull's feather](examples/the-gulls-feather/README.md) is an example.

### Scripted reactions

Accepted for #171, Stage 1, as another single exception to the [feature freeze](#tutorial-driven-development-and-feature-freeze), like [Moving ego to a room](#moving-ego-to-a-room) for #143, and not a wider lifting of it. A game can take `ego` from the player for a moment and move and animate it itself without leaving the room. For example, `ego` could be knocked back when something hits it, and then the player would get it back. Stage 2 ([patrols](#patrols) by other objects) and Stage 3 (contact between objects) are designed separately. The design below is meant to be reused by both, not replaced. The interpreter facts behind it are in [Scripted motion and one-shot animation on AGI 2](research/agi-scripted-motion.md).

```text
view graham_view {
    // Loops 0 to 3 walk right, left, down and up. Loop 4 is knocked back
    // while facing right, and loop 5 while facing left.
    directory = "art/graham/";
    walk_from = 1;
}

area demo {
    // F4 acts as if ego were hit.
    on key(F4) {
        if ego.has_control() && ego.has_loop(5) {
            with ego.suspend_control {
                if ego.is_facing(west) {
                    ego.play(5);
                    ego.walk(east, 8, 2);
                } else {
                    ego.play(4);
                    ego.walk(west, 8, 2);
                }
            }
        }
    }
}
```

The play and the walk start together, and the handler goes on at once. The player gets control back, and `ego` its normal loop, when both have ended. Pressing F4 again while `ego` reacts does nothing, because the player does not have control.

**Statements and queries.** Except for the `with` statement, these are built-in methods, as `set_view` and `move_to` are. In Stage 1, `ego` is the only receiver. On any other object they are source-located errors at the method name, until Stage 2 designs them for other objects.

| Method | Kind | Meaning |
|---|---|---|
| `with ego.suspend_control { ... }` | statement | Runs the block, and keeps the player from moving `ego` until the walk and play under way have ended. |
| `ego.has_control()` | boolean | Whether the player can move `ego`. |
| `ego.x()`, `ego.y()` | integer | `ego`'s position, as for its [starting position](#starting-position). |
| `ego.is_facing(DIRECTION)` | boolean | Whether `ego` faces that way (see below). |
| `ego.walk(DIRECTION, DISTANCE);`, `ego.walk(DIRECTION, DISTANCE, STEP);` | statement | Starts a scripted walk. |
| `ego.walk_blocked()` | boolean | Whether the last scripted walk was blocked before reaching its target. |
| `ego.has_loop(LOOP)` | boolean | Whether `ego`'s current view has that loop. |
| `ego.play(LOOP);`, `ego.play(LOOP, TIME);` | statement | Plays a loop once and keeps showing it. |
| `ego.release_loop();` | statement | Shows the loop for `ego`'s facing again. |
| `ego.stop();` | statement | Ends a scripted walk and a play at once. |

- `DIRECTION` is a direction name, written bare like a [key name](#keyboard-shortcuts): `north`, `south`, `east` or `west`. These are the names of a room's exits, with the same meaning on the screen: `east` is right and `south` is toward the player. A room named `east` does not change this, because this argument takes only direction names.
- `DISTANCE` is any integer expression, worked out when the walk starts. `STEP`, `LOOP` and `TIME` are compile-time-known integers. `STEP` and `TIME` are at least 1 and default to 1, and the target may set a maximum.
- The integer queries are the first methods that return integers. Like the boolean queries, they have no side effects and are never compile-time known.
- The statements can be used in every handler except `on draw`, where they are source-located errors, because `ego` has not been set up for the room yet when `on draw` runs. The queries can be used everywhere.
- Before `ego` has been set up for a room, in `on draw` and in the initializers of areas' bindings, `ego.x()` and `ego.y()` give the position `ego` is about to enter the room at: its starting position, the one given to `ego.move_to`, the edge it walks in from, or else the one it had. In the initializers of global bindings, they give its starting position. The target may still move `ego` to a nearby place where it can stand as the room is shown, which later queries see. `ego.has_control()` is true at that point, as a room change gives control back.
- All of them need `ego` to have a `view`. Without one it is not drawn, and has no position to give or movement to suspend, so using them is a source-located error.

<a id="control-of-ego"></a>**Control.** Two things keep the player from moving `ego`: a managed hold, which a `with ego.suspend_control` block starts, and a scripted walk. The player has control, and `ego.has_control()` is true, only when there is neither.

- While the player does not have control, the movement keys do nothing. If `ego` is walking because the player made it walk, it stops. Everything else still works: background animation, [keyboard shortcuts](#keyboard-shortcuts), typed commands, and saving, restoring, restarting and quitting. A handler that must not run during a reaction tests `ego.has_control()`.
- When the player gets control back, `ego` stands still until the player moves it.

*The statement.*

- `with ego.suspend_control { ... }` is a statement of its own, not a method call: it has no parentheses, and no semicolon follows it. `with` is a [reserved word](#values-and-expressions). `suspend_control` is not: it is recognized only here. In Stage 1, only `ego.suspend_control` can follow `with`. Anything else there, and `ego.suspend_control` anywhere else, is a source-located error.
- The block is an ordinary block, with its own scope, and may hold any statement its handler may. It runs at once, from start to end, like the rest of its handler, and the statements after it run straight away. It does not wait for a walk or a play, and is not a closure or a coroutine. Only the hold lasts longer than the block.
- It is allowed where `ego.walk` and `ego.play` are, so not in `on draw`. A `with` inside another, in one handler, is a source-located error, with a note at the outer one.

*How long the hold lasts.*

- **The hold lasts for as long as anything scripted is going on with `ego`.** It ends when no `with` block is running, no scripted walk or play of `ego` is under way, and no `on walk_end(ego)` or `on play_end(ego)` handler is running or still to run. Walks of other objects ([patrols](#patrols)) neither start a hold nor keep one. This is checked when a `with` block ends, and after any other handler that runs during a hold. A block that starts neither a walk nor a play, with none under way, ends its hold as it ends.
- **There is one hold, and it owns no particular walk or play.** It waits for whatever is under way: what its block started, what has replaced that since, and also a walk or play that was under way when the block began. So replacing a walk neither ends the hold nor makes it wait for the old one.
- **End handlers run before the hold ends,** so `ego.has_control()` is false in them. If one of them starts another walk or play, the hold goes on, and the player never has control in between. The hold ends after `ego`'s last end handler of that moment, before the end handlers of other objects and the room's key handlers.
- A `with` block that runs while there is a hold, for example in an end handler or in a shortcut that does not test `has_control`, joins that hold. It does not start a second one, and there is nothing to count.
- If a handler's `stop`, `release_loop` or `set_view` cancels the last thing under way, the hold ends when that handler ends. A room change ends it at once, and so does a restart. Saving and restoring keep it.
- There is no statement that ends the hold on its own, and none is needed: an author cannot forget it. `ego.stop()` cuts a reaction short. Only a game that goes on starting walks or plays keeps control from the player indefinitely.

*The end of the hold.* If ego's loop is locked, the end of the hold releases it, as `ego.release_loop()` does, and then the player gets control. So the player is never left moving `ego` in a knockback pose. Until then the loop stays locked: if the play ends before the walk, its last cel is held until the walk ends. To hold a pose for longer, a game keeps the hold going, for example with a second `play` in `on play_end`.

*Outside a `with` block.*

- **A scripted walk** has a hold of its own, which lasts exactly as long as a walk is under way. A walk that replaces another takes over its hold, with no moment between them in which the player has control. It ends when the last walk ends, however it ends, and before its `on walk_end` handlers run. So `has_control()` is true in those handlers if there is no managed hold. If one of them starts another walk, control is held again before the player can use it.
- **A play** does not take control. The player can walk `ego` while the loop is locked, and the loop stays locked until the game releases it.

**Facing.** `ego` faces one of the four directions. It starts facing `east`, because it starts with loop 0. It turns only when the player walks it: a diagonal counts as `east` or `west`, and a vertical walk as `north` or `south`, which matches how the interpreter chooses among four walking loops on AGI. Facing is not changed by scripted walks, `play`, `set_view` or room changes. So `ego` can recoil to the left while facing right. `is_facing` reports this remembered facing even while another loop is shown. Before this proposal, facing was only the loop shown (see [Changing ego's view](#changing-egos-view)); that is still how `set_view` chooses a loop.

**Walking.**

- `ego.walk(DIRECTION, DISTANCE, STEP)` moves `ego` toward a target `DISTANCE` pixels away in that direction, `STEP` pixels each time the target moves objects. A target far outside the screen never wraps around: `ego` walks to the edge, and the walk ends there, blocked. It replaces any scripted walk already under way, which then ends without its `on walk_end`.
- `ego` obeys everything that limits the player's walking: the room's obstacles, the horizon, other objects it may not overlap (on AGI there are none) and the screen's edges. **A scripted walk never takes an exit,** however it ends: neither one that ends exactly at an edge, which has reached its target, nor one that the edge cuts short, which is blocked.
- The walk ends in one of three ways:
  - **Reached.** `ego` is less than `STEP` pixels from its target, so a `DISTANCE` that is a multiple of `STEP` is exact. A walk with a `DISTANCE` of 0, or less than `STEP`, therefore reaches its target without moving, even against a barrier.
  - **Blocked.** An edge or the horizon cut a step short, or `ego` can get no nearer. This comes before *reached*: a walk with a step cut short is blocked even if `ego` stops at the edge less than `STEP` pixels from its target. Stopping short only because the next whole step would pass the target is not blocked, even if the target itself is just past an edge: `ego` stops where it would have stopped without the edge. A walk of at least `STEP` pixels that starts against a barrier is blocked where it stands.
  - **Cancelled,** by `stop`, by another `walk`, or by a room change.
- **It always ends.** A target that cannot be reached never leaves the game waiting. No walk ends within the statement that starts it, even one that does not move: its end is noticed the next time the target runs the room's handlers, at the earliest.
- After a walk reaches its target or is blocked, the `on walk_end(ego)` handlers run (see **Handlers** below). `ego.walk_blocked()` says which happened, and keeps saying it until the next walk starts. It is false while a walk is under way, after a cancelled walk, and before the first. A cancelled walk runs no handler.
- **A scripted walk never changes the loop shown.** `ego` keeps the loop it has when the walk starts, cycling through its cels as in a walk of the player's, so without cel 0 if its view has [`walk_from = 1`](#keeping-the-standing-pose-out-of-the-walk), whatever the direction of the walk and however many loops its view has. So `ego` facing `east` and walked `west` without `play` steps backwards, still facing `east`. Only `play`, `release_loop` and `set_view` change the loop during a scripted walk, and the player's next walk turns `ego` as usual. Stage 2's patrols will need a way to turn as they walk, which is left to that stage.
- **Speed.** `STEP` belongs to the walk. However the walk ends, whether it reaches its target, is blocked, stopped, replaced or ended by a room change, `ego` then has its normal walking speed, or the new walk's `STEP`.

**Playing a loop once.**

- `ego.play(LOOP, TIME)` shows loop `LOOP` from cel 0, advancing one cel every `TIME` times the target animates objects, and stops at the loop's last cel. The loop is **locked**: walking does not change it, whether the walk is scripted or the player's. While the loop is locked, `ego` is not given its standing pose when it stops, which `ego` otherwise gets (see [the AGI backend](agi-backend.md#ego)). When the last cel is shown, the play has finished and the `on play_end(ego)` handlers run. `ego` keeps showing that cel, and the loop stays locked until `release_loop`, `set_view`, a room change, or the end of a [managed hold](#control-of-ego).
- Playing while a play is under way starts the new one from cel 0, and the earlier one ends without its `on play_end`. `ego.stop()` also ends a play without its `on play_end`. The loop stays locked, showing the cel it had reached.
- **A play shows every cel of its loop, cel 0 included, whatever the view's [`walk_from`](#keeping-the-standing-pose-out-of-the-walk).** `walk_from` only says how `ego` walks. While the loop is locked, whether the play is under way, has finished and holds its last cel, or was stopped, nothing but the play changes the cel shown: neither the standing pose nor `walk_from` applies, even if `ego` is moving. A scripted walk without a locked loop honours `walk_from` as the player's walk does.
- **Timing.** `TIME` belongs to the play. However the play ends, `ego`'s cels then advance at their normal rate, or at the new play's `TIME`.
- `ego.release_loop()` unlocks the loop. If the loop is not locked, it does nothing. If the play is still under way, it is cancelled, without its `on play_end`. Then `ego` shows the loop that walking in ego's facing would show in its current view, with cel 0 if `ego` is standing. With four or more loops, that is the facing's walking loop. With two or three, it is loop 0 for `east` and loop 1 for `west`, and for `north` or `south` the loop ego showed before the loop was locked. With one loop, it is loop 0. If `ego` is walking, it starts the walk of that loop again at the walk's first cel, which is cel 1 with [`walk_from = 1`](#keeping-the-standing-pose-out-of-the-walk) if the loop has it, so the standing pose is not shown. Normal cycling, the standing pose and `walk_from` apply again. A scripted walk under way goes on, showing that loop until it ends: the loop follows ego's facing, not the direction of the walk.
- **`ego.set_view(VIEW)` while the loop is locked** does what `ego.release_loop();` followed by `ego.set_view(VIEW);` does. A play under way is cancelled without its `on play_end`, and a finished play stops holding its last cel. `ego` shows the loop for its facing, which the new view keeps if it has that loop, as [Changing ego's view](#changing-egos-view) describes, and `ego` then walks and stands as the new view's `walk_from` says. A locked loop number never carries over to another view, where it could be missing or mean something else. To go on with a reaction in the new view, the game plays a loop again after `set_view`.
- `set_view` leaves a scripted walk under way, with the same target, speed and hold on control. If the new view does not fit where `ego` is, the target moves `ego` as usual, and the walk goes on from there. If it can then get no nearer, it ends blocked.
- A walk and a play are independent. Either can run alone, and they can run at the same time, as in the example. Each ends in its own way, and neither changes the other's target, speed or timing.

**Loops.** `LOOP` must exist in at least one view `ego` can have. Otherwise it is a source-located error. A game whose `ego` can have views with different numbers of loops tests `ego.has_loop(LOOP)` first. If `play` runs while `ego`'s current view does not have the loop, the game shows `Questive runtime error: ego's view has no loop LOOP.` and quits cleanly, as for [division by zero](#values-and-expressions). It never lets the interpreter fail.

**Views with five or more loops.** In a view with five or more loops, loops 0 to 3 become walking loops, as in a four-loop view, and `ego` turns with them as it walks. The other loops are never shown by walking, and are there for `play`. This lets an artist keep a character's special animations in the same view as its walking loops, as Dino Family's artist guide does with loops 4 and 5. **This changes accepted behaviour:** the accepted rule was that `ego` never turned with such a view. That was so on ScummVM, but interpreter 2.936 does turn it, as the probe for #176 found. Questive is pre-MVP, so this is a deliberate breaking change, as M8's change to `object` was. Views of one to four loops are unchanged.

**Handlers.**

- `on walk_end(OBJECT)` and `on play_end(OBJECT)` are handlers in rooms and areas, like `on key`, and see the same bindings. In Stage 1, `OBJECT` must be `ego`. Anything else is a source-located error at the argument. As for `on key`, each fragment may have one handler for each event and object.
- The handlers run in a room that has been fully entered. They run after the room's exits and before its key handlers, in the same area order as `on key`. A handler may start another walk or play, so a reaction can be chained, or a patrol can turn at the end of each leg in Stage 2. Such a walk or play cannot end in the same moment, so a handler never runs itself again at once.
- **Each event belongs to the walk or play that ended, and never outlives it.** When a walk and a play end in the same moment, both have ended before any handler runs. All the `on walk_end` handlers then run before the `on play_end` handlers. Before each handler, the game checks that its event still stands. These discard an event, so that none of its handlers that have not started yet run:

  | Statement in an earlier handler | Pending `walk_end` | Pending `play_end` |
  |---|---|---|
  | `ego.walk(...)` | discarded | runs |
  | `ego.play(...)` | runs | discarded |
  | `ego.stop()` | discarded | discarded |
  | `ego.release_loop()`, `ego.set_view(...)` | runs | runs |
  | `with ego.suspend_control { ... }`, apart from what its block does | runs | runs |
  | A room change | discarded | discarded |

  So an old event never releases or ends a reaction that a handler has just started. The new walk or play has its own event when it ends. The handler that is running always finishes, except at `ego.move_to`, as usual. An exit taken in the same moment also discards both, because exits come first. A handler for a room that has been left never runs in the next one.
- This also applies among one event's handlers: if an area's `on walk_end` starts a new walk, the room's `on walk_end` does not run for the old one. A game that counts endings must count again when it replaces or stops a walk or play. No counting is needed only to give control back, since a managed hold waits for both.

**Room changes, saving, restoring and restarting.**

- **A room change ends the reaction.** A scripted walk or play under way is cancelled, without its handler, and an event still pending is discarded. The loop is released, a managed hold ends, and so does a walk's own, control is given back, ego's speeds are normal again, `ego` walks and stands by its view's `walk_from` again, and `ego` enters the next room as described in [Moving between rooms](#moving-between-rooms). This includes `ego.move_to`, which a shortcut may run in the middle of a reaction.
- **Saving and restoring** keep a reaction as it was: the walk, the play, their speeds, the locked loop, the managed hold, any pending event, ego's facing and the last `walk_blocked`. Each then goes on, and ends as usual. Restoring runs no handlers of its own.
- **Restarting** clears everything: the player has control, there is no hold, `ego` faces `east`, and no loop is locked.

**On AGI.** The main points were tried on interpreter 2.936 and ScummVM with [a probe game](research/agi-scripted-motion.md#the-probe). The rest is to be confirmed while implementing.

- Every reserved variable and flag below is reserved only in games that use these methods, so other games keep their capacity for bindings.
- **`move.obj` is not used.** The interpreter keeps the target column of a `move.obj` and the completion flag of an `end.of.loop` in the same byte, so an object cannot safely do both at once: the walk goes to the wrong place, or an unrelated flag is set (see [the research](research/agi-scripted-motion.md#moving-and-playing-at-once)). `move.obj` also gives control back by itself, never ends when it is blocked, and leaves its step size behind when it is stopped or replaced. So logic 0 steers a walk itself, and `end.of.loop` has that byte to itself.
- **Control.** The managed hold and the walk under way are two flags. A `with` block sets the first and runs `program.control`, and stops `ego` by setting `v6` to 0 if no walk is under way, then runs its statements. The end of a walk sets `v6` to 0, and runs `player.control` only if there is no managed hold.
- **A new room.** Logic 0 clears the hold in the first cycle in a room, before it enforces a hold that is set. If the room's own entry code cleared it, logic 0 would already have taken control again.
- **The end of the hold.** The test is a few flags: the hold is set, and neither a walk, a play nor a pending event is. If so, the code clears the hold, releases a locked loop as `release_loop` does, and runs `player.control`. It follows each `with` block that is not in an end handler, the room's last end handler, and each other handler that has a `stop`, `release_loop` or `set_view`. The test after the end handlers is there even in a room that has none. A game without `with` has none of this code.
- **Restoring.** Interpreter 2.936 and ScummVM keep program control across a restore (see [the research](research/agi-scripted-motion.md#the-probe)). On an interpreter that did not, an arrow key read before logic 0 runs would set `v6`, which `program.control` does not clear. As an inexpensive protection, each cycle in which either flag is set, before the room's logic, logic 0 runs `program.control` and also sets `v6` itself: to the walk's direction if one is under way, and otherwise to 0. The interpreter moves `ego` only after logic 0, by `v6`, so the key never moves it. Ego's facing is not updated from `v6` in such a cycle.
- **Walking.** `walk` records `DISTANCE` and ego's starting column or row, and never works out the target itself, which might not fit in a variable. It sets ego's `step.size` to `STEP`, runs `program.control` and `fix.loop`, and sets `v6` to the direction, or to 0 if `DISTANCE` is less than `STEP`, so that `ego` does not take a step before the walk ends. Ego's motion stays normal, and under program control it keeps its direction. Logic 0 sets `v6` again each cycle, because the end of a loop clears ego's direction.
- **Ending a walk.** Each cycle, before the room's logic runs, logic 0 checks a walk under way against ego's position. If `v2` is set, a step was cut short by an edge or the horizon: the walk is blocked, and `v2` is cleared, so no exit is taken. A walk that ends exactly at an edge leaves `v2` clear. Otherwise, if less than `STEP` of the distance is left, the target is reached. Otherwise, if `ego` has not moved forward for two cycles running, it is blocked. One cycle is not enough, because the interpreter does not move an object in the cycle in which a wider or taller cel has just pushed it back from the screen's edge. Nor does it in the cycle in which its loop ends, so the end of a play is not counted at all: something in the way for only one cycle, just before or after it, does not block the walk.
- **Measuring the distance.** Cels of different sizes, or a new view, can move `ego` past its target or away from it, so the distance left cannot simply be worked out from where the walk started: on 8 bits, a negative distance would look like a long one, and a distance over 255 like a short one. Each cycle, logic 0 takes away what `ego` has moved forward, stopping at 0, or adds what it has been moved back, stopping at 255. No journey on the screen is that long, so an edge still ends such a walk. Cels that push `ego` back from an edge again and again would also keep the walk going for ever, so it is blocked as well when `ego` has been moved back or aside 8 times without getting nearer to its target than ever before. The probe counted cycles instead, which would end a slow walk that a new view moved back a long way: 20 pixels at `STEP` 1 take 20 cycles to walk again. Between two such moves `ego` gets nearer or stops moving, so counting them still ends every walk.
- **Restoring speeds and the loop.** Questive never gives `ego` any other step size or cycle time than 1, so nothing has to be saved: the end of a walk, however it ends, sets `step.size` to 1, and the next play, or the release of the loop, sets `cycle.time` to 1. A play that has finished or been stopped shows one cel until then, so the time does not matter in between. The end of a walk runs `release.loop` unless a play has the loop locked.
- **Events.** Each of the two events has a flag, which logic 0 sets when it finds that the walk or play has ended. The room's logic tests the flag before each handler, and clears it after the last. `walk`, `play` and `stop` clear the flags of the events they discard, and room entry clears both.
- **Playing.** `play` checks the loop, by the number of ego's view, if some view ego can have lacks it, then runs `fix.loop`, `set.loop`, `set.cel(o0, 0)`, `cycle.time` and `end.of.loop` with a flag of its own. While a loop is locked, logic 0 neither starts nor stops ego's cycling and never sets its cel (see the next point). `stop` runs `stop.cycling`, so that the flag of a stopped play is never set later. `release_loop` runs `set.loop` for ego's facing, `normal.cycle` and, for views of two or more loops with no walk under way, `release.loop`. The loop shown before the lock is kept in a variable for views of two or three loops.
- **Standing and `walk_from`.** Two parts of logic 0 set ego's cel after the room's logic (see [Ego](agi-backend.md#ego) and [Keeping the standing cel out of the walk](agi-backend.md#keeping-the-standing-cel-out-of-the-walk)), and a locked loop turns off both:
  - The standing pose. Its `stop.cycling` and `set.cel` would end a play in which `ego` stands still, and its `start.cycling` would set a held last cel cycling again.
  - The end of the walk's cycle, for `walk_from = 1`. It sets cel 0 when `ego` shows its loop's last cel, turns, or enters a room, or when flag 204 asks for the walk to start again. During a play, that would restart the loop or replace the held cel. Even at the start of a play, `set.cel` would clear the interpreter's `NOADVANC` and cut the first cel short. So `play` also resets flag 204, which an earlier `set_view` in the same cycle may have set.

  Only the changes to ego's cel and cycling are skipped. Logic 0 goes on working out whether `ego` is still (flag 202) and remembering its position and direction, so both are right in the cycle in which the loop is released. The lock is tested where each part runs, not once per cycle, since a command's handler can play or release a loop between them. `release_loop` shows cel 0 and runs `stop.cycling` if `ego` is still. If `ego` is walking and its view has `walk_from = 1`, it shows cel 1 and sets flag 204, as `set_view` does, so a game that releases loops reserves that flag too. `set_view` releases the loop first and then does its own `walk_from` work for the new view. Room entry clears the lock before the room's first cycle reaches this code.
- **Facing and turning.** A variable holds ego's facing, which logic 0 updates from `v6` while the player has control. For views with five or more loops, logic 0 also chooses the loop: in each cycle in which the player is walking `ego` and no loop is locked, it compares `current.loop` with the walking loop for `v6`, and calls `set.loop` if they differ. It compares the loop shown, not just whether the direction has changed, because `set_view`, a room change or the release of a loop can leave `ego` showing another loop while its direction stays the same. For example, `ego` walking west in a view of one loop shows loop 0, and must turn to loop 1 at once when given a view of six. While `ego` stands, nothing is corrected, so a standing `ego` keeps the loop `set_view` gave it. During a scripted walk logic 0 does not choose the loop. Interpreter 2.936 turns such views by itself, with the same loops, so the two agree, and wherever a loop must not change it is fixed with `fix.loop`, as for a view of four. This comes before the `walk_from` code, which then sees the loop `ego` has turned to. For `walk_from`, whether a view's loops differ in length is decided by its walking loops only, 0 to 3, so Graham's shorter knockback loops do not make his walk start again at each turn. Doing this in the compiler is the provisional choice: at about XT speed in DOSBox-X it cost about 2%, and the checks of a scripted walk about 6% more (see [the research](research/agi-scripted-motion.md#the-probe)). The plan was to measure both on phaistos before choosing. That machine is not available for now, so its measurements are deferred, and the implementation does not wait for them. Splitting such a view into two native views remains the alternative if the cost proves too high there. Either way, artists keep one view.
- **Room changes.** `new.room` gives control back and sets ego's step size and cycle time to 1, and each room's `animate.obj(o0)` resets ego's motion, cycling and fixed loop. Room entry also clears the backend's own flags for walking, playing, suspended control and pending events.

**Testing.** The tests use the stock 2.936 interpreter and ScummVM, with a small test game and the Dino Family demo. Tests on physical hardware, including phaistos, are deferred and are not needed to complete Stage 1. The tests check:

- knockback in both horizontal directions, from standing and from walking;
- facing north and facing south;
- near an obstacle, another object, the horizon, and each screen edge with and without an exit;
- a walk and a play at once, started in either order, with the walk ending first, the play ending first, and both together, checking that the walk stops where it should and that no other flag changes;
- the walking speed and cel rate, measured after a walk with `STEP` 2 and a play with `TIME` 2 have finished, been blocked, stopped, replaced, released, or ended by `set_view` or a room change;
- control after `stop` and a second `walk` during a walk, with and without a managed hold, with an arrow key tapped and with one held down from before the walk until after control returns;
- a `with` block that starts nothing, only a walk, only a play, and both, in either order and ending in either order or together, with and without end handlers;
- a hold whose end handlers start another walk or play, or contain a `with` block, a block that begins during a walk or play, and one that begins during a hold;
- a hold ended by `stop`, `release_loop` or `set_view` in a shortcut and in `on take`, by a room change inside the block and after it, and by a restart;
- at the end of a hold, the loop shown, `walk_from`, the speeds and `has_control()`, in the end handlers, in a shortcut in the same moment, and in the next moment;
- errors: `with` as a name, another receiver or method after `with`, `ego.suspend_control` without `with`, a nested `with`, and `with` in `on draw`;
- the loop shown and `is_facing`, during and after a walk in each direction without `play`, and after `release_loop` in the middle of a walk, with views of one to six loops;
- `set_view` during a walk, a play, both, and while the last cel is held, to views with and without the locked loop, with fewer cels, and with larger cels;
- simultaneous ends where `on walk_end` starts a walk, starts a play, stops, releases the loop, changes the view, or changes rooms, with handlers in both an area and its room, and chains of several walks and plays;
- `DISTANCE` 0, less than `STEP`, and not a multiple of `STEP`; starting against a barrier and at each edge; targets exactly at an edge, just beyond it, and far outside the screen; a play whose cels widen beside the right edge; and cels that push `ego` past its target, away from a distant one, and back from an edge again and again;
- repeated F4, a shortcut and a typed command during a reaction, and `stop`;
- a room change in the middle of a reaction;
- saving, restoring and restarting at each stage;
- saving and restoring during a managed hold in which `ego` stands still while a loop plays, with an arrow key held from before the save until after the restore and pressed just after it: `ego` does not move or turn, and `is_facing` does not change;
- a view of six loops with `walk_from = 1`, whose loops 4 and 5 differ in length from its walking loops, and the same view without it:
  - a play while `ego` stands, during a scripted walk and during the player's walk, shows each cel once, from cel 0, each for `TIME`, and runs `on play_end` once;
  - its last cel stays while `ego` stands, moves, turns and is blocked, until the loop is released;
  - a scripted walk without a play never shows cel 0, in any direction, until it ends;
  - after a release, a `set_view` to views with and without `walk_from`, or a room change, while standing and while walking, `ego` walks and stands as its view says;
  - `set_view` and then `play` in one handler, and a play or release from `on take`;
- views of one to six loops, and switching to a view without the loop;
- on ScummVM as well as 2.936, since only 2.936 turns such views by itself: switching from a view of one loop to views of five and six while `ego` walks on in the same direction, in each direction, where the right loop shows at once; the same while `ego` stands, where the loop does not change until it walks, even if it walks on the way it faced; and entering a room, and releasing a loop, while walking on in the same direction;
- regression of normal walking, turning and the standing pose in existing examples.

**Timing.** At normal speed AGI runs a cycle every tenth of a second on a fast machine. Four cels at `TIME` 1 take about four cycles, and 8 pixels at `STEP` 2 take four. Together they make the reaction last about half a second. A play finishes as soon as its last cel is shown, so with a `TIME` above 1 that cel does not stay for the whole `TIME` unless a walk or another play keeps the hold going. The half second is the first target to tune on real hardware, where cycles may be slower.

**Decisions.** The maintainer accepted Stage 1 with these choices (#176):

1. The method and handler names are as given above. Control is suspended by a managed `with ego.suspend_control` block, which gives it back by itself, instead of the separate `suspend_control()` and `resume_control()` first proposed. The maintainer chose this so that an author cannot forget to give control back.
2. Views with five or more loops turn with loops 0 to 3 in every game, not only in games that use `play`.
3. The compiler selects the loop for such views. Split native views are the fallback. This is provisional until it can be measured on phaistos.
4. A loop that no view of ego's has is a compile-time error. A loop that only some of them have is checked at run time.
5. A managed hold does not turn off typed commands or shortcuts. A handler that must not run tests `ego.has_control()`.
6. `on walk_end` and `on play_end` are not allowed in an object's own declaration. This is left to Stage 2.
7. An event whose walk or play has been replaced or cancelled is discarded for the handlers that have not run yet.

**Out of scope for Stage 1:** walking to absolute coordinates (`walk_to`, wanted by Stage 2's patrols), scripted motion and animation of objects other than `ego`, `with` for anything else, nested `with` blocks, waiting inside a handler, choosing the starting cel, playing a loop backwards or repeatedly, configurable standing poses, contact between objects, and protection periods after a hit (Stage 3).

**Status.** Stage 1 is complete for AGI 2. It was split into #177 to #181: `with ego.suspend_control`, `ego.has_control()`, `ego.x()`, `ego.y()` and `ego.is_facing(DIRECTION)` (#177), turning in views with five or more loops (#178), scripted walks: `ego.walk`, `ego.walk_blocked()`, `on walk_end(ego)` and `ego.stop()` (#179), and one-shot animations: `ego.play`, `ego.release_loop()`, `ego.has_loop` and `on play_end(ego)` (#180). [The squall](examples/the-squall/README.md) is an example. The two interpreters agreed on all of these, separately and together, and [the AGI backend](agi-backend.md#scripted-reactions-together) records that and what they cost. What only the compiler's tests cover, and what physical hardware has still to show, is listed in [the research](research/agi-scripted-motion.md#to-verify). The Dino Family demo, the first game to use them outside this repository, knocks its hero back this way in [plicease/agi-dino-family#12](https://github.com/plicease/agi-dino-family/pull/12), and the two interpreters agreed on that too. Stage 2, walks of other objects, is implemented too (#197; see [Patrols](#patrols)), and Stage 3 is designed in [Contact](#contact), and not implemented yet (#171).

### Patrols

Accepted for #171, Stage 2, as another single exception to the [feature freeze](#tutorial-driven-development-and-feature-freeze), as Stage 1 was, and implemented by `qvc` for #197. An unmanaged object can walk by itself while the player walks `ego`, for example to and fro between two places. It reuses the queries, the `walk_end` event and `stop` of [Scripted reactions](#scripted-reactions), and adds one method, `walk_to`. The interpreter facts behind it are in [the research](research/agi-scripted-motion.md#walks-of-other-objects).

```text
view zza_view {
    // Loop 0 rolls right, and loop 1 rolls left.
    directory = "art/zza/";
}

unmanaged object zza {
    view = zza_view;
}

room school {
    on enter {
        zza.show(20, 140);
        zza.walk_to(120, 140, 2);
    }

    // At each end, turn round.
    on walk_end(zza) {
        if zza.is_facing(east) {
            zza.walk_to(20, 140, 2);
        } else {
            zza.walk_to(120, 140, 2);
        }
    }
}
```

There is no `patrol` statement. A handler that starts the next walk gives the same result, and can also pause, change speed, or walk a longer route.

**Methods of an unmanaged object.**

| Method | Kind | Meaning |
|---|---|---|
| `OBJECT.walk_to(X, Y);`, `OBJECT.walk_to(X, Y, STEP);` | statement | Starts a walk to that position. |
| `OBJECT.stop();` | statement | Ends the walk under way, if any, where the object is. |
| `OBJECT.walk_blocked()` | boolean | Whether the object's last walk was blocked. |
| `OBJECT.is_facing(DIRECTION)` | boolean | Whether the object faces that way. |
| `OBJECT.x()`, `OBJECT.y()` | integer | Its position, as for `show`. |

- `X` and `Y` are compile-time-known, as for [`show`](#decorative-animated-objects), and checked in the same way, so a target is always on the screen. The check covers every loop that walking can show, not only loop 0, and for an object that walks, so does the check of `show`. `STEP` is as for `ego.walk`: compile-time-known, at least 1, and 1 by default.
- These are errors in `on draw` and in the initializers of areas' bindings, as the room has not set up its objects yet. The statements and queries can be used in every other handler.
- Until an object is shown in a room, `x()` and `y()` are 0, whatever its position was in the last room.
- `ego` keeps `walk`, and other objects have `walk_to`. `ego.walk_to`, and `walk`, `play`, `release_loop`, `has_loop` or `has_control` on another object, are source-located errors at the method name, with a note that names the method to use if there is one. So is any of the methods above on a managed object, whose place is its location in the world.

**Walking.**

- The object moves `STEP` pixels each time the target moves objects, on both axes at once until it is level with its target on one of them, and then straight. A walk along a row or a column is straight all the way.
- The walk ends when the object is less than `STEP` pixels from its target on both axes, so a distance that is a multiple of `STEP` is exact. A leg that falls short does not add up over a patrol, because each target is a fixed place, not a distance.
- It is **blocked** if the picture's control lines keep the object from moving. It does not look for a way round. So a patrol that meets an obstacle turns back, and nothing is left waiting.
- **An object that is not shown when its walk starts is always blocked,** even if its target is where it stands or less than `STEP` away. Showing it afterwards does not start that walk. As for any walk, its `on walk_end` runs later, not within the statement.
- **It always ends**, and never within the statement that starts it, even if the object is already there. Then the `on walk_end(OBJECT)` handlers run, and `walk_blocked()` says which way it ended, as for `ego`.
- A new `walk_to` replaces the walk under way, which ends without its `on walk_end`. So do `stop` and a room change.
- `show` during a walk moves the object, and the walk goes on from there to the same target. How near it has come is then measured afresh.
- Beside an obstacle, cels of different widths can move the object back again and again. It may shake there for a moment, about 2 seconds, before the walk is found to be blocked, and it may be a few pixels off its row. The next `walk_to` brings it back, because its target is a fixed place. Cels of one size avoid this.
- The object may walk above the horizon. It passes through `ego` and other objects, which never block it, and it never takes an exit. Noticing that they touch is [Stage 3](#contact).
- An object's walk has nothing to do with the player's control. It neither starts a [managed hold](#control-of-ego) nor keeps one, and does not change `ego.has_control()`. So a patrol goes on while `ego` is knocked back, and `ego` gets control back while a patrol goes on.

**Turning.** Unlike a scripted walk of `ego`, which keeps its loop so that `ego` can recoil, **the object shows the loop for the way it is moving**: with four or more loops, loops 0 to 3 for right, left, down and up; with two or three, loop 0 for right and loop 1 for left, keeping its loop when it moves straight up or down; with one, always loop 0. A diagonal counts as right or left. Loops 4 and up are never shown, on any interpreter.

- `is_facing` reports the way the object last **tried** to walk, whether or not it moved. It is remembered, so it works in a view with one loop too. `walk_to` sets it at once, to the way of the first step, and it follows the walk as that turns, a diagonal counting as `east` or `west`. So an object that is blocked before its first step faces the obstacle, and the example above turns it back. It is `east` when a room is entered. It does not change when a walk starts within `STEP` pixels of its target, which has nowhere to go, or when the object is not shown.
- The object goes on cycling through its loop's cels, whether it walks, is blocked or stands, as an object that is only shown does. A standing pose for objects, and [`walk_from`](#keeping-the-standing-pose-out-of-the-walk) for them, are left for later.

**Handlers.** `on walk_end(OBJECT)` is as for `ego`, in rooms and areas. When several walks, or a play of `ego`, end in the same moment, all have ended before any handler runs. Everything of `ego`'s comes first, as in Stage 1: its `on walk_end` handlers, its `on play_end` handlers, and then the end of a managed hold that has nothing left to wait for. The other objects' `on walk_end` handlers follow, in declaration order. So if `ego`'s reaction ends in the same moment as a leg of a patrol, `ego.has_control()` is already true in the patrol's handler. It is false there only if `ego` is still held, because its reaction is still going on or one of its end handlers has started another. A patrol's handler that itself suspends control, or stops `ego`, follows the same rules as any other handler. Each object's event is its own: a `walk_to` or `stop` discards only that object's pending event, and a room change discards them all. An object's own declaration still has no `on walk_end`.

**Rooms, saving and restarting.** An object walks only while the player is in the room. Leaving ends its walk without a handler, and `on enter` starts it again, from the beginning. Every entry starts with the object not shown, in loop 0 and facing `east`. Saving and restoring keep a walk as it was, with its target, step and facing.

**On AGI.** The main points were tried on interpreter 2.936 and ScummVM with [the probe](research/agi-scripted-motion.md#walks-of-other-objects).

- **`move.obj` is used**, although `ego.walk` avoids it. The two reasons were that a play uses the same byte, and that `move.obj` changes who controls `ego`. Neither applies to an object that cannot play. The step that a stopped `move.obj` leaves behind does not matter either, as the object moves only by another `walk_to`, which sets its own. If `play` is ever added for other objects, this must change, for example to steering with `set.dir`.
- **Blocked walks.** `move.obj` never ends when a control line is in the way. It is not enough to look for an object that does not move, because cels of different widths can shift it to and fro beside the line for ever, as the probe showed. So logic 0 measures progress. In each cycle of a walk it works out the greater of the distances to the target along x and along y, which every free step makes smaller. The walk is blocked, and logic 0 runs `stop.motion`, when that distance has stayed the same for two cycles running, or has grown 8 times without the object getting nearer than ever before, as for `ego.walk`. Between two such times it must shrink, and it cannot shrink for ever, so every walk ends. `show` sets the least distance to 255 and the count to 0.
- **Objects not shown.** A flag for each object that walks is set by `show` and cleared as a room is entered. Without it, `walk_to` does not run `move.obj`, whose own flag would report an arrival if the target is less than a step away. It marks the walk as blocked instead, for logic 0 to find in the next cycle. If a walk is under way, `show` runs `move.obj` again from the new place, as it may have reported an arrival at the old one already. The room also runs `position(oN, 0, 0)` as it sets up an object, if the game asks for its `x()` or `y()`, since the interpreter keeps the position from the last room.
- **Facing.** `move.obj` sets the object's direction at once, to 0 if it has nowhere to go. `walk_to` reads it with `get.dir` just after, and logic 0 again in each cycle of the walk, and both leave the facing alone if it is 0.
- **Entry.** `animate.obj` resets the motion but not the loop, so the room also runs `set.loop(oN, 0)` for an object that walks, before `set.cel`, and clears its flags. Without that, an object that left a room rolling left would come back in loop 1.
- **Views with five or more loops** are turned by logic 0, as for `ego`, since only 2.936 turns them by itself.
- **Cost.** One patrolling object, as `qvc` compiles it, makes a small room about 13% slower at XT speed in DOSBox-X, and 14% with a view of six loops (see [the backend](agi-backend.md#patrols)). The probe's hand-written code, which does less, was 7% slower. An object that is not walking costs two tests of a flag in each cycle, one of them for all objects. Nothing was measured on physical hardware.
- **Storage.** Each object that walks needs six variables and six flags, and one more variable if the game asks for its facing. They are reserved only for objects that walk, or that the game asks about walking. Running out is a source-located error at the binding that does not fit. A game without `walk_to` compiles to the same bytes as before.

**Decisions.** The maintainer accepted Stage 2 with `walk_to` and `on walk_end`, not a `patrol` statement, and these choices:

1. The object turns the way it moves, although a scripted walk of `ego` does not turn it.
2. A blocked walk ends and runs `on walk_end`, like one that arrives.
3. Targets are compile-time-known, as in `show`. Targets worked out while the game runs can be added later.
4. Only unmanaged objects can walk.
5. `ego.walk_to`, and `play` for other objects, are left out.
6. An object keeps cycling its cels while it stands.

**Testing.** On interpreter 2.936 and ScummVM, with a small test game: patrols in views of one to six loops; targets that are and are not a multiple of `STEP` away, diagonal, at each edge, above the horizon and where the object stands; walks that a control line blocks on the way, and at the start with the object facing the other way, each turned back by `on walk_end` as in the example; cels of different widths beside a control line and an edge, at more than one step, where every walk must end; an object that is not shown, with a target far away, where it stands and less than a step away, and its `x()` and `y()` after it was shown in the last room; one shown on the way, near to its target and far from it; `stop`, a replaced walk, and each of them in an earlier handler of the same event; two objects and `ego` whose walks end in the same moment, with handlers in an area and its room; a patrol during the player's walk and during a knockback; a leg that ends before, with and after a held reaction of `ego`, and what `ego.has_control()` is in each handler; leaving the room on the way and coming back; saving, restoring and restarting on the way; and games without `walk_to`, which must not change. Tests on physical hardware are deferred, as for Stage 1.

**Implementation.** #197 is the compiler and its [test game](research/agi-scripted-motion/README.md#patrols). The example (#198) is a gull that flies to and fro over [the squall](examples/the-squall/README.md). The Dino Family demo can then have Zza patrol. With only one frame of his art, he slides until his rolling loops are drawn.

### Contact

Accepted for #171, Stage 3, as another single exception to the [feature freeze](#tutorial-driven-development-and-feature-freeze), as Stages 1 and 2 were, and implemented by `qvc` for #202. A game can react when `ego` and an unmanaged object touch. It adds one event, `on touch`, and nothing else: the reaction is made of what Stages 1 and 2 have. The measurements behind it are in [the research](research/agi-scripted-motion.md#contact).

```text
room school {
    on enter {
        zza.show(10, 120);
        zza.walk_to(134, 120, 2);
    }

    // Knock ego away from Zza. x() is the left edge, so half the width of
    // each, 8 pixels here, gives its middle.
    on touch(zza) {
        if ego.has_control() {
            let $ego_middle = ego.x() + 8;
            let $zza_middle = zza.x() + 8;
            with ego.suspend_control {
                if $zza_middle < $ego_middle {
                    ego.play(5, 1);
                    ego.walk(east, 8, 2);
                } else {
                    ego.play(4, 1);
                    ego.walk(west, 8, 2);
                }
            }
        }
    }
}
```

**What touching is.** The two touch when they stand on about the same piece of ground: their bodies overlap from side to side, and their bottom rows are at most 4 rows apart.

- **A body** starts at the left edge, `x()`, and is as wide as the first cel of loop 0 of the view that `ego` or the object has at the time. Other cels do not change it, so a wider cel in a reaction does not make the body wider, and a change of cel does not move it, except where the target must move the whole picture to keep it on the screen or off a control line. A wider cel sticks out of the body on the right.
- **The overlap is exact.** Two bodies overlap if they share at least one column of pixels: `ego.x() < OBJECT.x() + W` and `OBJECT.x() < ego.x() + E`, where `E` and `W` are the widths of `ego`'s body and the object's. Two that stand side by side without a gap do not touch, whichever is on the left, and whether their widths are odd or even.
- **Height plays no part.** The bottom row says how far away something stands, as it does for what is drawn in front. `ego` walking well in front of or behind an object does not touch it, although their pictures overlap, and a gull high in the sky does not touch a sailor below.
- Only the places of the two count. Control lines and scenery between them do not, and nor does whether either is moving. Transparent pixels are part of a body.
- An object that has not been shown in the room touches nothing.
- Touching stops nobody. The two pass through each other, unless the game does something about it.

**When the event happens.** `on touch(OBJECT)` runs once, when the two begin to touch, not in every cycle in which they do. They begin to touch if they have not touched for **10 cycles** before, which is a second at normal speed, or have not touched since the room was entered.

- That second is the protection against being hit again and again. Without it, an object walking slower than `ego` is knocked back catches up with it and hits it again, and drives it across the whole screen. With it, `ego` is hit once, gets up, and the object passes through it.
- It holds for each object by itself, and only the two being apart uses it up. `ego` can stand inside an object for as long as it likes without a second event.
- A game that wants a longer rest can keep its own state, such as a flag that `on walk_end(OBJECT)` clears.
- If `ego` is already held when they begin to touch, the event still happens. The example ignores it, and there is no other for that touch once `ego` has control again.
- The check is made once in each cycle, on where the two are then. Two that pass each other completely between one cycle and the next, which takes steps larger than their bodies, are not noticed. Nor is an object that jumps more than 9 rows at once over `ego`'s row.

**Handlers.** `on touch(OBJECT)` is a handler in rooms and areas, like [`on walk_end(OBJECT)`](#patrols), and the same rules hold for its bindings, for fragments, and for the order among areas and rooms. `OBJECT` is an unmanaged object. `ego`, or a managed object, is a source-located error at the argument, with a note. **`ego` needs a `view`,** as it does for everything in [Scripted reactions](#scripted-reactions): without one it has no place and no body, so `on touch` is a source-located error at the handler, with the message and note that `on walk_end(ego)` has.

- Handlers run after those for the ends of walks and plays, objects in declaration order, and before the key handlers. So if `ego`'s reaction ends in the same moment, `ego` has control again in `on touch`, and can be hit.
- Which objects have begun to touch `ego` is settled before any handler of that cycle runs. A handler that moves one of them does not take back the event, and `stop` does not either. A room change does.
- When two objects begin to touch `ego` in the same moment, both events happen. In the example, `ego` no longer has control in the second.
- Everything that `on walk_end` may contain is allowed, including `ego.move_to`, for a touch that takes `ego` elsewhere.

**Rooms, saving and restarting.** Entering a room starts afresh.

- **The first check is made in the moment of entry,** after all the `on enter` handlers, of areas and of the room, and before anything moves. So it finds every object where `show` put it, even one that a `walk_to` in the same handler sends away at once.
- If the two touch then, that is a beginning, and `on touch` runs in the same moment, after the `on enter` handlers. So a game should not show an object where `ego` comes in, unless it means to.

Saving and restoring keep who is touching and what is left of the 10 cycles.

**On AGI.**

- **The overlap** is worked out from `get.posn` of both and the widths, which are constants. The sums are compared as `x + width > other x`, and must not pass 255, so views too wide for that need the terms arranged differently.
- **`distance`** only saves time. It gives the distance between the middles of the bottom rows of two objects, along x and y together, or 255 if one is not drawn. One such instruction and one test are enough while the two are far apart or the object is not shown. It cannot decide the overlap itself: it rounds the middle of the cel being shown down, so for cels 7 and 16 wide, side by side, it gives 12 with the narrow one on the left and 11 with it on the right. The bound it is compared with allows for that, and for the widest cel of each.
- AGI's own test for objects in each other's way, which the backend turns off for every object, only stops them, and tells the game nothing.
- **Where.** The code goes into the logic of each room that has such a handler, for its own objects, after the code that runs on entry, which is in the same cycle, and before the handlers. The interpreter moves objects only after the logic has run. Other rooms, and games without `on touch`, are the same bytes as before.
- **Storage.** For each object, one variable for the cycles left and one flag for the event, for as long as `ego` is in the room, and some shared temporary variables.
- **Widths** are known when the game is compiled. If `ego` can have views of different widths, the code tests which one it has.
- **Cost.** One object takes 98 bytes in the room's logic, besides its handler. At XT speed in DOSBox-X, it takes about 1 millisecond of each cycle while the object is far away, and 4 to 5 while it is touching, of the 100 a cycle takes at normal speed (see [the backend](agi-backend.md#contact)). Nothing was measured on physical hardware.

**Decisions.** The maintainer accepted Stage 3 with these choices:

1. One event, `on touch(OBJECT)`, and no query such as `ego.is_touching(OBJECT)`. A query alone would not do, as nothing in a game runs in every cycle to ask it. It can be added when a game needs it.
2. The 4 rows and the 10 cycles are fixed. Playing the first games with it may show that other numbers are better. A property of the object for either can be added later without changing games that do not have it.
3. A body starts at `x()` and has the width of the view's first cel, not of the cel being shown.
4. The protection is part of when two begin to touch, not a separate statement or timer. It is for each object, not for `ego` as a whole.
5. Only `ego` touches things. Two other objects do not notice each other, and managed objects cannot be touched.
6. The game chooses which way `ego` is pushed, from `x()` and the widths it knows. There is no query for the side or for a width.

**Testing.** On interpreter 2.936 and ScummVM, with a small test game: touching from each side, from in front and from behind, at exactly 4 and 5 rows; the last pixel of overlap and the first without, on the left and on the right, for bodies of odd and even widths, while cels are shown that are wider and narrower than the body, by odd and even numbers; pushing away from the middle, with bodies of different widths; a view of another width set on the way; an object slower than, as fast as and faster than the knockback, and one that stands still; `ego` standing inside an object; apart for 9 and for 10 cycles; two objects at once; a touch in the moment in which a reaction, or a leg of a patrol, ends; a touch while `ego` is held; one on arrival, on a first and a second visit, with an object that `on enter` shows overlapping `ego` by one pixel and sends away at once; an object not shown, and one shown on top of `ego`; `ego.move_to` in the handler; handlers in an area and its room; saving, restoring and restarting while touching; and games without `on touch`, which must not change. The compiler's tests also cover the errors, including `ego` without a `view`.

**Implementation.** #202 is the compiler and its [test game](research/agi-scripted-motion/README.md#contact-in-questive). The example (#203) is [a crab](examples/the-crab/README.md) that knocks a sailor over. The Dino Family demo can then let Zza himself knock Graham back, in place of F4.

## Future game-wide initialization

A possible future game-level `on start` handler complements, rather than replaces, the declarative starting location in `ego.location`. It would run once when starting or restarting a game, before the initial room's `on enter` handler. Restarting is semantically equivalent to starting a new game for this purpose. Room entry handlers still run on ordinary room entry, including initial entry; restoring a saved game is not a new game and must not rerun game-wide initialization.

Illustrative future syntax (not accepted for M1):

```text
on start {
    print("Welcome to Uncle Fatty!");
}
```

Exact initialization ordering relative to other world and area initialization, and the handler's supported operations, remain open. No game-level handler is required for M1, and this proposal does not lift the language feature freeze.

## Built-in functions

Accepted for M1 (#2), as the only new language features needed for a minimal game:

- `print(text)` displays `text` in a message window and waits for the player to dismiss it. In M1, the argument must be a string literal. Since #52, the literal can show the values of bindings (see [String interpolation](#string-interpolation)).
- `quit()` ends the game immediately, without asking for confirmation.

Built-ins use ordinary function call syntax. A call used as a statement ends with a semicolon. Operations on an object are methods instead, as in `crab.show(104, 128);` (see [Decorative animated objects](#decorative-animated-objects)) and `shell.move_to(ego);` (see [Moving objects and testing where they are](#moving-objects-and-testing-where-they-are)). Like other functions, built-in names have no sigil. Still open: whether built-in names are reserved or are predefined library symbols that can be shadowed, string literal escapes other than those of [String interpolation](#string-interpolation), and text that is not a string literal, or is formatted in other ways.

A string literal denotes literal text, not an interpreter format string, apart from its interpolations (see [String interpolation](#string-interpolation)). For example, `print("The variable is called %v42.");` must display the characters `%v42`, not interpolate AGI variable 42. The backend must escape interpreter-specific formatting where supported, or emit a source-located compilation error for text it cannot preserve. Ordinary percent signs are literal text too, including an unrecognized formatting sequence or a trailing percent sign.

### String interpolation

Accepted for #52, before M7, as the [investigation](research/agi-interpolation.md) recommends: a string literal can show the values of bindings, as in Perl. It is part of the syntax of every string literal, and each place a string literal is used says whether it may interpolate: the text of `print` may, and a resource's `file` path may not.

```text
var $dollars = 10;
var $visits = 4;
let $rich = $dollars > 5;
print("You have $dollars dollars.");    // You have 10 dollars.
print("Your ${visits}th visit.");       // Your 4th visit.
print("Rich: $rich. It costs \$5.");    // Rich: true. It costs $5.
```

**Syntax.**

- In a string literal, `$` followed by an ASCII letter or `_` starts an interpolation. Its name is every ASCII letter, digit and `_` that follows, as for a binding in an expression, so `"$dollars."` interpolates `$dollars` and `"$dollars_2"` interpolates `$dollars_2`.
- `${name}` delimits the name explicitly, for text that would otherwise continue it, as in `"${count}th"`. The braces hold exactly a name, without `$` or spaces.
- `\$` is a dollar sign and `\\` a backslash. Any other backslash is a source-located error, reserved for future escapes.
- Any other `$` is a source-located error: one followed by a digit, a space, punctuation, the closing quote or a `{` that does not start `${name}`. The error suggests `\$`. So `"It costs $5."` is an error, and every `$` in a string is either an interpolation or written `\$`, leaving `$` followed by a digit free for a later meaning.

**Meaning.**

- An interpolated name is resolved exactly as the same binding used in an expression at that point: the same lexical scope, shadowing, declaration before use and area rules, with the same source-located errors, located at the name in the string.
- An integer is shown in decimal, with no padding and no sign. A boolean is shown as `true` or `false`.
- The value shown is the binding's value when the text is displayed. A `let` whose value is worked out at run time shows the value it was given when it was initialized; its initializer is not worked out again. Whether a value known when the game is compiled is substituted then is the target's business, as it cannot be observed.
- A string with no interpolations and no escapes means what it did before.

**Not part of this.** Expressions in strings, such as `"${score + 1}"`, string values and bindings, concatenation, padding and other number formats, a `%`-style format syntax and localization are separate design topics. A literal `%` is still rejected by the AGI 2 target (see [Percent signs on AGI 2](#percent-signs-on-agi-2)).

**AGI 2.** A value known when the game is compiled becomes text in the message. An integer binding becomes the interpreter's `%vN`. A boolean binding is copied into one of the interpreter's strings, `s1` to `s11`, with `set.string` just before the `print`, and becomes `%sN`; a binding used more than once in a message is copied once. So a message can show at most 11 different booleans whose values are not known when the game is compiled; more is a source-located error. A digit or `|` that follows a `%vN` or `%sN` in the finished message, from any segment, is written with a `\` before it, which the interpreter would otherwise read as part of the sequence. A message that could show more than 569 characters, counting an unknown integer as 3 and an unknown boolean as 5, is a source-located error, with or without interpolations: the original interpreter's formatter can write past its buffer beyond that, and stops. This was checked on 2.936 and ScummVM; the details are in [the investigation](research/agi-interpolation.md).

### Leaving a game

Accepted for M2 (#23): every game gives the player a way to leave it, provided by the target rather than written in the source. On AGI it is Alt+Z, the key Sierra's own games use, and the interpreter asks for confirmation before quitting. This needs no language feature, and it does not change `quit()`, which still ends the game without asking. A game-defined way to leave, such as a menu or a parsed `quit` command, comes with the features it needs. The AGI details are in [agi-backend.md](agi-backend.md#leaving-a-game).

### Saving, restoring and restarting

Accepted for M4 (#37), like leaving a game: saving, restoring and restarting are provided by the target, with no language syntax and no game-specific interface. On AGI they use the interpreter's standard interfaces: F5 saves and F7 restores with the usual dialogs, F9 restarts after the interpreter asks for confirmation, and Alt+Z still quits. The single-slot "simple save" mode of the original interpreter was investigated and is not used, because on 2.936 it still prompts on the first save of a session, prompts for a disk on every save and restore from a floppy, and behaves confusingly when there is no save (see [the investigation](research/agi-save-restore.md)). The keys were checked on the NuXT. Restoring keeps all global and room values and the interpreter's state without initializing anything or running `on enter`, restarting initializes a fresh game, and a restart keeps the saves; these were checked on 2.936 and ScummVM (see [agi-backend.md](agi-backend.md#saving-restoring-and-restarting)).

How authors might control saving and restoring later, state that persists across a restore, and save policies are separate design topics, not part of M4.

### Percent signs on AGI 2

Accepted for M1 (#2, #14): the AGI 2 target rejects `%` in message text with a source-located compilation error, and encodes a backslash as two backslashes. This is a limitation of the AGI 2 interpreter, not of the Questive language: `%` remains ordinary literal text in Questive strings, and other targets, or a later AGI 2 implementation, may display it.

NAGI's reconstructed formatter (`src/ui/msg.c`, `r_display1f93`) suggested that ordinary AGI print messages use backslash to escape the next byte, so the plan was to escape every percent sign and backslash. Testing on the original interpreter 2.936 showed that this is not enough (details in [agi-backend.md](agi-backend.md#message-text)). The backslash escape works for backslashes and for `%v42`, but the interpreter then formats the displayed text a second time, printf-style: an escaped `%x` or `%d` is displayed as a number, `%s` as a string, and an escaped trailing `%` reads past the end of the message. Doubling does not help, because `\%\%` is displayed as `%%`. No encoding is known to display a percent sign reliably, so it is rejected rather than risk displaying the wrong text. ScummVM displays all of these cases literally, so it is not sufficient evidence of compatibility.

Later work, not required for M1: whether some `%` sequences are safe on 2.936 (#17), and how the AGI 3 interpreter (3.002.149) behaves (#18). NAGI also uses `@` as an escape in certain save/restore contexts; do not assume a single escape character across interpreter profiles and message contexts.

Literal text semantics do not imply control over interpreter word wrapping, spacing at wrap boundaries, or message-window layout. Diagnosing text that cannot fit a target message window remains an open implementation item, not a comprehensive M1 layout-validation requirement. The AGI 2 target does reject a message that shows more than 569 characters, which can stop the original interpreter (see [agi-backend.md](agi-backend.md#message-text)).

Interpolations and the `\$` and `\\` escapes are described in [String interpolation](#string-interpolation). They do not change this rule: a `%` written in a string is still rejected by the AGI 2 target, and the values the target substitutes are digits and letters.

The smallest complete game:

```text
object ego {
    location = hello;
}

room hello {
    on enter {
        print("Hello, World!");
        quit();
    }
}
```

On AGI, `print` compiles to the interpreter's `print` command, with the text in the logic's message table, and `quit()` compiles to `quit(1)`, which quits without a prompt. These mappings belong to the backend, not to the language.

## Language and world model

The language should support logical object identity independent of interpreter resource IDs. Rooms are locations; objects may belong to rooms, actors, or containers. [Traits](#traits-and-object-state) supply reusable properties, state and behavior. Actions can be overridden while retaining access to default behavior.

Logical objects and graphical objects need not correspond one-to-one. A refrigerator can be part of a background picture, have a separate animation, and contain multiple portable objects. A character can use several views while representing a single logical actor.

Illustrative syntax (not a commitment):

```text
object tackle_box : Container, Openable, Lockable {
    location = cabin;
    key = small_key;
    $open = false;
    $locked = true;
    description = "A battered metal tackle box.";
}

object fishing_hook {
    name = "a fishing hook";
    location = tackle_box;
}
```

Common behaviors should be provided by the standard library rather than hardcoded into every game. Possible library concepts include portable objects, containers, supporters, doors, locks, scenery, actors, food, wearable objects, and interaction regions. These are candidates, not all MVP requirements.

Mutable state, static properties, and derived properties should be distinguished. Static descriptions and relationships should not consume runtime variables unnecessarily.

### Objects, locations and inventory

Accepted for M8 (#107): objects other than `ego` have logical locations, can be carried, and can be placed in rooms, where they are drawn automatically. Built-in typed commands let the player take and drop them (see [Built-in commands](#built-in-commands)).

```text
view shell_view {
    file = "art/shell.agv";
}

object shell {
    name = "a seashell";
    words = "shell", "seashell";
    location = beach;
    view = shell_view;
    x = 110;
    y = 142;
}

object candle {
    name = "a stub of candle";
    words = "candle";
    location = ego;
}
```

- **Locations.** An object other than `ego` is in a room, carried by `ego`, or nowhere: out of play, but not destroyed, so it can be moved back. Its `location` property gives where it is when a game starts, and names a room or `ego`. Without `location`, it starts nowhere. Objects inside other objects, such as containers and supporters, wait for traits and the standard library (M10, M11). `ego`'s own `location` is unchanged: it names the starting room, and is required.
- **Inventory names.** `name` is a string literal, the name the inventory shows, such as `"a seashell"`. It is distinct from the declared name, `shell`, and from the object's words. Only an object with a `name` can be carried: it is *portable*. It may be used for descriptions in later milestones. It cannot contain interpolations. The target limits its length and characters, and how many objects can be portable, so that every set of carried objects fits its inventory: on AGI, 44 (see [the inventory screen](research/agi-inventory-input.md#the-inventory-screen)).
- **Words.** `words` is a comma-separated list of one or more string literals, the nouns the player can type for the object, such as `words = "shell", "seashell";`. It is a list in a declaration's property, not a general list type. Declared names never become words, so the player cannot refer to `gull_1`. An object without `words` cannot be named in a command, but scripts can still move it. Each word starts with an ASCII letter and continues with ASCII letters and digits, and words are matched without regard to ASCII case: `"Shell"` and `"shell"` are the same word. The target may limit their length and number (on AGI, see [WORDS.TOK](research/agi-inventory-input.md#wordstok)). One word cannot name two objects: a word that two objects share, after case is ignored, is a source-located error at the second, with a note at the first. This is an M8 restriction, not a permanent rule of the language. A word that is also a command word or an ignored word (see [Built-in commands](#built-in-commands)), or repeated in one object's list, is an error too. Multi-word nouns, adjectives and disambiguation are future work.
- **Placed objects.** An object with a `view` whose location is a room has a position there: `x` and `y`, which follow the rules of [Decorative animated objects](#decorative-animated-objects) for coordinates and animation, and are set together. While the player is in the object's room, the object is drawn: on entry, at its location and position once every `on draw` has run, together with `ego`, so it is there in the room's first frame; and at once when a statement in any other handler moves it into the current room. Moving it out of the current room, including taking it, erases it at once. A placed object is drawn as unmanaged objects are: `ego` walks through it, and the target may move it to a nearby position where it can stand.
- **Positions persist.** An object's position is part of its state, like its location. It is kept when the player leaves and comes back, and across saving and restoring; restarting gives every object its declared location and position again. `x` and `y` need a `view`, as only a drawn object has a position. An object with a `view` that starts in a room needs `x` and `y`; one that starts carried or nowhere may have them, as the position it takes if moved to a room without coordinates.
- **Managed and unmanaged objects.** Every object other than `ego` is either *managed*, with the location, inventory and placement described here, or *unmanaged*, a visual element shown only by `show` (see [Decorative animated objects](#decorative-animated-objects)). Managed is the default: `object shell { ... }` and `managed object shell { ... }` both declare a managed object, and `unmanaged object gull_1 { view = gull_view; }` an unmanaged one. Interactive objects that persist are the normal object model, in the spirit of Inform 6, and decoration is the exception that has to be asked for.
  - `managed` and `unmanaged` are contextual keywords, recognized only before `object`, so they remain available as names.
  - The classification is fixed by the object's first declaration, in effective declaration order: its modifier, or managed without one. A later fragment without a modifier has the same classification, even if it is unmanaged. A later fragment may repeat the same modifier; a different one is a source-located error, with a note at the first declaration. The classification is worked out over the merged declaration before any use is checked.
  - It is never inferred from properties, handlers or uses. Instead, these are source-located errors that suggest the other declaration:
    - on an unmanaged object: `location`, `name`, `words`, `x`, `y`, an `on take` or `on drop` handler, or any location method, including as the argument of `ego.has`;
    - on a managed object: `show`.
  - An unmanaged object needs a `view`, as decorative objects always have. A managed one need not have one, so a portable object can be entirely textual, and it may start nowhere.
  - `ego` keeps its own rules and is neither: `managed object ego` or `unmanaged object ego` is a source-located error.
  - This changes the meaning of `object NAME { view = ...; }`, which was decorative before M8. Questive is pre-MVP, so this is a deliberate breaking change: existing decorative objects become `unmanaged object`, and their games compile to the same files as before. Traits (M10) remain free to be designed independently.

#### Moving objects and testing where they are

Objects are moved and tested with built-in methods, which follow `show` (see [Decorative animated objects](#decorative-animated-objects)):

| Method | Kind | Meaning |
|---|---|---|
| `OBJECT.move_to(ROOM);` | statement | Moves the object to the room, keeping its position. |
| `OBJECT.move_to(ROOM, X, Y);` | statement | Moves the object to the room and sets its position. |
| `OBJECT.move_to(ego);` | statement | Gives the object to the player. |
| `ego.move_to(ROOM);`, `ego.move_to(ROOM, X, Y);` | statement | Moves the player to the room (see [Moving ego to a room](#moving-ego-to-a-room)). |
| `OBJECT.remove();` | statement | Moves the object nowhere. |
| `OBJECT.is_in(ROOM)` | expression | Whether the object is in the room. |
| `OBJECT.is_in(ego)` | expression | Whether the player carries the object. |
| `OBJECT.is_nowhere()` | expression | Whether the object is nowhere. |
| `ego.has(OBJECT)` | expression | The same as `OBJECT.is_in(ego)`. |
| `ego.set_view(VIEW);` | statement | Changes the view `ego` is drawn with (see [Changing ego's view](#changing-egos-view)). |

- Methods that change state are statements, and return nothing. Methods that return a value are boolean expressions without side effects, usable wherever a boolean expression is, including conditions, initializers and `on draw`. This extends M5.5, where every method call was a statement. A query is never [compile-time known](#values-and-expressions).
- The receiver and arguments are names, checked when the game is compiled: `OBJECT` names an object other than `ego`, and `ROOM` a room. `ego.has` and `ego.set_view` (see [Changing ego's view](#changing-egos-view)) are the only methods whose receiver is `ego`. A wrong kind of name, the wrong number of arguments, or a location method on an unmanaged object is a source-located error.
- `move_to(ego)` needs a portable object, one with a `name`. `move_to(ROOM, X, Y)` needs an object with a `view`. `X` and `Y` are compile-time-known integers, as for `show`, checked against the object's view in the same way. Positions worked out as the game runs are not part of M8, except for dropping (see [Built-in commands](#built-in-commands)).
- `move_to(ROOM)` without coordinates keeps the object's position: the one declared, or the last one given by `move_to` or by dropping. For an object with a `view` that declares no `x` and `y`, it is a source-located error, since the object might not have a position yet; such an object is moved to a room with coordinates, or dropped. So a visible object never silently loses its position or its visibility.
- Moving an object to where it already is, such as `move_to(ego)` on a carried object, is not an error. If it is in the current room, a new position takes effect at once.
- These statements can be used in every handler, including the handlers of [Built-in commands](#built-in-commands). Outside `on draw`, a move into, out of or within the current room changes what is on the screen before the next statement runs. Since M8.7, `ego.move_to` moves the player to another room (see [Moving ego to a room](#moving-ego-to-a-room)).
- **Moving objects in `on draw`.** A move in `on draw` changes only the object's location and position, which later statements and queries see. Nothing is drawn or erased against the previous room's scene, and no position is adjusted against the wrong picture. Once every `on draw` handler of the room has run, the room is prepared from the final state: the chosen picture, `ego`, and every managed object then in the room, at its final position. Only then is the scene shown, once, so a move in `on draw` is never seen happening.

#### Starting, saving, restoring and restarting

- **Starting.** When a game starts or restarts, every managed object has its declared location and position before any global binding is initialized, so `var $had_candle = ego.has(candle);` sees a candle that starts carried. This holds on every target, however it stores the starting state. Area and room initializers run later, at their steps of the [transition lifecycle](#areas-and-runtime-lifetime), and see every move made before them, including those made by earlier handlers.
- **Restoring** a saved game brings back every object's location and position, and the scene with the placed objects drawn where they were, without running any initializer or handler.
- **Restarting** returns every object to its declared location and position, as on a new game.

### Traits and object state

Accepted for M10 (#224): objects can have state of their own, and share properties, state and behaviour through *traits*. All of it is implemented for AGI 2 (see [the AGI backend](agi-backend.md#traits)). [Tutorial chapter 11](tutorial/11-under-lock-and-key/README.md) teaches them, and [the two lamps](examples/the-two-lamps/README.md), [the night watch](examples/the-night-watch/README.md), [the lighthouse stores](examples/the-lighthouse-stores/README.md) and [the lamplighter](examples/the-lamplighter/README.md) are examples.

```text
trait Lamp {
    var $lit = false;

    method light() {
        if $lit {
            print("It is burning already.");
        } else {
            $lit = true;
            print("It glows.");
        }
    }

    on light {
        self.light();
    }
}

object lantern : Lamp {
    name = "a lantern";
    words = "lantern";
    location = beach;
}

object torch : Lamp {
    name = "a torch";
    words = "torch";
    location = cove;

    method light() {
        print("You strike a match.");
        Lamp::light();
    }
}
```

`light lantern` prints `It glows.`, and `light torch` prints `You strike a match.` first, as the trait's handler calls the torch's own method. Lighting one leaves the other unlit. The verb `light` is declared as [usual](#verbs).

There are no classes, and no hierarchy of objects. The interpreter facts behind this are in [the research](research/agi-traits.md).

**State.**

- An object or a trait can have bindings, with `var` and `let`. A trait's belong to the object that has the trait: **each object has its own.** An object does not need a trait to have state.
- They last for the whole game. They have their first values before anything else runs, and again after a restart, and are saved and restored.
- **The first value must be known when the game is compiled.** So there is no question of the order in which objects are set up. A `let` takes no storage.
- An object, or a trait, can start with another value than its trait gives: `$lit = true;`, where a property would be. For a `let` it is an error. [What an object gets](#what-an-object-gets) says which value counts when several traits give one.
- An object's handlers and methods use its bindings, and its traits', by their plain names. A trait's see its own bindings and those of the traits it has, and not the object's. All of them shadow global bindings.
- **Where a binding is visible.** One that an object or a trait declares itself is visible from its declaration onwards, as in any scope. One that comes from a trait is visible everywhere in the object or trait that has it, in all of its fragments, wherever the trait is declared and whichever fragment lists it. So a handler can use `$lit` before `trait Lamp` in the source. It also means that adding a trait in a later fragment can change what a name in an earlier one refers to, from a global binding to the trait's, as the traits an object has are worked out over all of its fragments first.
- **Other handlers name the object:** `lantern.$lit` can be read and assigned wherever a global binding can be. So a room can describe a lit lamp, and a gust of wind can put it out. In a string, copy it to a `let` first.
- **Order.** As an object can be named before it is declared, so can its bindings: a handler, or the initializer of an area's or a room's binding, can use `lantern.$lit` wherever the lantern is declared. The first values of global bindings and of objects' are worked out in effective declaration order, so there `lantern.$lit` can only be used after its declaration. Otherwise two of them could each need the other's. What an object gets from a trait counts as declared where the trait declares it, for others, and is worked out before anything of the object's own that needs it. If an object and its traits give two first values that need each other, it is an error.
- **`ego` cannot have bindings.** A global one does the same.

**Declaring and having traits.**

- `trait NAME { ... }` is a top-level declaration, with a name in `PascalCase` by convention. It can hold what an object can: properties, bindings, methods and handlers.
- A trait is not in the world. It has no location of its own, cannot be moved or shown, and has no effect until an object has it. It is checked even if no object does, except that what needs `ego` to have a `view` is checked [only for objects that have it](#checking-for-a-view).
- `object NAME : TRAIT { ... }` gives an object a trait, and `trait NAME : TRAIT { ... }` gives one trait another. Either can list several, as in `object tackle_box : Container, Openable, Lockable`. Listing one twice is an error, and so is a trait that has itself, directly or through others.
- **What can have traits:** managed and unmanaged objects. A trait is neither. What it gives is checked in each object, so a trait with a `location` is an error for an unmanaged object, at the object, with a note at the trait's `location`. `ego`, rooms and areas cannot have traits yet.
- Traits, like rooms and objects, can be named before they are declared, and can be [reopened](#open-named-declarations). Each fragment of an object or a trait can list more traits.

<a id="what-an-object-gets"></a>**What an object gets.** Everything in its traits, and in the traits they have, unless something replaces it:

- An object's own property, method or handler replaces its traits', and a trait's replaces those of the traits it has. A property is replaced whole, so an object's `words` are not added to its trait's.
- Handlers are the same if they have the same event or verb, and the same second object, or both have none.
- **Traits that disagree are an error.** If two of an object's traits have the same method or handler, or give a property different values, and neither replaces the other's, it is a source-located error at the object, with a note at each. The order they are listed in never decides. The object settles it by having its own. The same holds for a trait that has several. Two values that are the same do not disagree.
- **First values follow the same rule** as properties. If `A` and `B` both have `Lamp`, and `A` starts `$lit` as `true` and `B` as `false`, an object with both has one `$lit`, and it is an error until the object gives it a first value of its own. If only `A` gives one, that is the value, as `A` replaced `Lamp`'s on purpose.
- **A property's type cannot be settled that way.** If two traits [declare a property](#trait-properties) of the same name with different types, no value could suit both, so it is an error at the object, with a note at each, whatever value the object gives. With the same type they are one property, and its value serves both: the object's, or the one the traits give if they do not disagree.
- **A trait reached in two ways counts once,** such as when `Openable` and `Lockable` both have `Fixture`, and the object has one copy of its state. If only `Openable` replaces a method of `Fixture`, the object gets that one: `Openable` replaced it on purpose, so the two do not disagree.
- **State cannot be replaced.** Two different bindings of the same name in one object, from two traits or from the object and a trait, are an error. Merging them would break the code that uses them. Telling them apart by their trait may be added later.
- Rules about a whole object, such as that it needs `x` and `y` together, apply to the result.

**Methods.**

- `method NAME() { ... }` in an object or a trait declares one. In M10 a method has no parameters and returns nothing, and a call is a statement.
- `self.light();` calls the current object's method, whether it comes from the object or a trait. `lantern.light();` calls a named object's, and can be used in any handler. An object without the method is a source-located error.
- **`Lamp::light();`** calls the one `Lamp` supplies, on the current object and its state, even if the object replaces it. It can be used in the methods and handlers of an object or a trait that has `Lamp`, directly or through another trait, and is an error anywhere else, including in `Lamp` itself. If `Lamp` has the method from another trait, it calls that.
- **A method cannot call itself,** directly or through others. Which method each call runs is known when the game is compiled, so this is a source-located error. It is worked out for each object: if `Lamp::light` called `self.light()`, it would be an error for the torch, whose own method calls it back. A method that nothing can call, as the object replaces it and never names its trait, is not looked at.
- A method can use its object's bindings and the global ones, and no others: not those of a room it is called from.
- `default();` is an error in a method, which can run when there is no command. A handler can call it before or after a method.
- A method can do what the handler that calls it can. A statement that handler may not have, such as a picture change in a command's handler, is an error, with a note at the call. If a method moves `ego` to another room, it ends, and so does the handler that called it.
- A method cannot have the name of a built-in one, such as `move_to`, or of one of its object's properties. It can have the name of a verb.
- A trait's method can use `self` as a managed or an unmanaged object. Whether an object can do what its method asks, as with `self.show(10, 90);`, is checked for each object.
- `ego` cannot have methods yet, as it cannot have traits.
- A method's code counts as written where it is called, so the blocks it is in there can be nested at most 64 deep. One handler can run at most 4096 calls, counting those in the methods it calls.
- A method that nothing calls has the same errors as one that is called, except those that depend on what calls it or on what each object gives a trait. It can count on a view that any method gives `ego`.

**Handlers.**

- Once an object has what its traits give it, the [list for verbs](#verbs) applies as if it were all written in the object. So `on unlock(brass_key)` from a trait still comes before a plain `on unlock` in the object, as it is more specific. `default();` still means the verb's default, never a trait's handler.
- **A handler that is replaced cannot be called.** A trait whose behaviour is worth extending puts it in a method, as `Lamp` does, and an object replaces or calls that. The library's traits (M11) should do so.
- If one declaration has the same handler in several fragments, they all run, as now. A second method of the same name in one declaration is an error.

**`self`** is the object that a method or a handler belongs to, in a trait or in an object. It can be used wherever an object's name can: `self.move_to(ego);`, `ego.has(self)`. An object, room, area, picture, view or trait cannot be called `self`.

<a id="trait-properties"></a>**Properties for objects to fill in.** A trait can declare a property of its own, which each object gives a value:

```text
trait Lockable {
    property key : object;
    property locked_text : string = "It is locked.";

    var $locked = true;

    on examine {
        if $locked {
            print(self.locked_text);
        } else {
            default();
        }
    }

    on unlock(self.key) {
        $locked = false;
        print("The lock clicks open.");
    }
}

object sea_chest : Lockable {
    words = "chest";
    location = cave_mouth;
    key = brass_key;
}
```

- `property NAME : TYPE;` declares it, and `= VALUE` gives it a value for objects that give none. An object without a value for one is a source-located error at the object. A trait can give a value to a property of a trait it has.
- The type is `object`, `room`, `view`, `string` or `integer`. The value is a declaration's name, a string literal without interpolations, or an integer literal. It cannot be another property, `self` or `ego`.
- A property never changes as the game runs, so it takes no storage. What changes is a binding.
- `self.NAME` is its value, wherever that kind of value can be written, including as the second object of a handler. `self.` keeps it apart from a world object of the same name. Handlers are compared by the object it stands for. An object that a property stands for can be used like any other, as in `self.key.remove();`, except that its bindings cannot be used through it yet, as in `self.key.$lit`: which ones it has depends on the object.
- A trait is checked by itself with only the types of its properties known. What depends on their values, such as whether two traits have a handler for the same second object, is checked for each object, and so is what needs `ego` to have a `view`.
- An error in a value, such as a position that is off the screen, is reported where the object gives the value, with a note at the place in the trait that uses it. So each object with a wrong value has an error of its own. If the position is worked out from several values, any of them may be the wrong one, so the error is at the expression, with a note at each value. (#252)
- Only traits can declare properties, as an object can write the value where it is needed. A property cannot have the name of a built-in one, such as `location`.

**Contextual keywords.** `trait`, `method` and `property` are recognized only where they are described here, so they remain available as names.

**Existing games.** A game that uses none of this compiles to the same files as before, with one deliberate exception: `self` is reserved, so a game with a room or an object of that name must rename it. The error says so. A binding called `$self` and a verb called `self` are not affected. Letting a declaration keep the name would make `self` mean different things in different games.

**On AGI.** Everything is settled when the game is compiled, and there is nothing to look up as it runs. A trait's handlers are compiled once for each object that has it, and a method's code is copied to each place that calls it. In [the measurements](research/agi-traits.md#cost-for-each-object), three handlers cost about 108 bytes for each object. A method that no one calls costs nothing. Each `var` that is used takes a variable or a flag for each object, and running out is an error, as for other bindings.

**Not in M10.** Each needs a design of its own:

- parameters and return values for methods;
- traits for `ego`, rooms and areas;
- handlers for any object with a trait, such as `on unlock(Key)`, and tests of whether an object has one;
- variables that hold objects, and objects made as the game runs;
- the library's own traits, such as `Container` and `Openable` (M11).

## Parser and actions

The player types commands, and the game's objects, rooms and areas respond to them. [Built-in commands](#built-in-commands) describes the commands every game has, and [Verbs](#verbs) those an author declares.

Pronouns, multiple-object commands, adjectives and asking which object was meant are not part of the MVP; each needs its own investigation. Containers, doors and reachability wait for traits and the standard library (M10, M11).

### Built-in commands

Accepted for M8 (#107), bringing basic typed commands forward from M9: the player can type commands to take, drop and list objects. Author-declared verbs and grammar, and commands handled by rooms or areas, remain M9 work.

| Typed | Meaning |
|---|---|
| `take NOUN`, `get NOUN` | Take the object. |
| `drop NOUN` | Drop the object. |
| `inventory`, `i` | Show the inventory. |

- The player types on the target's input line, and presses Tab to see the inventory too. A game in which no object has a `name` or `words` has nothing to command, and the target may leave its input line off, as games before M8 do. On AGI, the inventory is the interpreter's own inventory screen, which lists the names of the objects carried, or "nothing".
- Commands are matched word by word, without regard to case. `the`, `a` and `an` are ignored wherever they appear, so `take the shell` takes the shell. Nothing else is: there are no other forms, no multiple objects and no pronouns.
- The responses, each printed as a message:

  | Situation | Response |
  |---|---|
  | `take`: the object is taken | `Taken.` |
  | `drop`: the object is dropped | `Dropped.` |
  | `take`: the player already carries it | `You already have that.` |
  | `take`: it is not in the current room | `You don't see that here.` |
  | `take`: it is in the room but not portable | `You can't take that.` |
  | `drop`: the player does not carry it | `You aren't carrying that.` |
  | A word that is not a command word, an object's word or an ignored word | `I don't understand that word.` |
  | Known words in a sentence that is not a command | `I don't understand.` |
  | An empty line, or only ignored words | No response. |

- **Reach.** An object can be taken if it is in the current room and portable. How close `ego` is does not matter; proximity belongs with spatial interaction.
- **Dropping.** The dropped object moves to the current room. An object with a `view` is placed at `ego`'s feet, with its bottom row on `ego`'s and its left edge at `ego`'s left edge, and is drawn at once; if it cannot stand there, the target moves it to a nearby position, which becomes its position. This is the one position worked out as the game runs. A game with a portable object that has a `view` therefore needs an `ego` with a `view`: without one, it is a source-located error at the object's `view`. An object without a `view` is only moved.

#### Overriding take and drop

An object can have `on take` and `on drop` handlers, which replace the default action:

```text
object shell {
    on take {
        default();
        print("You wonder what lived inside it.");
    }

    on drop {
        shell.move_to(beach, 110, 142);
        print("You place the shell beside the boat.");
    }
}

object lantern {
    on drop {
        print("You would rather keep the lantern.");
    }
}
```

- **Checks first.** Before any handler runs, the command makes the basic checks: for `take`, that the object is in the current room and portable, and not already carried; for `drop`, that it is carried. If one fails, the command gives its response, and no handler runs.
- **Complete overrides.** If the object has no handler for the command, the default action runs: `take` moves the object to `ego` and prints `Taken.`, and `drop` drops it and prints `Dropped.`. If it has one, its handlers run instead, and nothing happens implicitly: `on drop` above leaves the lantern carried. A handler may do anything a handler can do, including moving the object elsewhere, removing it, giving it to `ego` or leaving it where it is.
- **Fragments.** An object may have one `on take` and one `on drop` in each of its fragments, and they all run, in effective declaration order, each with its own local scope, following [Open named declarations](#open-named-declarations), unless one moves `ego` to a room, which ends the command and the handlers after it (see [Moving ego to a room](#moving-ego-to-a-room)). A second handler for the same command in one fragment is a source-located error.
- **`default();`** runs the default action, as described above, from within an `on take` or `on drop` handler. It does not run the handlers again. It runs the action at most once per command: across all of an object's handlers for it, only the first `default();` that runs does anything, and later ones do nothing. It does not repeat the checks, and acts on the object as it is when `default();` runs: `default();` in `on take` after `candle.remove();` still gives the candle to `ego` and prints `Taken.`, and in `on drop` it drops the object at `ego`'s feet wherever an earlier statement had moved it. Outside an `on take` or `on drop`, it is a source-located error.
- **Scope.** Objects are top-level declarations, so their handlers see the global bindings declared before them, and the object's own (see [Traits and object state](#traits-and-object-state)), and not area or room bindings. They run in whichever room the player is in.
- **When commands run.** A command is matched and run once, in a room that is fully entered: after the room's entry, including every initializer and `on enter`, and after the room's other work for that moment. Room and area handlers for commands, and broader action dispatch, are M9 work.
- **Changing rooms.** A command typed as the room changes is discarded: it does not run in the room being left or in the room being entered, and it is never run twice. On AGI, the interpreter itself clears the typed input when the room changes (see [Changing rooms](research/agi-inventory-input.md#typed-input)). The player sees the new room, and can type the command again.

M8 adds no `look` or `examine`, no author-declared verbs, no indirect objects or prepositions, no containers, supporters, doors or scenery, no proximity, no pronouns, no multiple objects and no NPCs.

### Verbs

Accepted for M9 (#209), and implemented for AGI 2 (see [the AGI backend](agi-backend.md#verbs)). [Tutorial chapter 10](tutorial/10-the-keepers-logbook/README.md) teaches them, and [the keeper's chest](examples/the-keepers-chest/README.md) is a smaller example.

An author declares a verb with the sentences that mean it and what it does by default. Objects, rooms and areas can respond to it in their own way:

```text
verb look {
    grammar = "look", "look around";
    default {
        print("You see nothing unusual.");
    }
}

verb examine {
    grammar = "examine <object>", "look at <object>";
    default {
        print("You see nothing special about it.");
    }
}

verb unlock {
    grammar = "unlock <object> with <held>";
    default {
        print("That doesn't unlock it.");
    }
}

object chest {
    words = "chest", "box";
    location = beach;

    on examine {
        print("It has a brass lock.");
    }

    on unlock(brass_key) {
        print("The lock clicks open.");
    }
}

room beach {
    on look {
        print("Sand, and an old chest.");
    }
}
```

The interpreter facts behind this are in [the research](research/agi-verbs.md).

**Declaring a verb.**

- `verb NAME { ... }` is a top-level declaration. It needs a `grammar`, and exactly one `default` block, which is what the verb does when nothing else responds. A missing or second one is a source-located error.
- `verb` and `default` are contextual keywords, so they remain available as names.
- **Verbs have names of their own.** A verb's name is only used after `verb` and `on`, so an object, room, area or resource may have the same name: a game can have a verb `light` and an object `light`. A verb cannot have the name of an event, such as `enter`, `key` or `touch`.
- **A verb can be reopened,** like other [named declarations](#open-named-declarations). Each fragment's `grammar` adds sentences to it. Other properties conflict when they are given twice, but sentences add up, as handlers do.
- `take` and `drop` are already declared, with their own `default`. An author can reopen them to add sentences: `verb take { grammar = "pick up <object>"; }`. A sentence of `take` names one `<object>`, and one of `drop` names one `<held>`, as what is dropped must be carried. A `default` there is an error.
- **`inventory` stays entirely built in.** It cannot be reopened, and `on inventory` is a source-located error in objects, rooms and areas. So `inventory`, `i` and Tab always do the same thing.

**Sentences.**

- A sentence is words separated by spaces, and starts with a word. `<object>` stands for an object the player names, and `<held>` for one that must be carried. A sentence has at most two of them, and every sentence of a verb has the same ones in the same order, so that its handlers always mean the same thing.
- Words follow the rules of an object's `words`. The ignored words, `the`, `a` and `an`, cannot be in a sentence, as the player's are dropped before matching. The target may limit a sentence's length: on AGI, 10 words, and what fits on the input line. A sentence that cannot fit, whatever the objects' words, is an error. One that is only too long with some objects, taking the shortest of each one's words, is a warning, so that adding an object with a long word never breaks a verb.
- A sentence must match the whole line. As for the built-in commands, there are no other forms.
- **A line can mean only one thing.** Two sentences that could match the same line are a source-located error at the second, with a note at the first. This includes the built-in commands' sentences, and a word that stands where the other sentence has `<object>` or `<held>` if it is also an object's word. If it is not, the two cannot match the same line: `look around` and `look <object>` can both be declared, in either order, when no object has the word `around`, and `look around` then always means the first.
- **A word can be both a verb's and an object's,** so `light light` can light the light. The words of the built-in commands stay reserved, as they are now.

**What can be named.** `<object>` and `<held>` match managed objects with `words`. An object need not be portable or have a `view`, so scenery needs nothing new: a managed object with `words` and a `location`, but no `name`, can be examined, and `take` answers `You can't take that.`

**When a line is typed,** these are checked in order, and the first that fails gives the response:

| Check | Response |
|---|---|
| Every word is known. | `I don't understand that word.` |
| The line matches a sentence, with an object's word at each `<object>` and `<held>`. | `I don't understand.` |
| Each `<object>` is in the current room or carried. | `You don't see that here.` |
| Each `<held>` is carried. | `You aren't carrying that.` |

The first two checks are about the line only. **The others are made just before the command runs,** after everything that comes before it in the same moment, such as a shortcut's handlers or an `on touch`. They see what those handlers did: if one removes the chest, `examine chest` is answered `You don't see that here.`, and if one takes the key from the player, `unlock chest with key` is answered `You aren't carrying that.`

`take` and `drop` make their own checks, as now and at the same time, instead of the last two. An incomplete sentence, such as `unlock` or `unlock chest`, is answered `I don't understand.`; asking "Unlock what?" is future work, and an author can declare another verb for the shorter sentence.

**Handlers.**

- `on VERB { ... }` responds to a verb, and is allowed in managed objects, rooms and areas. It is written where the first object of the sentence is, so `on unlock` in `chest` responds to unlocking the chest, whatever with.
- `on VERB(OBJECT) { ... }` in an object responds only when `OBJECT` is the second object. It is an error for a verb without a second object. The object is named, as in [`on touch`](#contact), since Questive has no variables that hold objects.
- In a room or area, `on VERB` responds for any objects. A verb without objects can only be handled there.
- An `on` with a name that is neither an event nor a verb is a source-located error.

**Who responds.** Only the most specific of these runs:

1. the first object's `on VERB(OBJECT)` for the second object;
2. the first object's `on VERB`;
3. the room's `on VERB`;
4. the `on VERB` of the innermost area that has one;
5. the verb's `default`.

So a room's `on examine` is for objects that say nothing of their own, and cannot stop an object that does. A way for a room to act before its objects, for example to stop anything being taken while a guard watches, is future work.

- **Fragments.** If what responds has a handler in several fragments, they all run in effective declaration order, as for [`on take`](#overriding-take-and-drop). Handlers are the same if they have the same verb and the same second object, or both have none, and a second one in a fragment is a source-located error, with a note at the first. So one fragment may have `on unlock(brass_key)`, `on unlock(iron_key)` and `on unlock`, and the list above says which responds.
- **`default();`** runs the verb's `default` block, not the next handler in the list, at most once per command. It is an error in the `default` block itself.
- **`take` and `drop`** follow the same list, so rooms and areas can now have `on take` and `on drop`. The checks still come first, and objects' handlers work as before.
- **What a handler may do** is what `on take` may: every statement except assigning `picture`, and `ego.move_to` ends the command. A `default` block may do the same. It is at the top level, so it sees the global bindings declared before it, as an object's handlers do. Room and area handlers see their own bindings too.
- **When commands run** is unchanged: once, in a room that is fully entered, after its shortcuts (see [Built-in commands](#built-in-commands)).

**Testing.** Besides each rule above, the tests cover:

- a sentence with a word where another has `<object>` or `<held>`, declared in both orders, with an object's word there, the other sentence's word, and a known word that is neither;
- a handler earlier in the same moment that moves or removes the object, or gives or takes away the second one, before the command's checks;
- handlers for several second objects, and one for any, in one fragment and in several.

**Existing games.** A game that declares no verb, and has no `on take` or `on drop` in a room or area, compiles to the same files as before. A game with a verb has an input line, even without objects that have `words`.

**`look` and `examine` are not built in.** Each game declares the ones it wants until the standard library (M11) can offer them.

### The standard library

For M11 (#236). Importing the library, `--std-dir` and the licence (#238), the options that list, print and export the library (#239), checking for a view (#240), the verbs and `Described` (#241), `Openable` and `Lockable` (#242), `Door` and `LockedDoor` (#243), and [a tutorial chapter](tutorial/12-off-the-shelf/README.md) (#244) are implemented. [The library's reference](library.md) describes what there is. The library is Questive source that comes with `qvc`: verbs and traits that most adventure games would otherwise declare for themselves. It needs no new language features, and one [change to how traits are checked](#checking-for-a-view). A prototype of it, and what it costs on AGI, are in [the research](research/agi-library.md).

```text
use std::traits::lockable;

object chest : Lockable {
    words = "chest";
    location = cave_mouth;
    key = iron_key;
    description = "It is an old sea chest, bound with iron.";

    method opened() {
        if logbook.is_nowhere() {
            logbook.move_to(cave_mouth);
            print("A book slides out onto the floor of the cave.");
        }
    }
}
```

The player can now examine the chest, unlock, open, close and lock it, and each answers sensibly when it cannot be done.

**The modules.** Each verb and each trait has a file of its own, so a game has only what it asks for:

| Module | What it declares |
|---|---|
| `std::verbs::look` | `look`, `look around` |
| `std::verbs::examine` | `examine <object>`, `look at <object>` |
| `std::verbs::open` | `open <object>` |
| `std::verbs::close` | `close <object>`, `shut <object>` |
| `std::verbs::unlock` | `unlock <object> with <held>` |
| `std::verbs::lock` | `lock <object> with <held>` |
| `std::verbs::traverse` | `enter <object>`, `go through <object>` |
| `std::traits::described` | `Described` |
| `std::traits::openable` | `Openable : Described` |
| `std::traits::lockable` | `Lockable : Openable` |
| `std::traits::door` | `Door : Openable` |
| `std::traits::locked_door` | `LockedDoor : Door, Lockable` |

- **A trait's module imports the verbs it responds to,** and the traits it has. So most games import a few traits, and `std::verbs::look`. Modules that import several others can be added if games turn out to need them.
- **Nothing is imported by itself.** A game that imports none of them compiles to the same files as before.
- **Only verbs and traits.** The library declares no bindings, objects, rooms, pictures or views.
- **`take`, `drop` and `inventory`** stay in the compiler. `read` is left to the game, as the verb is one sentence and one response.
- The verb is called `traverse` because `enter` is an event.

**What the traits do.**

- **`Described`** prints its `description` when it is examined.
- **`Openable`** has `$open`, which starts as `false`. Examining it also says whether it is open.
- **`Lockable`** has `$locked`, which starts as `true`, and a `key`. Open and locked are separate: unlocking does not open it, `open` is refused while it is locked, even if the player has the key, and `lock` is refused while it is open. No other key works. **The player has to be carrying the key,** as the sentences of `lock` and `unlock` have `<held>`. A key that stays in its lock, or that can be used from where it lies, is not something the first library does, and a game can declare verbs of its own for it.
- **`Door`** takes `ego` to the room `leads_to`, at `arrive_x` and `arrive_y`, when the player types `enter door` and it is open. The way back is the game's own, such as stairs with an `on traverse`. Walking into a door does nothing, and a room's exits are not affected.
- **`LockedDoor`** is both. It has one `$open`, as a trait reached in two ways counts once.

**How they are written.** These rules hold for every trait in the library, so that one is learned from another:

- **Every message is a property with a value,** so an object can give its own: `opens_text = "The lid creaks open.";`. A property's text has no interpolations, so the messages do not name the object.
- **A handler only calls a method,** since a handler that is replaced cannot be called (see [Traits and object state](#traits-and-object-state)).
- **What the player tries and what changes are separate methods.** `try_open()` answers the player's command: it prints the messages, and calls `open()` if it can be done. `Lockable` replaces it to refuse. `open()` changes the state and prints nothing, so a game that forces a chest open says so in its own words. `close()`, `lock()`, `unlock()` and `traverse()` are split in the same way.
- **A change that has been made is not made again.** `open()` does nothing if it is open already, and the same holds for `close()`, `lock()` and `unlock()`. `lock()` also does nothing while it is open.
- **What else happens goes in an empty method, a hook:** `opened()`, `closed()`, `locked()` and `unlocked()`. An object fills it in, without replacing `open()`. Each is called exactly once for each change, just after the state has changed, whoever asked for it, and never when nothing changed. As something can be opened again, a hook that lets something out tests whether it has, as the chest's does.
- **`open()` unlocks what is locked,** by calling `unlock()` first. So opening something locked calls `unlocked()` once, and then `opened()` once. If it was not locked, only `opened()` is called. If `unlocked()` locks it again, it stays shut. So nothing is ever both open and locked, unless a game makes it so by giving or assigning `$open` and `$locked` itself.
- **A hook cannot make the change it is called for,** or one that leads to it: `unlocked()` cannot call `self.open()`, as `open()` calls `unlock()`, and a method that calls itself is an error. An object that opens when it is unlocked replaces what answers the player instead: `method try_unlock() { Lockable::try_unlock(); if !$open { self.try_open(); } }`.
- **Traits for the same verb build on each other,** so that an object with both is no error.

**Verbs keep the rules they have.** A game can reopen a library verb to add sentences: `verb traverse { grammar = "climb <object>"; }`. It cannot give it another `default`. To answer differently, it can use `on VERB` in an object, a room or an area, declare a verb of its own instead of importing the library's, or use a library of its own (see below). Letting a game replace a `default` may be proposed later, if these are not enough.

**Clashes.** What the library declares joins the game's own declarations, with no namespace, as any import's does.

- **A library trait cannot be reopened.** A game's `trait Openable { ... }`, with `std::traits::openable` imported, is a source-located error, with a note at the library's trait. It suggests a trait with another name that has it: `trait Creaky : Openable { opens_text = "It creaks open."; }`. Otherwise two unrelated traits would be joined without a word, and a new version of the library could change a game that works. The game's own traits can still be reopened.
- Any other clash is an error as it is now, with a note at the library's declaration: a room called `Door`, or a sentence that can match the same line as one of a library verb's.

<a id="checking-for-a-view"></a>**Checking for a view.** Several statements, such as `ego.move_to` with a position, are an error in a game whose `ego` has no `view`. Importing `std::traits::door` in a game without graphics should be no error, as long as it has no doors.

- **In a trait, what needs `ego` to have a `view` is checked for each object that has the trait,** and not in the trait by itself. The error is at the statement in the trait, with a note at the first object that has it. A handler or a method that the object replaces, and does not call, is not checked for it.
- **Everything else in a trait is still checked by itself,** whether or not an object has it: names, types, properties, and what its handlers and methods may do. So are an object's own methods, used or not.
- This holds for every trait, not only the library's. It allows some games that were errors, and changes nothing for the others.
- It is a change to accepted rules, approved as a narrow exception to the feature freeze, in the review of #237.

**Where it is.**

- **It is built into `qvc`,** and into the compiler for web pages, so that both work with nothing else to install. Its files are ordinary `.qv` files in the repository's `std` directory: `std::traits::door` is `std/traits/door.qv`. [A page of documentation](library.md) describes each verb, trait, property and method.
- **`--std-dir DIR` uses another library instead,** as in `qvc --std-dir ./my-stdlib game.qv -o build`. `use std::traits::door;` is then `DIR/traits/door.qv`. It replaces the whole library: a module that is not in `DIR` is an error, and is never taken from the one built in. So a game can have a library with every message in lower case, or try out a new one.
- **To read it or change it:** `qvc --list-std` lists the modules, `qvc --print-std std::traits::door` prints one, and `qvc --export-std DIR` writes them all to a directory, ready for `--std-dir`. It does not replace files that exist, unless `--force` is given, and changes nothing outside `DIR`: a link inside it is never followed. The first two also work with `--std-dir`, where files that no `use` can name, such as `README.md`, are not listed.
- **Library files import only library files,** as `use std::...;`. Any other `use` in one is an error, so that a library never depends on the game it is in.
- A `use std::...;` that finds no module is a source-located error. It names the modules there are, or the file that is missing from `DIR`.
- An error or a note in a built-in file shows it as `std/traits/door.qv`, with its line. In another library, it is the file's path in `DIR`.
- The compiler for web pages has the library built in too. Giving it another one is left for when a page needs it.

**It can change** with any version of `qvc` until the first stable release (#82), and the changes are recorded with the version. A game that must not change can export the library, and keep it with its source.

**Its licence.** Library code becomes part of every game that uses it, and so does some code that `qvc` writes itself. Neither should get in the way of an author, whatever they do with their game. So the library is original work, under the MIT licence that Questive has, with an exception for compiled games. [`LICENSE`](../LICENSE) has it after the MIT licence. Such a game can be distributed under any terms, without Questive's notices. The library's source, distributed as source, is still under the MIT licence.

**Testing.** Besides each verb, trait and message, and saving, restoring and restarting, the tests cover:

- `open()`, `close()`, `lock()` and `unlock()` called by a game, once and again, in every state, with which hooks run and in what order;
- `open()` on something locked: `unlocked()` once, then `opened()` once, and no message; again, neither; and with an `unlocked()` that locks it again;
- `Door` and `LockedDoor` imported and not used, in games whose `ego` has a `view` and has none, and used in both, where the second is an error at the statement with a note at the object; the same for a game's own trait and each statement that needs a `view`;
- a key that is not carried, and one that is another lock's;
- a module missing from `--std-dir` that is built in, and a game's trait with the name of an imported one.

**Not in M11.** Each needs a design of its own:

- objects inside other objects, and so real containers and supporters, with rules for what the player can see and reach. Until then a chest is `Lockable`, and its `opened()` moves out what is inside;
- doors with two sides that share their state, and doors that open or let `ego` through by walking;
- actors, traits for `ego`, such as `Player`, and conversation;
- messages that name the object;
- libraries written by others, beyond replacing the whole library.

### Keyboard shortcuts

Accepted for #122, as a third single exception to the [feature freeze](#tutorial-driven-development-and-feature-freeze), like [Changing ego's view](#changing-egos-view) for #123, and not a wider lifting of it. A game can give the player keys that run its own code at any moment, without typing a command and without interrupting `ego`'s walking, for example to change which character the player controls, or to change something about the room the player is in:

```text
view keeper_view {
    directory = "art/keeper/";
}

view gull_view {
    directory = "art/gull/";
}

var $hero = 0;

area island {
    // F6 changes the hero, in every room of the island.
    on key(F6) {
        $hero = ($hero + 1) % 2;
        if $hero == 0 {
            ego.set_view(keeper_view);
        } else {
            ego.set_view(gull_view);
        }
    }

    room shore {
        picture = shore_picture;
        var $tide = 0;

        // F8 turns the tide, only on the shore.
        on key(F8) {
            $tide = ($tide + 1) % 3;
            if $tide == 0 {
                print("The tide is out.");
            } else if $tide == 1 {
                print("The tide is coming in.");
            } else {
                print("The tide is in.");
            }
        }
    }
}
```

**The handler.**

- `on key(KEY) { ... }` is a handler, allowed in rooms and areas. It runs each time the player presses `KEY` while the player is in the room, or in a room in the area or in one of its nested areas. It is an ordinary handler: it sees the bindings an `on enter` in the same place would see, and may use every statement an `on enter` may, including `print`, `show` and `ego.set_view`, except that assigning `picture` is a source-located error in it (see [Pictures](#shortcut-pictures) below). `default();` is a source-located error in it, as anywhere outside `on take` and `on drop`.
- A shortcut for the whole game is an `on key` in an area that holds every room. There is no game-wide handler, as there is none for anything else yet (see [Future game-wide initialization](#future-game-wide-initialization)).
- `on key` in an object, or at the top level, is a source-located error.
- Each fragment of a room or area may have one `on key` for each key (see [Open named declarations](#open-named-declarations)); a second for the same key in one fragment is a source-located error at its key, with a note at the first. Different fragments, and different rooms and areas, may each handle the same key.

**Keys.** `KEY` is a key name, not an expression or a binding, written bare: `F1` to `F10`, the function keys. Any other name, or a missing or extra argument, is a source-located error at the argument, listing the names the target accepts. Key names are target-independent; each target says which it can deliver and which it already uses, and the error for a key it cannot give a game says why:

- On AGI, F5, F7 and F9 save, restore and restart the game (see [Saving, restoring and restarting](#saving-restoring-and-restarting)), so `on key(F5)`, `on key(F7)` and `on key(F9)` are errors, and a game can use F1 to F4, F6, F8 and F10. Tab, which shows the inventory, Alt+Z, which quits, the arrow keys, Enter, Escape and the keys typed into the input line have no key names, so they cannot be taken over, and the standard controls and typing behave as before.
- Letters with Ctrl or Alt, and other keys, are left for later: hosts such as ScummVM keep some of them for themselves, and each would need checking on every interpreter.

**When a handler runs.**

- **Once per press.** A press runs the key's handlers once. A key held down repeats at the keyboard's own repeat rate, and each repeat is another press; how fast a target checks for keys can merge presses that arrive close together into one.
- **Order of one key's handlers.** When a key is pressed, its handlers run in the order of the [transition lifecycle](#areas-and-runtime-lifetime)'s entry: the outermost area's first, then each nested area's, then the room's, and within each, its fragments' handlers in effective declaration order, each with its own local scope. Every handler for the key in the current room's area chain runs, unless one moves `ego` to a room, which ends the rest and the keys after it (see [Moving ego to a room](#moving-ego-to-a-room)), so an area's shortcut cannot be hidden by a room; a room that should not respond tests its own condition.
- **Several keys at once.** Presses that a target handles in the same moment run in a fixed order, not the order they were pressed in: the standard controls first, then the shortcuts in ascending key number, F1 before F10, each running all its handlers before the next, then a typed command. Each sees what the ones before it did, so if F6 changes `ego`'s view, F8's handlers see the new view. A handler that moves `ego` to a room ends the moment, and nothing after it runs (see [Moving ego to a room](#moving-ego-to-a-room)).
- **The standard controls.** On a target whose standard controls are keys, as AGI's are, they come first. A game saved at the same moment as a shortcut is saved as it was before the shortcut's handlers ran, and they then run as usual. A restore or a restart that goes ahead discards every other key and command of that moment, so nothing pressed before it is handled in the restored or restarted game. A save, or a quit, restore or restart the player cancels, discards nothing, and the shortcuts pressed with it then run.
- **A fully entered room.** As for typed commands, keys are handled in a room that is fully entered, after its entry, including every initializer and `on enter`, and after the room's other work for that moment. A key pressed and a command entered at the same moment run the key's handlers first. A key pressed while the room changes is discarded, not handled in either room, and a key pressed while a message is shown is taken by the message, not handled.
- **Walking.** Handling a key does not stop `ego`, and changes nothing the handler does not change. A handler that changes `ego`'s view changes it as `ego` walks.
- **Saving, restoring and restarting.** Pressing a key changes only what its handlers change. Restoring and restarting run no key handlers, and keys work the same afterwards; a target does not lose or duplicate its keys across any number of restarts and restores.

<a id="shortcut-pictures"></a>**Pictures.** A key can be pressed any number of times in one visit, and a target may limit how often a room's picture can change in one visit, as AGI 2 does (see [Changing pictures](agi-backend.md#changing-pictures)). So, as in `on take` and `on drop`, assigning `picture` in `on key` is a source-located error. A game that steps through backgrounds, such as a sprite test, gives each background a room of its own and moves `ego` between them, which is designed separately (#143). Changing a room's picture any number of times without leaving it may be added later (#144); it is not part of #122.

**Resources and storage.** `on key` handlers count wherever the game's resources and storage are worked out, as the other handlers of rooms and areas do, and every existing limit applies to them. A handler in an area counts in every room in the area and its nested areas.

- Every view they name is used and packaged, even one no other handler names.
- In each room, the views its key handlers may load, by `ego.set_view`, `show` or moving an object with a view into the room, are counted with the other views the room may load, each view once however many handlers name it.
- Their locals and the values their expressions work out on the way use storage like those of any other handler.

**On AGI.** The AGI backend does this as follows (see [Keyboard shortcuts](agi-backend.md#keyboard-shortcuts)):

- Each key a game handles is mapped once in the whole game, with `set.key`, to an interpreter controller, as the standard keys are, when a new game starts and not again after a restart, which keeps the interpreter's key map (see [the AGI backend](agi-backend.md#saving-restoring-and-restarting)). The map holds at least 39 mappings, so the standard keys and all seven shortcuts fit. Each room's logic tests the controllers of the keys handled in it and its areas, after its entry code and its exits, so entering a room maps nothing.
- The interpreter sets a key's controller for the cycle in which it reads the key, at most once a cycle: repeats beyond one a cycle are dropped, not queued. A held key therefore runs its handlers once a cycle while it repeats, at the slower of the keyboard's repeat rate and the cycle rate, and stops a cycle after it is released. `new.room` clears the controllers, so a press during a room change is discarded (see [Shortcut keys on AGI 2](research/agi-shortcut-keys.md)).
- The standard controls are tested in logic 0 before the room's logic runs, so they come first. A restore that goes ahead clears the controllers and runs logic 0 again (`RestoreGame` in Sierra's `RESTGAME.C`), and so does a restart (`ResetAll` in `INIT.C`), so no shortcut pressed with either runs afterwards. A save, or a cancelled dialog, leaves the controllers set. The room's logic tests the shortcuts' controllers in ascending key number, and the typed commands are handled after the room's logic.
- F1 to F10 reach a game on 2.936 in DOSBox-X and on ScummVM, and F11 and F12 do not (see [Shortcut keys on AGI 2](research/agi-shortcut-keys.md)). The same holds on physical hardware, where the probe and the examples were also run (see [agi-backend.md](agi-backend.md#physical-hardware)).

**Status.** Implemented for AGI 2, and tested with Sierra's interpreter 2.936, with ScummVM and on physical hardware (see [agi-backend.md](agi-backend.md#physical-hardware)). [Keyboard shortcuts](examples/keyboard-shortcuts/README.md) is an example.

Out of scope for #122: changing the room's picture, keys with Ctrl or Alt, key releases and keys held down as states, changing a key's handlers while the game runs, menus, and binding keys to typed commands or to author-declared actions, which belong to M9's actions.

## Graphics and spatial interaction

Rooms reference pictures; actors and animated scenery reference views. The author should be able to define positions, interaction regions, visibility, and proximity checks independently of parser grammar.

Graphics may initially be authored with existing AGI resource editors. Questive should manage symbolic references and packaging rather than require an integrated graphical editor.

### Picture and view resources

Accepted for M2 (#23). A picture or view is a named declaration that gives the file holding its data:

```text
picture beach_picture {
    file = "art/beach.agp";
}

view ego_view {
    file = "art/ego.agv";
}

room beach {
    picture = beach_picture;

    on enter {
        print("You are on a beach.");
    }
}

object ego {
    location = beach;
    view = ego_view;
}
```

**Declarations.**

- `picture NAME { ... }` and `view NAME { ... }` are top-level declarations, like `room` and `object`. Declaring them inside other declarations, or in areas, is not supported yet.
- A picture block takes exactly one property, `file`, whose value is a string literal. A missing `file`, a repeated property or any other property is a source-located error. A view block takes `file` in the same way, or instead `directory` and optionally `palette`, to build the view from PNG frames (see [Views from directories of PNG frames](#views-from-directories-of-png-frames)). Either kind of view can have `walk_from` (see [Keeping the standing pose out of the walk](#keeping-the-standing-pose-out-of-the-walk)). Any other property is an error.
- Each declaration is one resource. Declaring the same file under two names gives two resources.
- Resource names follow the naming conventions (`snake_case`) and share one namespace with the other named world declarations: areas, rooms, objects and traits. Using one name for two different kinds of declaration is an error, so `room beach` and `picture beach` cannot both exist, and neither can `picture beach` and `view beach`.
- Pictures and views are not open declarations. Declaring the same picture or view name twice is an error. Repeating the name of a room, object, area or trait is governed by the [open declaration rules](#open-named-declarations).

**References.**

- A room's `picture` property names the picture shown when the room is entered, unless its `on draw` handler chooses another (see [Choosing a room's picture](#choosing-a-rooms-picture)). `ego`'s `view` property names the view used to display it. In M2, `view` is supported only on `ego`. M5.5 adds decorative animated objects with views (see [Decorative animated objects](#decorative-animated-objects)), and M8 objects placed in rooms (see [Objects, locations and inventory](#objects-locations-and-inventory)).
- Both properties are optional. A room without `picture` draws no background, and an `ego` without `view` has no animated graphical representation. Existing M1 programs therefore compile and run unchanged, and the tutorial can introduce a room background before it introduces an animated `ego`. A room shows an empty black screen when it has no picture once its `on draw` has run, including after a room with a picture (see [Moving between rooms](#moving-between-rooms)). Without an `on draw`, or with one that assigns none, that is a room that declares no `picture`; a room that declares none may still choose one in `on draw` (see [Choosing a room's picture](#choosing-a-rooms-picture)).
- A reference must name a declaration of the right kind. A name that is undeclared, or names a room, object or the other resource kind, is a source-located error. As for rooms, a reference may come before the declaration it names.
- A picture or view that nothing references is a warning. It is still read and validated, but not packaged.

**Files.**

- The `file` path is resolved relative to the directory of the source file containing the declaration, not the current directory or the file passed to `qvc`. A project therefore builds the same way wherever `qvc` is run from, and paths keep working when imports place declarations in other files. A source file reached through a symbolic link resolves paths from the directory of its canonical path (see [Explicit imports and source order](#explicit-imports-and-source-order)).
- Paths use `/` as the separator on every platform. A path cannot contain a backslash, written `\\`, or an interpolation: either is a source-located error, as a path is fixed when the game is compiled (see [String interpolation](#string-interpolation)). `..` components are allowed, so `art/beach.agp` and `../art/beach.agp` are both valid.
- Whether a path is relative is decided by these rules on every host, not by the host's own path rules. An empty path is an error, and so is any path that is not plainly relative: a rooted path (`/art/beach.agp`), a path with a Windows drive prefix, whether absolute (`C:/art/beach.agp`) or drive-relative (`C:beach.agp`), and a UNC-style path (`//server/share/beach.agp`). A name later in the path that starts like a drive prefix (`art/C:beach.agp`) is an error too, so no part of a path can change drives when it is joined on Windows. The tests include these cases and run on every CI platform.
- A file that is missing or cannot be read is a source-located error at the path's string literal.

**File contents are target-native.** For the AGI 2 target, a picture or view file holds a raw, uncompressed AGI resource payload: what WinAGI exports as `.agp` or `.agv`, and what AGI Studio extracts as `PICTURE.NNN` or `VIEW.NNN`. The file's name and extension carry no meaning. The target validates the payload and packages it unchanged, without repairing, converting or re-encoding it. An invalid payload is an error located at the path's string literal, with a note giving the problem and its byte offset within the file. The import contract, including the validation rules and the diagnostics for related formats such as files that still have a `VOL` header, is in [docs/research/agi-resource-import.md](research/agi-resource-import.md#proposed-import-contract). Those rules are target restrictions, not language semantics.

The backend allocates resource numbers. Numbers, and the order in which resources are packaged, are not part of the language, but are deterministic for a given program.

Still open: how one game provides resource files for several targets.

### Views from directories of PNG frames

Accepted for #121, as a single exception to the [feature freeze](#tutorial-driven-development-and-feature-freeze) and not a wider lifting of it. Artists can deliver a view as individual pixel-art frames, one PNG file per cel, and `qvc` builds the view from them directly, without a conversion script or a checked-in native file:

```text
view graham_view {
    directory = "art/graham/";
    palette = strict;
}
```

**Declarations.**

- A view declaration has exactly one of `file`, as in [Picture and view resources](#picture-and-view-resources), and `directory`. Having neither or both is a source-located error. Views with `file` are unchanged.
- `directory` is a string literal naming a directory of frames, resolved like `file`: relative to the directory of the declaring source file, with `/` as the separator, under the same path rules. A trailing `/` is optional. A directory that is missing or cannot be read is an error at the string.
- `palette` is `strict`, the default, or `normalize`. It is only allowed with `directory`; on a view with `file`, or on a picture, it is an error, as is any other value. Pictures do not take `directory`.
- Everything else about views is unchanged: the namespace, references, and the warning for a view nothing references, which is still read and validated in full.

**Frames.**

- Each frame is a file in the directory itself named `LL-CC.png`: a zero-based loop index and cel index, each exactly two decimal digits. `00-00.png` is loop 0, cel 0, and `01-02.png` is loop 1, cel 2.
- Only the directory's own entries are considered; subdirectories, and the files in them, are ignored. An entry whose name does not end in `.png`, compared without regard to case, is ignored whatever it is, so notes, editor project files, folders of old drafts and the like can live beside the frames.
- An entry whose name ends in `.png` is a frame and must be a regular file. Symbolic links are followed, as they are for `file`, so a link to a regular file is a frame. Anything else named like a frame is an error naming it, without trying to read it: a directory or a link to one, a broken link, or a special file such as a FIFO or a device, which could block or never end if it were read. The entries' types are checked when the directory is listed, before any frame is read.
- A file whose name ends in `.png` (in any case) but whose stem is not exactly `LL-CC` is an error, such as `0-1.png`, `00_01.png` or `00-01-old.png`. So is the same loop and cel named twice, for example as `00-00.png` and `00-00.PNG` on a host whose file names are case-sensitive.
- Frames are ordered numerically by loop and then cel, never by the order in which the host lists the directory. The loops must be numbered from 0 with no gaps, and each loop's cels from 0 with no gaps. A missing frame is an error naming it. An empty directory, with no frames, is an error.
- A view needs only one loop of one cel. Nothing requires four loops or any number of walking frames, so a partial animation can be built while it is drawn. By convention, cel 0 of a loop is the standing pose, which is what `ego` shows when it stops (see the [AGI backend](agi-backend.md#ego)), but the language does not require it. It is also a step of the walk, unless the view [keeps it out](#keeping-the-standing-pose-out-of-the-walk).
- Each loop is stored as drawn. `qvc` never infers that one loop mirrors another, so an asymmetric detail such as a bag carried in one hand is kept as drawn. Declaring mirrored loops explicitly is a possible later addition.

**Images.** Each file holds one still image, one cel. An animated PNG (APNG, a PNG with an `acTL` chunk) is an error rather than being read as its first or default image, as a loop's frames are separate files. Colours are compared as the sample values stored in the file: embedded colour profiles (`iCCP`), `sRGB`, `gAMA` and `cHRM` chunks are ignored, and no gamma or colour-space conversion is applied, so a pixel stored as `#AA5500` is EGA brown whatever profile a paint program attached. The target decides which images are valid and how they are encoded. For AGI 2 this is in [Views from PNG frames](agi-backend.md#views-from-png-frames). The source PNG files are read and never changed, and no intermediate file is written. The result for a given set of frames is deterministic, whatever the host, the order of directory entries, or the files' timestamps.

**Palette modes.** With `strict`, every opaque colour must be exactly one of the target's colours. With `normalize`, an opaque colour that is not is mapped to the nearest one deterministically, with a warning for each file affected that lists the colours it mapped, so that slightly-off colours from a paint program, such as `#010100` for black, do not have to be fixed by hand. Normalizing only changes colours: it never relaxes the checks on an image's size, pixel pairs or transparency.

**Diagnostics.** An error or warning about a frame is located at the `directory` string, or at `palette` where it concerns the mode, and names the frame's file. A problem with particular pixels gives the coordinates of the first such pixel in the PNG file and how many others the file has. `qvc --check` reads and validates every frame, as a build does.

**Status.** Implemented, with both palette modes. [The lighthouse keeper](examples/lighthouse-keeper/README.md) has also run on physical hardware (see [agi-backend.md](agi-backend.md#physical-hardware)).

### Keeping the standing pose out of the walk

Accepted for #173, as a single exception to the [feature freeze](#tutorial-driven-development-and-feature-freeze) and not a wider lifting of it. `ego` stands in cel 0 of its loop. By default cel 0 is also a step of its walk, which suits a view whose standing pose is one of its steps. A view whose standing pose is not a step says so:

```text
view graham_view {
    directory = "art/graham/";
    walk_from = 1;
}
```

- `walk_from` is the first cel of the walk in every loop: `0`, the default, or `1`. It is written as an integer literal, and any other value is a source-located error at the value. A view with `file` or with `directory` can have it; a picture cannot.
- With `walk_from = 1`, `ego` walks through cel 1 to the loop's last cel and round to cel 1 again, and stands in cel 0. Starting to walk starts at cel 1.
- It is opt-in because views that walk through cel 0 are common and correct: the tutorial's `ego` and the lighthouse keeper pass their legs in cel 0, and a view of one loop, such as the gull, may only have a whole cycle with it. Leaving cel 0 out of every walk would have broken them.
- Loops may have any number of cels, and different numbers. A loop of one cel shows it whether `ego` walks or stands, so a view can have `walk_from = 1` while its steps are still being drawn. A loop of two shows cel 1 for as long as `ego` walks.
- When `ego` turns, it goes on with the walk at the next cel, as without `walk_from`, if the view's loops all have the same number of cels. If they differ, it starts the walk of its new loop at cel 1. It does the same when it is given such a view, or enters a room with it.
- It belongs to the view, so it applies whenever `ego` has the view, including one given by [`ego.set_view`](#changing-egos-view), and views with and without it can be mixed.
- It only says how `ego` walks. An unmanaged object with the view cycles through every cel of its loop, and so would an animation played for its own sake, such as those proposed in #171.

**Status.** Implemented for AGI 2 (see [the AGI backend](agi-backend.md#keeping-the-standing-cel-out-of-the-walk)), and tested with Sierra's interpreter 2.936 and with ScummVM. [The stowaway](examples/the-stowaway/README.md) is an example.

### Decorative animated objects

Accepted for M5.5 (#61), a small detour before M6 that brings forward part of M8: named objects other than `ego` can be shown, animated, at fixed places in a room. The tutorial uses them for the crab and the gulls of Gull Island. The animation supports what a chapter teaches; it is not the lesson.

```text
view crab_view {
    file = "art/crab.agv";
}

unmanaged object crab {
    view = crab_view;
}

room cove {
    on enter {
        if $tide == 3 && !$found_crab {
            $found_crab = true;
            crab.show(104, 128);
            print("Something moves at the edge of the rock pool: a small crab, waving its claws.");
        }
    }
}
```

- **Declarations.** In M5.5, an object other than `ego` was an ordinary `object` declaration, with no special kind of declaration for decorations. Since M8, a decorative object is declared `unmanaged object`, because objects are managed by default (see [Objects, locations and inventory](#objects-locations-and-inventory)). It must have a `view`, its only property.
- **Showing an object.** `OBJECT.show(X, Y);` is a built-in method, and the statement form of a method call. Methods are how operations on an object are written, following the method calls sketched in [Parser and actions](#parser-and-actions), so that later traits or the standard library can provide `show` without changing the source. To stay within the feature freeze:
  - authors cannot define methods, and `show` is the only built-in method; any other name is a source-located error at the method name. M8 adds the location methods, and M10 lets authors define [methods](#traits-and-object-state);
  - the receiver must be the name of an object other than `ego`, and since M8 an unmanaged one. There are no object-valued variables, so a method call on a variable, a room or a resource is an error, and so is `ego.show(...)`, as the target already shows `ego`;
  - a method call is a statement, not an expression, and returns nothing. M8 adds methods that are expressions (see [Moving objects and testing where they are](#moving-objects-and-testing-where-they-are)).
- **Coordinates.** `X` and `Y` are [compile-time-known](#values-and-expressions) integers: literals, known `let` bindings and expressions built from them, as in `crab.show($pool_x + 4, 128);` where `$pool_x` is a known `let`. As for `ego`'s starting position, `X` is the column of the object's left edge and `Y` the row of its bottom edge, in the target's coordinates. The requested position is checked against every cel of loop 0, which the animation cycles through, and not only the first, since an animation may start at another cel and its cels may differ in size. There is no horizon check: decorative objects may be above the horizon. Run-time coordinates are deferred.
- **Visibility and lifetime.** Every entry to a room starts with no decorative objects shown. `show` makes the object visible from then until the player leaves the room, and does not change its logical location. Showing an object that is already shown moves it to the new position. It stays visible and keeps its animation phase: the animation does not restart, and no other object is used. Hiding an object is deferred.
- **Saving, restoring and restarting.** Restoring brings back the scene as it was saved, including the objects shown and their positions, without running `on enter`, so a crab found before saving is not found again. Restarting begins with none shown. On AGI this is the interpreter's own saved state, with no visibility flags of Questive's own.
- **Defaults.** Decorative objects do not collide with `ego` or with each other, may be placed above the horizon, and never take exits. Their depth comes from their bottom row, like `ego`'s, so `ego` passes in front of or behind them. The target's picture priority and control lines still apply, so on AGI an object whose bottom row touches a block line is moved to a nearby position when it is drawn, and may not appear exactly where requested. `qvc` does not analyse picture priority screens. A fixed or configurable priority is deferred.
- **Animation.** An object shown cycles continuously through the cels of loop 0 of its view, natively, with no per-cycle logic. A view sets its pace by repeating cels. So that objects sharing a view do not move in step, each starts at a different cel, chosen deterministically when it is first shown in a room: on AGI, its object number modulo the number of cels in loop 0. Showing it again does not change its phase. Configurable animation intervals and movement are deferred; the crab is animated in place, and does not scuttle anywhere. Movement is designed in [Patrols](#patrols).
- **Brought forward from M8.** M5.5 brings forward only object declarations other than `ego` with a `view`, the backend's mapping from objects to graphical objects, and the `show` method. Locations, inventory, portability, containers, scenery semantics, traits and the rest of the object model stay in their planned milestones. M8 adds locations, inventory and portability (see [Objects, locations and inventory](#objects-locations-and-inventory)).

On AGI, `ego` is animated object 0, and the other objects that are drawn, unmanaged objects and managed objects with a `view` (see [Objects, locations and inventory](#objects-locations-and-inventory)), get the numbers 1 to 15 in declaration order, for the whole game. The generated `OBJECT` file allows 16 animated objects, so a 16th such object is a source-located error. This is a limit of the current AGI backend, not of the language; reusing numbers between rooms may come later. The AGI details are in [agi-backend.md](agi-backend.md).

Automatic walking to interaction points is a possible later feature. Coordinate spaces and animation semantics are target-dependent; AGI's dimensions are not universal language constraints.

### Choosing a room's picture

Accepted for M6.5 (#86), a small detour after M6 like M5.5: a room can choose its picture each time it is entered, and change it while the player is there. The tutorial uses this to show the caves under Gull Island dark when the candle has gone out.

```text
room underground_pool {
    picture = pool_picture;
    west = cave_mouth;

    // Before the pool is shown: dark if the candle is already out.
    on draw {
        if $candle == 0 {
            picture = dark_pool_picture;
        }
    }

    on enter {
        if $candle > 0 {
            $candle -= 1;
            if $candle == 0 {
                // The pool goes dark in front of the player.
                picture = dark_pool_picture;
                print("Your candle gutters and goes out.");
            }
        }
    }
}
```

- **Assigning the picture.** `picture = NAME;` is a statement, allowed in the handlers of rooms and areas. As for the declarative property, `NAME` must name a picture declaration, which may come later in the source; anything else is a source-located error. `picture` has no sigil, because it is the room's property, not a binding, and it is the only property that can be assigned. It cannot be read, and there are no picture-valued expressions, so a picture is chosen with `if` and `else`. In an area's handler, `picture` is the picture of the room the player is in: the room being entered in `on enter`, and the room being left in `on exit`.
- **A picture for each visit.** Every entry to a room, including a self-transition, starts with its declared `picture`, or with none if it declares none. An assignment lasts until the player leaves, and the next visit starts from the declaration again: the picture is part of the visit's scene, not persistent state. Changing it changes neither the room's identity nor any binding. A room may declare a default and override it, or declare none and choose in `on draw` with `if` and `else`. A room that has no picture once `on draw` has run shows an empty black screen, as a room without a picture always has.
- **`on draw`.** A room may have one `on draw` handler in each of its fragments (see [Open named declarations](#open-named-declarations)); a second in the same fragment is a source-located error, and so is `on draw` in an area. It runs on every entry to the room, before the room is shown (see the [transition lifecycle](#areas-and-runtime-lifetime)). Assigning `picture` in it chooses the picture the room is first shown with: only the picture chosen when the last `on draw` handler ends is ever displayed, and none before it. `on draw` prepares the scene and must not interact with the player, so `print`, `quit()` and `show` are source-located errors in it. The one exception is a fatal error the compiler's own code reports at run time, such as a [division by zero](#values-and-expressions) in `10 / $candle`: it is shown and the game quits, as in any other handler, over whatever is on the screen, which may still be the room being left. Ordinary arithmetic is not restricted further. `on draw` can declare locals and blocks, test conditions, and assign the bindings it can see, as other handlers can. It runs exactly once for each entry to the room, self-transitions included, and never when the picture is replaced during play or when a game is restored, so its assignments to bindings happen once per entry, like those of `on enter`. It is entry-time scene preparation, not a handler for redrawing the screen. Showing objects before the room is displayed is a possible later extension; for now `on enter` shows them, before any message.
- **What `on draw` can use.** `on draw` runs after the areas being entered have initialized their bindings, so every enclosing area binding that is lexically visible to it, under the usual [declaration order](#areas-and-runtime-lifetime) rules, has its value for this visit: walking from the cove into the caves, the caves' `$candle` is a new candle, not the one left from the last trip. The room's own bindings are initialized later, after the areas' `on enter` handlers, so a room `var`, or a room `let` whose value is computed at run time, cannot be used in `on draw`; using one is a source-located error that points to its declaration. A room `let` with a [compile-time-known](#values-and-expressions) value can be used if it is declared before `on draw`. Initializing areas earlier changes nothing about visibility: an area binding declared after the room is still out of scope in its `on draw`.
- **Changing the picture during play.** Outside `on draw`, assigning `picture` replaces the picture on the screen before the next statement runs, so a message printed after the assignment appears over the new picture. The whole picture is replaced, including the places where `ego` can and cannot walk. `ego` and the objects shown stay where they are, as they are. Assigning the picture already shown does nothing. In an area's `on exit`, the room being left shows the new picture until the room changes. The pictures a room switches between should let `ego` stand in the same places; `qvc` does not check this, and the target need not move `ego` if the new picture blocks where it stands.
- **Saving, restoring and restarting.** Restoring a saved game shows the picture that was on the screen when it was saved, without running `on draw` or any other handler. Restarting enters the starting room as a new game, so its `on draw` runs.
- **Pictures used.** A picture that a room declares or that any handler assigns is used. The warning for an unused picture applies only to a picture that is neither.

Out of scope for M6.5: overlays, procedural pictures, general lighting effects, transition effects and other lifecycle handlers. How the AGI target does this is investigated in [Changing a room's picture on AGI 2](research/agi-picture-change.md).

## Compiler architecture

A proposed pipeline:

1. Parse source and process explicit imports in source order.
2. Collect and merge open named declarations; resolve lexical bindings in declaration order, then check types, traits, properties, and grammar.
3. Construct a semantic representation of the world and actions.
4. Lower to target-specific operations.
5. Allocate runtime state and resources; optimize and validate limits.
6. Generate logic and package game resources.

The frontend should not represent logical objects as AGI inventory indices, or treat AGI variables and flags as fundamental language types. Grammar should not be represented solely as said tests. Target-specific intrinsics should be isolated from portable library interfaces.

### AGI backend decision

Accepted (#3): `qvc` generates AGI logic bytecode and resource files directly in Rust, without relying on an external AGI compiler or compiler library. Existing AGI tools (Agikit, WinAGI, AGI Studio, NAGI, ScummVM) and the AGI specifications remain references and independent test oracles, not compiler dependencies. The rationale, alternatives, evidence and experiment are in [docs/research/agi-backend.md](research/agi-backend.md).

Keep AGI-specific lowering and serialization (instruction selection, bytecode assembly, messages, vocabulary, directories, volumes and compression) separate from the engine-independent semantic representation, so that future targets such as SCI are not precluded. This is a boundary between pipeline stages, not a mandate for a generic backend framework.

AGI 2 remains the MVP target. Production AGI 3 support, including its LZW and picture compression, remains post-MVP. This decision does not expand the language scope.

Avoid speculative backend frameworks and universal runtime abstractions. Maintain clear boundaries, and refactor as actual requirements become known.

## AGI runtime constraints

AGI provides 256 eight-bit variables and 256 flags, with reserved slots, limited resource identifiers, constrained strings, and interpreter-dependent memory limits. The compiler must account for reserved resources and actual interpreter behavior.

Candidate techniques include flattening traits, eliminating unused library features, embedding constants, using native inventory state where appropriate, sharing scratch variables, and reusing nonpersistent room-local and area storage, and allocating lexical locals according to liveness and call graphs. Packing state may be useful only where supported efficiently. Persistent state must survive room transitions and behave correctly with save and restore.

Provide diagnostics and allocation reports for variables, flags, resources, generated logic size, and other measurable budgets. Do not silently truncate values or allocate conflicting resources. Validate interpreter heap and performance empirically rather than assuming emulator success proves hardware compatibility.

## Target profiles and distribution

A single portable AGI game source tree should ordinarily compile for AGI 2 and AGI 3 by selecting compiler flags. AGI 2 is the compatibility baseline; AGI 3 is a useful alternative for DOS distribution, including compressed resources. The core runtime limitations are largely shared.

Interpreter version and hardware platform are separate target dimensions. A platform may require particular resource formats, interpreter quirks, packaging, or restrictions. Support must be validated rather than inferred from a version label.

Illustrative CLI:

```sh
qvc --target agi2 uncle-fatty.qv
qvc --target agi3 uncle-fatty.qv
```

Exact version profiles, default interpreter versions, and platform selection syntax are open decisions. Late AGI 2 and AGI 3 DOS interpreters are natural starting candidates.

Build compatible game resources separately from interpreter binaries. Redistribution of original Sierra interpreters requires separate rights analysis; no redistribution permission is assumed. ScummVM is useful for testing and distribution where appropriate, but extensions must not silently enter stock-interpreter targets.

## Future SCI support

SCI0 is an attractive future target because its VM provides native objects, classes, properties, and methods, and its parser is richer than AGI's. Developers should be able to transfer their Questive knowledge to new SCI games.

SCI may require different libraries, graphics conventions, and language capabilities. An AGI game is not required to compile unchanged for SCI, and SCI should not be restricted to AGI's lowest common denominator.

Keep SCI out of the MVP. Design semantic abstractions independently of AGI's limitations where practical, but do not implement speculative SCI functionality. Later parser-based SCI targets may be evaluated; point-and-click support remains out of scope.

## Tutorial-driven development and feature freeze

The tutorial is a first-class project deliverable, developed alongside the compiler from the first runnable program. It consists of small, self-contained, playable Questive games that demonstrate individual language features or closely related concepts. The tutorial should grow incrementally as features become available, rather than accumulating a documentation backlog.

Keep tutorial chapters under `docs/tutorial/`, with a top-level index and a directory per example. Each completed chapter should include an explanation, complete Questive source, any required redistributable resources, build and run instructions, and expected gameplay behavior. Exercises are optional. Use original or appropriately licensed assets; do not depend on proprietary Sierra game resources.

Start with a minimal runnable game and simple output. Subsequent chapters should follow the actual implementation order, covering already planned concepts such as rooms and ego, room transitions, bindings and conditions, lexical scope and shadowing, objects and inventory, grammar and actions, areas and reentry, open declarations and ordered imports, traits, and spatial interactions. This is an illustrative progression, not a commitment to a fixed chapter order or additional features.

Accepted for M2 (#23): **the tutorial is cumulative.** Chapter 1, Hello World, remains a standalone introduction. From chapter 2 onwards, the chapters develop one coherent adventure: each chapter extends the previous chapter's game rather than starting an unrelated example. Each chapter keeps a complete snapshot of the game, with its source and any resources it needs, so that it compiles on its own; CI builds every chapter independently. A chapter explains what it adds to the previous one and keeps earlier behaviour unless it deliberately changes it. The game's setting should be able to grow into the MVP demonstration (see [MVP acceptance and roadmap](#mvp-acceptance-and-roadmap)), and it is independent of Uncle Fatty and Arizona Fish Story.

A language feature is not considered complete until its implementation and relevant automated tests are accompanied by a runnable tutorial example demonstrating its intended use. Existing examples should be updated when semantics change. CI should build completed tutorial games for the targets they claim to support, as soon as the build infrastructure permits; tutorial examples complement rather than replace focused compiler tests and original-hardware validation.

**Feature freeze:** pause introducing new language features while the compiler and tutorial catch up with the currently agreed design. Prioritize implementing, testing, and demonstrating the existing feature backlog. Necessary clarifications, correctness fixes, and implementation details are not new features. Revisit the freeze explicitly once the backlog is under control; do not treat every speculative idea in this document as a required MVP feature.

Maintain separate design rationale, a precise language reference as the language stabilizes, and the practical tutorial. The tutorial should teach by example rather than function as a language specification.

## Browser-playable games and tutorials (post-MVP)

A long-term tooling and distribution goal is to run compiled Questive games directly in a web browser, without requiring the player to install a native interpreter. The same mechanism should make every completed tutorial game playable from its documentation page, alongside its explanation and source code.

Build and maintain the tutorial games as ordinary Questive projects first. Browser playback is explicitly outside the compiler MVP and is not a prerequisite for completing tutorial chapters. Once the examples exist, investigate a shared browser player and automated publication of their compiled resources, rather than building separate browser integrations for each example. Use the same game resources as native releases wherever supported; do not introduce language features solely to accommodate browser playback.

Investigate existing browser-compatible interpreters, particularly ScummVM's WebAssembly build and AGI-specific alternatives, before selecting a runtime. Validate loading of newly compiled games, compatibility, embedding, and redistribution licensing. A reusable browser player should also support distribution of complete games such as Uncle Fatty and Arizona Fish Story. Future SCI playback is desirable if supported by the selected runtime.

An in-browser Questive compiler and interactive source playground are optional longer-term possibilities, not requirements for browser-playable tutorials or game distribution. This work does not lift the language feature freeze.

## MVP acceptance and roadmap

The initial proof of concept should contain two rooms, an animated player (`ego`), a portable key, a locked door, a container with an item, scenery, an NPC, and at least one proximity-dependent or multi-object puzzle. Basic default actions and overrides should be expressed in Questive without handwritten AGI logic for the demonstration.

Gull Island, the game that the tutorial builds, has all of it by [chapter 14](tutorial/14-a-light-in-the-dark/README.md):

| Asked for | In the game |
|---|---|
| Two rooms | Six: the beach, the cove, two caves, the lamp room and the closing room |
| An animated player | `ego`, who walks in four directions |
| A portable key | The iron key and the latchkey |
| A locked door | The lighthouse's door |
| A container with an item | The keeper's chest, which has the logbook and the latchkey in it. They fall out when it is first opened, as the language has no containers that things can be put in |
| Scenery | The rowing boat, the lighthouse, the rock pool, the stairs and the lamp |
| An NPC | The crab, which talks, trades and walks about |
| A proximity-dependent or multi-object puzzle | Several of the second kind, such as filling the lamp with oil and lighting it with the candle |
| Default actions and overrides | The library's verbs and traits, and the game's handlers in place of them |
| No handwritten AGI logic | All of it is compiled from Questive source |

Suggested development sequence:

1. Investigate existing AGI tools, specifications, interpreter profiles, and resource constraints.
2. Define a minimal language grammar and semantic model with tests.
3. Implement rooms, symbolic resources, object state, and AGI 2 output.
4. Implement portable objects, basic grammar, actions, traits, and reusable library behavior.
5. Add spatial interaction, animation, and the playable demonstration.
6. Verify output on a stock DOS interpreter, ScummVM, and real XT-class or 286 hardware; measure performance and state usage.
7. After the MVP, add AGI 3 packaging, additional platform profiles, richer library and parser features, and develop real games.
8. Investigate SCI0 once the AGI toolchain is established.

Automated tests should cover parsing, semantic errors, resource allocation, code generation, and deterministic builds. Hardware testing remains essential.

## Open decisions

- Exact syntax, type system, module system, trait composition rules (proposed in [Traits and object state](#traits-and-object-state)), and action lifecycle.
- Interpreter versions and platform-specific compatibility profiles.
- Runtime allocation strategy and measured memory budgets.
- Project manifest, CLI, and testing interfaces. Picture and view import for AGI 2 is settled (see [Picture and view resources](#picture-and-view-resources)); other resource kinds and targets are not.
- Interpreter distribution arrangements.

These decisions should be made incrementally through implementation and review. The guiding question is whether a restriction belongs to Questive's language semantics or merely to its current target engine.
