//! A test-only interpreter for the encoded logic that the backend
//! generates, so that tests can play a whole compiled game: start it, walk
//! `ego` off edges, save, restore and restart, and see what it does.
//!
//! It models only what Questive's logic relies on, following Sierra's
//! interpreter: logic 0 runs every cycle; `new.room` sets v1 to the
//! previous room, v0 to the new one and the new room flag, and ends the
//! cycle; the flag is cleared at the end of a cycle that does not change
//! rooms; restarting clears every variable and flag, then sets the restart
//! flag (f6), but keeps the key map, which `set.key` adds to; and restoring
//! puts back the saved variables and flags without setting the new room
//! flag.
//! Graphics are only recorded, and messages are recorded as text.
//!
//! It keeps the interpreter's script buffer (`SCRIPT.C`): `new.room` empties
//! it and records the room's logic, and loading a view or picture that is
//! not loaded, drawing a picture and discarding one each add an entry. It
//! panics if the buffer overflows, as the interpreter stops the game.
//! Restoring replays the saved buffer (`RESTORE.C`): each picture drawn is
//! drawn again, into the picture buffer, and the result is shown once.

use super::logic::xor;

/// Something a game does that a player would notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A message is printed.
    Print(String),
    /// A picture is drawn into the picture buffer, by number.
    Picture(u8),
    /// The picture buffer is shown.
    ShowPic,
    /// An animated object is drawn, by number.
    Draw(u8),
    /// The inventory screen is shown, listing the items carried.
    Inventory(Vec<u8>),
}

/// A saved game: the variables and flags, the script buffer, the key
/// mappings, the inventory items' rooms and the animated objects.
#[derive(Clone)]
pub struct Saved {
    pub vars: [u8; 256],
    flags: [bool; 256],
    script: Vec<Entry>,
    keys: Vec<[u8; 3]>,
    items: Vec<u8>,
    objects: [Object; OBJECTS],
    input: bool,
    pub control: bool,
}

/// The animated objects a Questive game has.
const OBJECTS: usize = 16;

/// What the tests need of an animated object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Object {
    /// Its position: the column of its left edge and the row of its bottom
    /// edge.
    pub x: u8,
    pub y: u8,
    /// Whether it is drawn. Drawing it again, or erasing it when it is not
    /// drawn, does nothing (`DrawObj` and `Erase` in Sierra's `DRAW.C`).
    pub drawn: bool,
    /// The loop and cel it shows. The interpreter chooses the loop and
    /// cycles the cel, which is modelled only for `ego`, and only in a
    /// machine that knows the views (see [`Machine::with_views`]).
    /// Otherwise the cel changes only when `set.cel` runs.
    pub lp: u8,
    pub cel: u8,
    /// Whether its cels cycle: `start.cycling` and `stop.cycling`.
    pub cycling: bool,
    /// Whether `animate.obj` has set it up since the last `new.room`. Only
    /// an object that is set up can be drawn.
    pub animated: bool,
    /// The view `set.view` or `set.view.v` last gave it. The object keeps
    /// it across `new.room`, as the interpreter's object table does.
    pub view: Option<u8>,
    /// How many pixels more than one it moves at a time (`step.size`).
    pub extra_step: u8,
    /// Whether `fix.loop` keeps its loop as it moves.
    pub fixed: bool,
    /// The flag `end.of.loop` sets at its loop's last cel, while it plays
    /// the loop.
    pub playing: Option<u8>,
    /// Whether `end.of.loop` keeps its cel at the next advance (`NOADVANC`
    /// in Sierra's `ANIMATE.C`).
    pub waiting: bool,
    /// How many cycles more than one each cel is shown for (`cycle.time`),
    /// and how many of them are left before the next advance.
    pub extra_time: u8,
    pub clock: u8,
    /// The direction it is moving in, for objects other than `ego`, whose
    /// is `v6`.
    pub dir: u8,
    /// What `move.obj` is doing with it.
    pub going: Option<Going>,
    /// Whether something keeps it from moving, for objects other than `ego`
    /// (see [`Machine::blocked`]).
    pub barred: bool,
}

/// A `move.obj` under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Going {
    x: u8,
    y: u8,
    /// The step to go back to at the end.
    extra_step: u8,
    /// The flag set at the end.
    done: u8,
}

impl Object {
    /// Shows loop `lp` of a view whose loops have `loops` cels, keeping the
    /// cel if the loop has it (`_SetLoop` in Sierra's `VIEW.C`).
    fn show(&mut self, loops: &[u8], lp: u8) {
        self.lp = lp;
        if self.cel >= loops[usize::from(lp)] {
            self.cel = 0;
        }
    }
}

/// An entry in the script buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    LoadLogic(u8),
    LoadView(u8),
    LoadPic(u8),
    DrawPic(u8),
    DiscardPic(u8),
}

