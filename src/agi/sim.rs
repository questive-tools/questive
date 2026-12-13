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
}

/// A saved game: the variables and flags, the script buffer, the key
/// mappings, the inventory items' rooms and the animated objects.
#[derive(Clone)]
pub struct Saved {
    vars: [u8; 256],
    flags: [bool; 256],
    script: Vec<Entry>,
    keys: Vec<[u8; 3]>,
    items: Vec<u8>,
    objects: [Object; OBJECTS],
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
    quit: bool,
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
}

/// Set during the first cycle in a room.
const NEW_ROOM: usize = 5;
/// The edge `ego` has walked into.
const EGO_EDGE: usize = 2;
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

    /// Runs one cycle. Returns whether it changed rooms.
    pub fn cycle(&mut self) -> bool {
        assert!(!self.quit, "the game has quit");
        match self.run(0) {
            Some(Stop::NewRoom) => true,
            Some(Stop::Quit) => {
                self.quit = true;
                false
            }
            None => {
                self.flags[NEW_ROOM] = false;
                false
            }
        }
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
                Event::Picture(_) | Event::ShowPic | Event::Draw(_) => None,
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
                    self.vars[EGO_EDGE] = 0;
                    self.flags[NEW_ROOM] = true;
                    self.script.clear();
                    // `NewRoom` takes every object off the screen.
                    for object in &mut self.objects {
                        object.drawn = false;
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
                0x1A => {
                    self.events.push(Event::ShowPic);
                    1
                }
                0x23 => {
                    self.events.push(Event::Draw(arg(0)));
                    self.object(arg(0)).drawn = true;
                    2
                }
                0x24 => {
                    self.object(arg(0)).drawn = false;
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
                0x5E => {
                    *self.item(arg(0)) = 0;
                    2
                }
                0x5F => {
                    *self.item(arg(0)) = self.vars[var(1)];
                    3
                }
                0x86 => return Some(Stop::Quit),
                // Graphics, keys, saving and restoring, which the tests do
                // themselves.
                0x21 | 0x3D | 0x43 | 0x46 | 0x47 => 2,
                0x7D | 0x7E | 0x80 => 1,
                0x29 | 0x2F => 3,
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
    fn condition(&self, code: &[u8], mut pc: usize) -> (bool, usize) {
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
                0x0C => (false, 2),
                0x09 => (self.items[self.item_number(code[pc + 1])] == 255, 2),
                0x0A => (self.items[self.item_number(code[pc + 1])] == b(), 3),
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