pub struct Machine {
    /// The logic resources, by number.
    logics: Vec<Vec<u8>>,
    pub vars: [u8; 256],
    pub flags: [bool; 256],
    /// The interpreter's strings, which `set.string` sets.
    strings: [String; 12],
    /// What has happened since the events were last taken.
    events: Vec<Event>,
    pub quit: bool,
    /// The script buffer since the last `new.room`.
    script: Vec<Entry>,
    /// The most entries the script buffer has held.
    pub most_script: usize,
    /// The key mappings `set.key` has added: ASCII code, scan code and
    /// controller. Restarting keeps them, as `ResetAll` in Sierra's
    /// `INIT.C` does, and a saved game holds them.
    pub keys: Vec<[u8; 3]>,
    /// The room of each inventory item, by number, starting with the
    /// placeholder item 0: 255 when carried and 0 when nowhere.
    pub items: Vec<u8>,
    /// The items' rooms in the `OBJECT` file, which restarting reloads.
    start_items: Vec<u8>,
    /// The animated objects, by number. The interpreter finds a free
    /// position for an object it draws; the tests' objects never collide,
    /// so it is the one they were given.
    pub objects: [Object; OBJECTS],
    /// The cel `ego` had each time the logics redrew it: `draw` and `erase`
    /// redraw every object that is being updated (`RestoreObjList` and
    /// `ListInBack` in Sierra's `DRAW.C`), and `show.pic` shows them.
    pub redrawn: Vec<u8>,
    /// The number of cels in each loop of each view, if known.
    views: Vec<Vec<u8>>,
    /// How wide each cel of each loop of each view is, for `distance`. One
    /// that is not here is 1 pixel wide.
    widths: Vec<Vec<Vec<u8>>>,
    /// Whether the interpreter turns `ego` in a view of five or more loops, as
    /// 2.936 does and ScummVM and Sierra's `ANIMATE.C` do not.
    pub turns_all: bool,
    /// Whether something keeps `ego` from moving.
    pub blocked: bool,
    /// The vocabulary, from `WORDS.TOK`: each word and its group.
    words: Vec<(String, u16)>,
    /// Whether `accept.input` has turned input on.
    pub input: bool,
    /// Whether the player can steer `ego`: `player.control` and
    /// `program.control`.
    pub control: bool,
    /// The groups of the words of the line typed in this cycle, without the
    /// ignored words, for `said()`.
    said: Vec<u16>,
    /// The controllers set in this cycle, by the keys mapped to them.
    controllers: [bool; 256],
}

/// Set when a line of input is received (`MAIN.C`).
const INPUT: usize = 2;
/// Set when `said()` matches the line.
const SAID: usize = 4;
/// The position of the first unknown word in the line, counting from 1.
const UNKNOWN_WORD: usize = 9;

/// Set during the first cycle in a room.
const NEW_ROOM: usize = 5;
/// The edge `ego` has walked into.
const EGO_EDGE: usize = 2;
/// The direction `ego` is walking in: 0 when it is not, then clockwise from
/// 1, up.
const EGO_DIR: usize = 6;
/// Set when the player restarts the game.
const RESTART: usize = 6;

/// Why running a logic stopped early.
enum Stop {
    NewRoom,
    Quit,
}

impl Machine {
    /// A new game, before its first cycle.
    pub fn new(logics: Vec<Vec<u8>>) -> Self {
        Machine {
            logics,
            vars: [0; 256],
            flags: [false; 256],
            strings: Default::default(),
            events: Vec::new(),
            quit: false,
            script: Vec::new(),
            most_script: 0,
            keys: Vec::new(),
            items: vec![0],
            start_items: vec![0],
            objects: Default::default(),
            redrawn: Vec::new(),
            views: Vec::new(),
            widths: Vec::new(),
            turns_all: false,
            blocked: false,
            words: Vec::new(),
            input: false,
            control: true,
            said: Vec::new(),
            controllers: [false; 256],
        }
    }

    /// A new game whose `OBJECT` file has, after the placeholder item 0,
    /// items in the rooms `items`, as [`super::lower::Resources`] gives
    /// them.
    pub fn with_items(logics: Vec<Vec<u8>>, items: &[(Vec<u8>, u8)]) -> Self {
        let mut machine = Machine::new(logics);
        machine.items.extend(items.iter().map(|&(_, room)| room));
        machine.start_items = machine.items.clone();
        machine
    }

    /// Gives the machine the number of cels in each loop of each view, so
    /// that it animates and moves `ego`.
    pub fn with_views(mut self, views: &[&[u8]]) -> Self {
        self.views = views.iter().map(|cels| cels.to_vec()).collect();
        self
    }

    /// Gives the machine the width of each cel of each loop of each view.
    pub fn with_widths(mut self, views: &[&[&[u8]]]) -> Self {
        let loops = |view: &&[&[u8]]| view.iter().map(|cels| cels.to_vec()).collect();
        self.widths = views.iter().map(loops).collect();
        self
    }

    /// `distance`: between the middles of the bottom rows, rounded down, of
    /// two objects that are drawn, along both axes together.
    fn distance(&self, a: u8, b: u8) -> u8 {
        let [a, b] = [a, b].map(|object| self.objects[usize::from(object)]);
        if !a.drawn || !b.drawn {
            return 255;
        }
        let middle = |object: Object| {
            let view = object
                .view
                .and_then(|view| self.widths.get(usize::from(view)));
            let lp = view.and_then(|loops| loops.get(usize::from(object.lp)));
            let width = lp.and_then(|cels| cels.get(usize::from(object.cel)));
            u16::from(object.x) + u16::from(width.unwrap_or(&1) / 2)
        };
        let far = middle(a).abs_diff(middle(b)) + u16::from(a.y.abs_diff(b.y));
        u8::try_from(far.min(254)).expect("at most 254")
    }

    fn redraw(&mut self) {
        let ego = self.objects[0];
        if ego.drawn {
            self.redrawn.push(ego.cel);
        }
    }

    /// Animates and moves `ego` at the end of a cycle, as `Animate` in
    /// Sierra's `ANIMATE.C` does: it chooses the loop for `ego`'s direction,
    /// then advances its cel, then moves it by its step, no further than the
    /// edges and the horizon. The tests' cels are one pixel wide and high.
    fn animate(&mut self) {
        let dir = usize::from(self.vars[EGO_DIR]);
        self.vars[EGO_EDGE] = 0;
        let ego = &mut self.objects[0];
        let Some(loops) = ego.view.and_then(|view| self.views.get(usize::from(view))) else {
            return;
        };
        if !ego.drawn {
            return;
        }
        const SAME: u8 = 4;
        let lp = match loops.len() {
            2 | 3 => [SAME, SAME, 0, 0, 0, SAME, 1, 1, 1][dir],
            5.. if !self.turns_all => SAME,
            4.. => [SAME, 3, 0, 0, 0, 2, 1, 1, 1][dir],
            _ => SAME,
        };
        if lp != SAME && !ego.fixed {
            ego.show(loops, lp);
        }
        let mut dir = dir;
        if ego.cycling && ego.clock > 0 {
            ego.clock -= 1;
        } else if ego.cycling {
            ego.clock = ego.extra_time;
            let cels = loops[usize::from(ego.lp)];
            if std::mem::take(&mut ego.waiting) {
            } else if let Some(flag) = ego.playing {
                // `AdvanceCel` in Sierra's `ADVANCEL.C`: at the last cel, it
                // also clears `ego`'s direction, which `v6` is copied from in
                // the next cycle unless the player has control.
                ego.cel = (ego.cel + 1).min(cels - 1);
                if ego.cel == cels - 1 {
                    self.flags[usize::from(flag)] = true;
                    ego.playing = None;
                    ego.cycling = false;
                    dir = 0;
                    if !self.control {
                        self.vars[EGO_DIR] = 0;
                    }
                }
            } else {
                ego.cel = (ego.cel + 1) % cels;
            }
        }
        if !self.blocked {
            let (dx, dy) = [
                (0, 0),
                (0, -1),
                (1, -1),
                (1, 0),
                (1, 1),
                (0, 1),
                (-1, 1),
                (-1, 0),
                (-1, -1),
            ][dir];
            let step = 1 + i16::from(ego.extra_step);
            let (x, y) = (i16::from(ego.x) + dx * step, i16::from(ego.y) + dy * step);
            let to = (x.clamp(0, 159), y.clamp(37, 167));
            self.vars[EGO_EDGE] = match () {
                () if y < to.1 => 1,
                () if y > to.1 => 3,
                () if x > to.0 => 2,
                () if x < to.0 => 4,
                () => 0,
            };
            ego.x = u8::try_from(to.0).unwrap();
            ego.y = u8::try_from(to.1).unwrap();
        }
    }

    /// Turns `object` toward where `move.obj` is taking it, or ends that if
    /// it is less than a step away on both axes (`MoveTo` and `MoveDir` in
    /// Sierra's `MOTION.C`).
    fn move_to(&mut self, object: usize) {
        let it = &mut self.objects[object];
        let Some(going) = it.going else { return };
        let step = 1 + i16::from(it.extra_step);
        let way = |from: u8, to: u8| match i16::from(to) - i16::from(from) {
            left if left <= -step => 0,
            left if left >= step => 2,
            _ => 1,
        };
        it.dir = [[8, 1, 2], [7, 0, 3], [6, 5, 4]][way(it.y, going.y)][way(it.x, going.x)];
        if it.dir == 0 {
            it.extra_step = going.extra_step;
            it.going = None;
            self.flags[usize::from(going.done)] = true;
        }
    }

    /// Turns and moves the objects other than `ego` at the end of a cycle, as
    /// [`Machine::animate`] does. Their cels are not modelled.
    fn animate_others(&mut self) {
        for object in &mut self.objects[1..] {
            if !object.drawn || object.dir == 0 {
                continue;
            }
            let loops = object
                .view
                .and_then(|view| self.views.get(usize::from(view)));
            if let Some(loops) = loops {
                let lp = match (loops.len(), object.dir) {
                    (2 | 3, 1 | 5) | (0 | 1, _) => object.lp,
                    (5.., _) if !self.turns_all => object.lp,
                    (_, 2..=4) => 0,
                    (_, 6..) => 1,
                    (_, 5) => 2,
                    _ => 3,
                };
                object.show(loops, lp);
            }
            if object.barred {
                continue;
            }
            let step = 1 + object.extra_step;
            match object.dir {
                2..=4 => object.x += step,
                6..=8 => object.x -= step,
                _ => {}
            }
            match object.dir {
                1 | 2 | 8 => object.y -= step,
                4..=6 => object.y += step,
                _ => {}
            }
            assert!(
                object.x < 160 && object.y < 168,
                "an object left the screen"
            );
        }
    }

    /// Runs cycles until the game is waiting for the player in a room: the
    /// cycle after entering it, which runs its `on enter`.
    pub fn settle(&mut self) {
        for _ in 0..10 {
            if !self.cycle() {
                return;
            }
        }
        panic!("the game keeps changing rooms");
    }

    /// Gives the game its vocabulary, as [`super::lower::Resources`] has it.
    pub fn with_words(mut self, words: &[(String, u16)]) -> Self {
        self.words = words.to_vec();
        self
    }

    /// Runs one cycle. Returns whether it changed rooms.
    pub fn cycle(&mut self) -> bool {
        self.cycle_with(None)
    }

    /// Types `line` and presses Enter, then runs the cycle that reads it.
    /// Returns whether it changed rooms.
    pub fn type_line(&mut self, line: &str) -> bool {
        assert!(self.input, "input is off");
        self.cycle_with(Some(line))
    }

    /// Presses the key with ASCII code `ascii` and scan code `scan`, which
    /// sets the controllers mapped to it for one cycle, and runs the cycle.
    pub fn press(&mut self, ascii: u8, scan: u8) -> bool {
        self.press_keys(&[(ascii, scan)])
    }

    /// Presses each key, given by its ASCII and scan codes, in the same
    /// cycle, as the interpreter does with keys pressed between two cycles,
    /// and runs the cycle.
    pub fn press_keys(&mut self, keys: &[(u8, u8)]) -> bool {
        self.set_controllers(keys);
        self.cycle()
    }

    /// Presses the key with scan code `scan`, then types `line` and presses
    /// Enter, all before the cycle that reads both, and runs the cycle.
    pub fn press_and_type(&mut self, scan: u8, line: &str) -> bool {
        self.set_controllers(&[(0, scan)]);
        self.type_line(line)
    }

    fn set_controllers(&mut self, keys: &[(u8, u8)]) {
        for &[a, s, controller] in &self.keys {
            if keys.contains(&(a, s)) {
                self.controllers[usize::from(controller)] = true;
            }
        }
    }

    /// Runs one cycle, reading `line` first, if any: the interpreter clears
    /// the input flags and then parses the line (`MAIN.C` and `PARSE.C`).
    fn cycle_with(&mut self, line: Option<&str>) -> bool {
        assert!(!self.quit, "the game has quit");
        self.flags[INPUT] = false;
        self.flags[SAID] = false;
        self.said.clear();
        if let Some(line) = line {
            self.parse(line);
        }
        for object in 1..OBJECTS {
            if self.objects[object].drawn {
                self.move_to(object);
            }
        }
        let stop = self.run(0);
        self.controllers = [false; 256];
        match stop {
            Some(Stop::NewRoom) => true,
            Some(Stop::Quit) => {
                self.quit = true;
                false
            }
            None => {
                self.flags[NEW_ROOM] = false;
                self.animate();
                self.animate_others();
                false
            }
        }
    }

    /// Presses `keys` in a cycle in which `ego` touches `edge`, as when the
    /// room has no exit there, then lets the game settle. Returns whether
    /// the room changed.
    pub fn press_keys_at_edge(&mut self, keys: &[(u8, u8)], edge: u8) -> bool {
        self.vars[EGO_EDGE] = edge;
        let moved = self.press_keys(keys);
        self.vars[EGO_EDGE] = 0;
        self.settle();
        moved
    }

    /// Walks `ego` into `edge`, 1 to 4 for the top, right, bottom and left,
    /// for one cycle, then lets the game settle.
    pub fn walk(&mut self, edge: u8) {
        self.vars[EGO_EDGE] = edge;
        let moved = self.cycle();
        self.vars[EGO_EDGE] = 0;
        assert!(moved, "walking into edge {edge} did not change rooms");
        self.settle();
    }

    /// Steers `ego` with an arrow key, in direction `dir`, before the next
    /// cycle. Without the player's control, this does nothing.
    pub fn steer(&mut self, dir: u8) {
        if self.control {
            self.vars[EGO_DIR] = dir;
        }
    }

    pub fn room(&self) -> u8 {
        self.vars[0]
    }

    pub fn save(&self) -> Saved {
        Saved {
            vars: self.vars,
            flags: self.flags,
            script: self.script.clone(),
            keys: self.keys.clone(),
            items: self.items.clone(),
            objects: self.objects,
            input: self.input,
            control: self.control,
        }
    }

    /// Restores `saved`, then runs a cycle, as the interpreter does.
    /// Restoring draws the pictures the saved script buffer drew, in order,
    /// and then shows the picture buffer once, with the objects that were
    /// drawn (`RESTORE.C`).
    pub fn restore(&mut self, saved: &Saved) {
        self.vars = saved.vars;
        self.flags = saved.flags;
        self.script = saved.script.clone();
        self.keys = saved.keys.clone();
        self.items = saved.items.clone();
        self.objects = saved.objects;
        self.input = saved.input;
        self.control = saved.control;
        for entry in &self.script {
            if let Entry::DrawPic(picture) = entry {
                self.events.push(Event::Picture(*picture));
            }
        }
        self.events.push(Event::ShowPic);
        self.flags[NEW_ROOM] = false;
        assert!(!self.cycle(), "restoring changed rooms");
    }

    /// Restarts the game and lets it settle.
    pub fn restart(&mut self) {
        self.vars = [0; 256];
        self.flags = [false; 256];
        self.flags[RESTART] = true;
        self.items = self.start_items.clone();
        self.settle();
    }

    /// The events since the last call.
    pub fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// The messages printed since the last call.
    pub fn printed(&mut self) -> Vec<String> {
        self.take()
            .into_iter()
            .filter_map(|event| match event {
                Event::Print(text) => Some(text),
                Event::Picture(_) | Event::ShowPic | Event::Draw(_) | Event::Inventory(_) => None,
            })
            .collect()
    }

    /// Adds an entry to the script buffer, unless it loads a view or
    /// picture that is already loaded.
    fn record(&mut self, entry: Entry) {
        let loaded = |entries: &[Entry]| {
            let mut loaded = false;
            for e in entries {
                match (*e, entry) {
                    (Entry::LoadView(a), Entry::LoadView(b)) if a == b => loaded = true,
                    (Entry::LoadPic(a), Entry::LoadPic(b)) if a == b => loaded = true,
                    (Entry::DiscardPic(a), Entry::LoadPic(b)) if a == b => loaded = false,
                    _ => {}
                }
            }
            loaded
        };
        if matches!(entry, Entry::LoadView(_) | Entry::LoadPic(_)) && loaded(&self.script) {
            return;
        }
        self.script.push(entry);
        self.most_script = self.most_script.max(self.script.len());
        assert!(
            self.script.len() <= super::lower::SCRIPT_SIZE,
            "script buffer overflow"
        );
    }

    fn run(&mut self, logic: usize) -> Option<Stop> {
        let resource = self.logics[logic].clone();
        let len = usize::from(u16::from_le_bytes([resource[0], resource[1]]));
        let code = &resource[2..2 + len];
        let messages = messages(&resource[2 + len..]);
        self.block(code, &messages)
    }

    fn block(&mut self, code: &[u8], messages: &[String]) -> Option<Stop> {
        let mut pc = 0;
        while pc < code.len() {
            let op = code[pc];
            let arg = |n: usize| code[pc + 1 + n];
            let var = |n: usize| usize::from(code[pc + 1 + n]);
            let size = match op {
                0x00 => return None,
                0x03 => {
                    self.vars[var(0)] = arg(1);
                    3
                }
                0x04 => {
                    self.vars[var(0)] = self.vars[var(1)];
                    3
                }
                0x05 => {
                    self.vars[var(0)] = self.vars[var(0)].wrapping_add(arg(1));
                    3
                }
                0x06 => {
                    self.vars[var(0)] = self.vars[var(0)].wrapping_add(self.vars[var(1)]);
                    3
                }
                0x07 => {
                    self.vars[var(0)] = self.vars[var(0)].wrapping_sub(arg(1));
                    3
                }
                0x08 => {
                    self.vars[var(0)] = self.vars[var(0)].wrapping_sub(self.vars[var(1)]);
                    3
                }
                0xA5 => {
                    self.vars[var(0)] = self.vars[var(0)].wrapping_mul(arg(1));
                    3
                }
                0xA6 => {
                    self.vars[var(0)] = self.vars[var(0)].wrapping_mul(self.vars[var(1)]);
                    3
                }
                0xA7 => {
                    self.vars[var(0)] /= arg(1);
                    3
                }
                0xA8 => {
                    self.vars[var(0)] /= self.vars[var(1)];
                    3
                }
                0x0C => {
                    self.flags[var(0)] = true;
                    2
                }
                0x0D => {
                    self.flags[var(0)] = false;
                    2
                }
                0x0E => {
                    self.flags[var(0)] = !self.flags[var(0)];
                    2
                }
                0x12 => {
                    self.vars[1] = self.vars[0];
                    self.vars[0] = arg(0);
                    // `ego` arrives at the edge opposite the one it touched
                    // (`NewRoom` in Sierra's `NEWROOM.C`). The tests' views
                    // are one pixel wide.
                    let ego = &mut self.objects[0];
                    match self.vars[EGO_EDGE] {
                        1 => ego.y = 167,
                        2 => ego.x = 0,
                        3 => ego.y = 37,
                        4 => ego.x = 159,
                        _ => {}
                    }
                    self.vars[EGO_EDGE] = 0;
                    self.control = true;
                    self.flags[NEW_ROOM] = true;
                    self.script.clear();
                    // `NewRoom` takes every object off the screen.
                    for object in &mut self.objects {
                        object.drawn = false;
                        object.animated = false;
                        object.extra_step = 0;
                        (object.extra_time, object.clock) = (0, 0);
                    }
                    self.record(Entry::LoadLogic(arg(0)));
                    return Some(Stop::NewRoom);
                }
                0x17 => {
                    let logic = usize::from(self.vars[var(0)]);
                    if let Some(stop) = self.run(logic) {
                        return Some(stop);
                    }
                    2
                }
                0x18 => {
                    self.record(Entry::LoadPic(self.vars[var(0)]));
                    2
                }
                0x19 => {
                    self.record(Entry::DrawPic(self.vars[var(0)]));
                    self.events.push(Event::Picture(self.vars[var(0)]));
                    2
                }
                0x1B => {
                    self.record(Entry::DiscardPic(self.vars[var(0)]));
                    2
                }
                0x1E => {
                    self.record(Entry::LoadView(arg(0)));
                    2
                }
                0x1F => {
                    self.record(Entry::LoadView(self.vars[var(0)]));
                    2
                }
                0x1A => {
                    self.events.push(Event::ShowPic);
                    self.redraw();
                    1
                }
                0x23 => {
                    self.events.push(Event::Draw(arg(0)));
                    let object = self.object(arg(0));
                    assert!(
                        object.animated,
                        "drawing object {} before setting it up",
                        arg(0)
                    );
                    object.drawn = true;
                    self.redraw();
                    2
                }
                0x24 => {
                    self.object(arg(0)).drawn = false;
                    self.redraw();
                    2
                }
                0x25 | 0x26 => {
                    let (x, y) = if op == 0x25 {
                        (arg(1), arg(2))
                    } else {
                        (self.vars[var(1)], self.vars[var(2)])
                    };
                    let object = self.object(arg(0));
                    assert!(!object.drawn, "positioning a drawn object");
                    (object.x, object.y) = (x, y);
                    4
                }
                0x27 => {
                    let object = *self.object(arg(0));
                    self.vars[var(1)] = object.x;
                    self.vars[var(2)] = object.y;
                    4
                }
                0x45 => {
                    self.vars[var(2)] = self.distance(arg(0), arg(1));
                    4
                }
                0x65 => {
                    let text = self.format(&messages[usize::from(arg(0)) - 1]);
                    self.events.push(Event::Print(text));
                    2
                }
                0x72 => {
                    let string = usize::from(arg(0));
                    self.strings[string] = messages[usize::from(arg(1)) - 1].clone();
                    3
                }
                0x79 => {
                    self.keys.push([arg(0), arg(1), arg(2)]);
                    4
                }
                0x5C => {
                    *self.item(arg(0)) = 255;
                    2
                }
                0x5D => {
                    *self.item(self.vars[var(0)]) = 255;
                    2
                }
                0x5E => {
                    *self.item(arg(0)) = 0;
                    2
                }
                0x5F => {
                    *self.item(arg(0)) = self.vars[var(1)];
                    3
                }
                0x60 => {
                    *self.item(self.vars[var(0)]) = self.vars[var(1)];
                    3
                }
                0x61 => {
                    self.vars[var(1)] = self.items[self.item_number(self.vars[var(0)])];
                    3
                }
                0x78 => {
                    self.input = true;
                    1
                }
                0x7C => {
                    let carried = (0..self.items.len())
                        .filter(|&item| self.items[item] == 255)
                        .map(|item| u8::try_from(item).expect("at most 256 items"))
                        .collect();
                    self.events.push(Event::Inventory(carried));
                    1
                }
                0x86 => return Some(Stop::Quit),
                // Graphics, keys, saving and restoring, which the tests do
                // themselves.
                0x21 => {
                    let object = self.object(arg(0));
                    if !object.animated {
                        (object.animated, object.cycling) = (true, true);
                        object.fixed = false;
                        (object.playing, object.waiting) = (None, false);
                        (object.dir, object.going) = (0, None);
                    }
                    2
                }
                0x46 | 0x47 => {
                    self.object(arg(0)).cycling = op == 0x47;
                    2
                }
                0x4D => {
                    let object = self.object(arg(0));
                    (object.dir, object.going) = (0, None);
                    2
                }
                0x52 => {
                    let [x, y, step] = [1, 2, 3].map(|n| self.vars[var(n)]);
                    let object = self.object(arg(0));
                    assert!(object.animated, "moving an object before setting it up");
                    object.going = Some(Going {
                        x,
                        y,
                        extra_step: object.extra_step,
                        done: arg(4),
                    });
                    object.extra_step = step.checked_sub(1).expect("a step");
                    self.flags[var(4)] = false;
                    self.move_to(var(0));
                    6
                }
                0x57 => {
                    self.vars[var(1)] = self.object(arg(0)).dir;
                    3
                }
                0x3D | 0x43 => 2,
                0x2D | 0x2E => {
                    self.object(arg(0)).fixed = op == 0x2D;
                    2
                }
                0x4F => {
                    let step = self.vars[var(1)];
                    self.object(arg(0)).extra_step = step.checked_sub(1).expect("a step");
                    3
                }
                0x83 | 0x84 => {
                    self.control = op == 0x84;
                    1
                }
                0x7D | 0x7E | 0x80 => 1,
                0x2F => {
                    let object = self.object(arg(0));
                    object.cel = arg(1);
                    object.waiting = false;
                    3
                }
                0x48 => {
                    let object = self.object(arg(0));
                    object.playing = None;
                    object.cycling = true;
                    2
                }
                0x49 => {
                    let object = self.object(arg(0));
                    object.playing = Some(arg(1));
                    (object.waiting, object.cycling) = (true, true);
                    self.flags[usize::from(arg(1))] = false;
                    3
                }
                0x4C => {
                    let time = self.vars[var(1)];
                    let object = self.object(arg(0));
                    object.extra_time = time.checked_sub(1).expect("a time");
                    object.clock = object.extra_time;
                    3
                }
                0x2B | 0x2C => {
                    let lp = if op == 0x2B {
                        arg(1)
                    } else {
                        self.vars[var(1)]
                    };
                    let object = &mut self.objects[usize::from(arg(0))];
                    let view = object.view.expect("`set.loop` needs a view");
                    let loops = &self.views[usize::from(view)];
                    assert!(usize::from(lp) < loops.len(), "no such loop");
                    object.show(loops, lp);
                    3
                }
                0x33 => {
                    self.vars[var(1)] = self.object(arg(0)).lp;
                    3
                }
                0x35 => {
                    let view = self.object(arg(0)).view;
                    let view = view.expect("`number.of.loops` needs a view");
                    let loops = self.views[usize::from(view)].len();
                    self.vars[var(1)] = u8::try_from(loops).unwrap();
                    3
                }
                0x31 | 0x32 => {
                    let object = *self.object(arg(0));
                    self.vars[var(1)] = if op == 0x32 {
                        object.cel
                    } else {
                        let view = object.view.expect("`last.cel` needs a view");
                        self.views[usize::from(view)][usize::from(object.lp)] - 1
                    };
                    3
                }
                0x29 | 0x2A => {
                    let view = if op == 0x29 {
                        arg(1)
                    } else {
                        self.vars[var(1)]
                    };
                    // `SetView` in Sierra's `VIEW.C` stops the game with an
                    // error if the view is not loaded in this room.
                    assert!(
                        self.script.contains(&Entry::LoadView(view)),
                        "setting view {view}, which is not loaded"
                    );
                    let object = &mut self.objects[var(0)];
                    object.view = Some(view);
                    if let Some(loops) = self.views.get(usize::from(view)) {
                        let lp = object.lp;
                        object.show(loops, if usize::from(lp) < loops.len() { lp } else { 0 });
                    }
                    3
                }
                0xFF => {
                    let (holds, end) = self.condition(code, pc + 1);
                    let len = usize::from(u16::from_le_bytes([code[end], code[end + 1]]));
                    let body = &code[end + 2..end + 2 + len];
                    if holds && let Some(stop) = self.block(body, messages) {
                        return Some(stop);
                    }
                    end + 2 + len - pc
                }
                other => panic!("unknown instruction {other:#04x}"),
            };
            pc += size;
        }
        None
    }

    fn object(&mut self, object: u8) -> &mut Object {
        &mut self.objects[usize::from(object)]
    }

    /// Whether `said()` with `groups` matches the line, as `Said` in Sierra's
    /// `DOTEST.ASM` does: only while a line is received and unmatched, word
    /// by word, with group 1 matching any word and 9999 the rest of the
    /// line, even nothing. A match sets the said flag.
    fn said_matches(&self, groups: &[u16]) -> bool {
        let (groups, said) = match groups.iter().position(|&group| group == 9999) {
            Some(rest) if rest <= self.said.len() => (&groups[..rest], &self.said[..rest]),
            _ => (groups, self.said.as_slice()),
        };
        self.flags[INPUT]
            && !self.flags[SAID]
            && groups.len() == said.len()
            && groups
                .iter()
                .zip(said)
                .all(|(&g, &word)| g == 1 || g == word)
    }

    /// Parses a typed line as `PARSE.C` does: lower-cased, without `'`,
    /// `` ` ``, `-` and `"`, split into words at spaces and punctuation.
    /// Group 0 words are left out. At the first unknown word, parsing stops
    /// and `v9` is its position, counting from 1 without the ignored words,
    /// and the words kept end with it, as group 0.
    /// The input flag is set if any word other than an ignored one was
    /// typed. A line of known words leaves `v9` 0, as 2.936 was seen to.
    fn parse(&mut self, line: &str) {
        self.vars[UNKNOWN_WORD] = 0;
        let line: String = line
            .to_ascii_lowercase()
            .chars()
            .filter(|c| !matches!(c, '\'' | '`' | '-' | '"'))
            .collect();
        let words = line
            .split(|c: char| c == ' ' || ",.?!();:[]{}".contains(c))
            .filter(|word| !word.is_empty());
        for word in words {
            match self.words.iter().find(|(known, _)| known == word) {
                Some(&(_, 0)) => {}
                Some(&(_, group)) => self.said.push(group),
                None => {
                    // `Parse` counts the unknown word, as group 0, so no
                    // `said()` without group 1 or 9999 can match.
                    self.said.push(0);
                    self.vars[UNKNOWN_WORD] = u8::try_from(self.said.len()).expect("a short line");
                    self.flags[INPUT] = true;
                    return;
                }
            }
        }
        self.flags[INPUT] = !self.said.is_empty();
    }

    /// Checks an item number, which the interpreter stops the game for
    /// (error 23) if it is past the end of the `OBJECT` file's table.
    fn item_number(&self, item: u8) -> usize {
        let item = usize::from(item);
        assert!(item < self.items.len(), "item {item} is not in the table");
        item
    }

    fn item(&mut self, item: u8) -> &mut u8 {
        let item = self.item_number(item);
        &mut self.items[item]
    }

    /// Tests the condition starting at `pc`, after the opening `0xFF`.
    /// Returns whether it holds, and where the code after its closing
    /// `0xFF` starts.
    fn condition(&mut self, code: &[u8], mut pc: usize) -> (bool, usize) {
        let mut holds = true;
        let mut negate = false;
        loop {
            let op = code[pc];
            let a = || self.vars[usize::from(code[pc + 1])];
            let n = || code[pc + 2];
            let b = || self.vars[usize::from(code[pc + 2])];
            let (result, size) = match op {
                0xFF => return (holds, pc + 1),
                0xFD => {
                    negate = !negate;
                    pc += 1;
                    continue;
                }
                0x01 => (a() == n(), 3),
                0x02 => (a() == b(), 3),
                0x03 => (a() < n(), 3),
                0x04 => (a() < b(), 3),
                0x05 => (a() > n(), 3),
                0x06 => (a() > b(), 3),
                0x07 => (self.flags[usize::from(code[pc + 1])], 2),
                0x0C => (self.controllers[usize::from(code[pc + 1])], 2),
                0x09 => (self.items[self.item_number(code[pc + 1])] == 255, 2),
                0x0A => (self.items[self.item_number(code[pc + 1])] == b(), 3),
                0x0E => {
                    let count = usize::from(code[pc + 1]);
                    let groups: Vec<u16> = code[pc + 2..pc + 2 + 2 * count]
                        .chunks(2)
                        .map(|group| u16::from_le_bytes([group[0], group[1]]))
                        .collect();
                    // The interpreter does not run a test after one that
                    // fails, so this one cannot mark the line matched.
                    let matched = holds && self.said_matches(&groups);
                    if matched {
                        self.flags[SAID] = true;
                    }
                    (matched, 2 + 2 * count)
                }
                other => panic!("unknown condition {other:#04x}"),
            };
            holds &= result != negate;
            negate = false;
            pc += size;
        }
    }
}

impl Machine {
    /// The text `print` shows for a message, as Sierra's `_Print` formats
    /// it: `\` shows the next character, `%vN` variable `N`, with leading
    /// zeros to `W` digits if `|W` follows, and `%sN` string `N`. The
    /// numbers are every digit that follows, as the interpreter reads them.
    fn format(&self, message: &str) -> String {
        let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
            let mut n = 0usize;
            while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                n = n * 10 + digit.to_digit(10).expect("a digit") as usize;
            }
            n
        };
        let mut out = String::new();
        let mut chars = message.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => out.extend(chars.next()),
                '%' => match chars.next() {
                    Some('v') => {
                        let value = self.vars[number(&mut chars)].to_string();
                        let width = if chars.next_if_eq(&'|').is_some() {
                            number(&mut chars)
                        } else {
                            0
                        };
                        out.push_str(&format!("{value:0>width$}"));
                    }
                    Some('s') => out.push_str(&self.strings[number(&mut chars)]),
                    other => panic!("unsupported message sequence %{other:?}"),
                },
                c => out.push(c),
            }
        }
        out
    }
}

/// The messages of a logic resource's message section, decrypted.
fn messages(section: &[u8]) -> Vec<String> {
    let count = usize::from(section[0]);
    let table = &section[3..3 + 2 * count];
    let mut text = section[3 + 2 * count..].to_vec();
    xor(&mut text);
    let start = 2 + 2 * count;
    (0..count)
        .map(|i| {
            let offset = usize::from(u16::from_le_bytes([table[2 * i], table[2 * i + 1]])) - start;
            let end = text[offset..]
                .iter()
                .position(|&b| b == 0)
                .expect("a terminated message");
            String::from_utf8(text[offset..offset + end].to_vec()).expect("ASCII")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::logic::{self, Cond, Instr};
    use super::*;

    #[test]
    fn typed_lines_are_parsed_and_matched() {
        // Logic 0 turns input on, maps Tab, and reports what was typed.
        let report =
            |groups: Vec<u16>, message| Instr::If(Cond::Said(groups), vec![Instr::Print(message)]);
        let code = [
            Instr::If(
                Cond::Not(Box::new(Cond::IsSet(200))),
                vec![Instr::Set(200), Instr::AcceptInput, Instr::SetKey(9, 0, 5)],
            ),
            Instr::If(Cond::Controller(5), vec![Instr::Status]),
            report(vec![2, 5], 1),
            report(vec![2], 2),
            Instr::If(
                Cond::All(vec![
                    Cond::IsSet(INPUT as u8),
                    Cond::Not(Box::new(Cond::IsSet(SAID as u8))),
                ]),
                vec![Instr::Print(3)],
            ),
            Instr::Return,
        ];
        let messages = [
            b"take shell".to_vec(),
            b"take".to_vec(),
            b"unmatched %v9".to_vec(),
        ];
        let logic = logic::resource(&logic::encode(&code).unwrap(), &messages).unwrap();
        let words: Vec<(String, u16)> = [("a", 0), ("shell", 5), ("take", 2), ("the", 0)]
            .into_iter()
            .map(|(word, group)| (word.to_string(), group))
            .collect();
        let mut game = Machine::new(vec![logic]).with_words(&words);
        game.cycle();
        assert!(game.input);
        let mut typed = |line: &str| {
            game.type_line(line);
            game.printed()
        };
        assert_eq!(typed("Take the SHELL!"), ["take shell"]);
        assert_eq!(typed("take-"), ["take"]);
        // Unknown words: the position counts the words kept, from 1.
        assert_eq!(typed("the take xyzzy"), ["unmatched 2"]);
        assert_eq!(typed("take shell take"), ["unmatched 0"]);
        assert_eq!(typed("the a"), Vec::<String>::new());
        assert_eq!(typed(""), Vec::<String>::new());
        assert!(!game.press(9, 0));
        assert_eq!(game.take(), [Event::Inventory(vec![])]);
        assert!(!game.press(9, 1));
        assert_eq!(game.take(), []);
    }
}
