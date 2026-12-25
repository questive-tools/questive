//! AGI logic resources: bytecode and message sections.
//!
//! Only the commands the compiler currently emits are represented.

/// The key AGI uses to encrypt logic messages and the OBJECT file.
const XOR_KEY: &[u8] = b"Avis Durgan";

/// XOR-encrypts (or decrypts) data with the AGI key.
pub fn xor(data: &mut [u8]) {
    for (i, byte) in data.iter_mut().enumerate() {
        *byte ^= XOR_KEY[i % XOR_KEY.len()];
    }
}

/// A logic statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Instr {
    /// `assignn(vN, VALUE)`
    AssignN(u8, u8),
    /// `assignv(vN, vM)`: copies variable M to variable N.
    AssignV(u8, u8),
    /// `addn(vN, VALUE)`: adds VALUE to variable N, wrapping modulo 256.
    AddN(u8, u8),
    /// `addv(vN, vM)`: adds variable M to variable N, wrapping modulo 256.
    AddV(u8, u8),
    /// `subn(vN, VALUE)`: subtracts VALUE from variable N, wrapping modulo
    /// 256.
    SubN(u8, u8),
    /// `subv(vN, vM)`: subtracts variable M from variable N, wrapping
    /// modulo 256.
    SubV(u8, u8),
    /// `mul.n(vN, VALUE)`: multiplies variable N by VALUE, wrapping modulo
    /// 256.
    MulN(u8, u8),
    /// `mul.v(vN, vM)`: multiplies variable N by variable M, wrapping
    /// modulo 256.
    MulV(u8, u8),
    /// `div.n(vN, VALUE)`: divides variable N by VALUE, rounding down.
    /// VALUE must not be 0.
    DivN(u8, u8),
    /// `div.v(vN, vM)`: divides variable N by variable M, rounding down.
    /// Variable M must not be 0.
    DivV(u8, u8),
    /// `set(fN)`
    Set(u8),
    /// `reset(fN)`
    Reset(u8),
    /// `toggle(fN)`
    Toggle(u8),
    /// `new.room(N)`: switches to room N, ending the current cycle.
    NewRoom(u8),
    /// `call.v(vN)`: runs the logic numbered by variable N.
    CallV(u8),
    /// `load.pic(vN)`: loads the picture numbered by variable N.
    LoadPic(u8),
    /// `draw.pic(vN)`: draws the loaded picture numbered by variable N into
    /// the picture buffer, clearing it first.
    DrawPic(u8),
    /// `show.pic()`: shows the picture buffer on the screen.
    ShowPic,
    /// `discard.pic(vN)`: frees the picture numbered by variable N.
    DiscardPic(u8),
    /// `load.view(N)`: loads view N.
    LoadView(u8),
    /// `load.view.v(vN)`: loads the view numbered by variable N.
    LoadViewV(u8),
    /// `animate.obj(oN)`: adds object N to the objects the interpreter
    /// animates.
    AnimateObj(u8),
    /// `draw(oN)`: shows object N, first moving it to a nearby place it can
    /// be if it cannot be where it is.
    Draw(u8),
    /// `erase(oN)`: removes object N from the screen; nothing happens if it
    /// is not drawn.
    Erase(u8),
    /// `position(oN, X, Y)`: moves object N, which must not be drawn, to
    /// column X (its left edge) and row Y (its bottom edge).
    Position(u8, u8, u8),
    /// `position.v(oN, vX, vY)`: moves object N, which must not be drawn, to
    /// the column in variable X and the row in variable Y.
    PositionV(u8, u8, u8),
    /// `set.view(oN, V)`: shows object N with view V, which must be loaded.
    SetView(u8, u8),
    /// `set.view.v(oN, vV)`: shows object N with the view numbered by
    /// variable V, which must be loaded.
    SetViewV(u8, u8),
    /// `get.posn(oN, vX, vY)`: stores object N's position in variables X
    /// and Y.
    GetPosn(u8, u8, u8),
    /// `distance(oN, oM, vD)`: how far apart the middles of two objects'
    /// bottom rows are, along both axes together, at most 254, into a
    /// variable, or 255 if either is not drawn.
    Distance(u8, u8, u8),
    /// `set.cel(oN, C)`: shows cel C of object N's current loop. The object
    /// must have a view.
    SetCel(u8, u8),
    /// `last.cel(oN, vV)`: stores the number of the last cel of object N's
    /// current loop in variable V.
    LastCel(u8, u8),
    /// `set.loop`: shows a loop of the object's view, which must have it,
    /// keeping the object's cel if the loop has it.
    SetLoop(u8, u8),
    /// `current.loop`: the number of the loop the object shows, into a
    /// variable.
    CurrentLoop(u8, u8),
    /// `number.of.loops`: how many loops the object's view has, into a
    /// variable.
    NumberOfLoops(u8, u8),
    /// `current.cel(oN, vV)`: stores the number of object N's current cel in
    /// variable V.
    CurrentCel(u8, u8),
    /// `stop.cycling(oN)`: stops animating object N's cels.
    StopCycling(u8),
    /// `start.cycling(oN)`: animates object N's cels again.
    StartCycling(u8),
    /// `program.control()`: stops the arrow keys from moving `ego`, which
    /// keeps moving in the direction it has.
    ProgramControl,
    /// `player.control()`: lets the arrow keys move `ego`, as `new.room`
    /// does.
    PlayerControl,
    /// `step.size(oN, vM)`: moves object N by the number of pixels in
    /// variable M at a time.
    StepSize(u8, u8),
    /// `cycle.time(oN, vM)`: advances object N's cels once every so many
    /// cycles, the number in variable M.
    CycleTime(u8, u8),
    /// `normal.cycle(oN)`: makes object N's cels go round and round, ending
    /// an `end.of.loop`, and starts them.
    NormalCycle(u8),
    /// `end.of.loop(oN, fM)`: shows object N's cels from the current one to
    /// its loop's last, then sets flag M and stops them.
    EndOfLoop(u8, u8),
    /// `move.obj.v(oN, vX, vY, vS, fD)`: moves object N, S pixels at a time,
    /// until it is less than that from column X and row Y on both axes, then
    /// sets flag D, which is reset first. That can be at once.
    MoveObjV(u8, u8, u8, u8, u8),
    /// `stop.motion(oN)`: stops object N, and what `move.obj` does.
    StopMotion(u8),
    /// `get.dir(oN, vM)`: object N's direction, into a variable: 0 if it is
    /// not moving, then clockwise from 1, up.
    GetDir(u8, u8),
    /// `set.loop.v(oN, vM)`: gives object N the loop whose number is in
    /// variable M.
    SetLoopV(u8, u8),
    /// `fix.loop(oN)`: keeps object N's loop as it moves.
    FixLoop(u8),
    /// `release.loop(oN)`: lets the interpreter choose object N's loop from
    /// its direction again.
    ReleaseLoop(u8),
    /// `ignore.horizon(oN)`: lets object N be above the horizon.
    IgnoreHorizon(u8),
    /// `ignore.objs(oN)`: object N neither collides with other objects nor
    /// stops them.
    IgnoreObjs(u8),
    /// `set.key(ASCII, SCAN, cN)`: sets controller N when the key with
    /// these ASCII and scan codes is pressed.
    SetKey(u8, u8, u8),
    /// `get(iN)`: moves inventory item N to room 255, carried.
    Get(u8),
    /// `get.v(vITEM)`: as `get`, for the item a variable names.
    GetV(u8),
    /// `drop(iN)`: moves inventory item N to room 0, nowhere.
    Drop(u8),
    /// `put(iN, vM)`: moves inventory item N to the room numbered by
    /// variable M.
    Put(u8, u8),
    /// `put.v(vITEM, vROOM)`: as `put`, for the item a variable names.
    PutV(u8, u8),
    /// `get.room.v(vN, vM)`: the room of the inventory item numbered by
    /// variable N, 255 if it is carried, into variable M.
    GetRoomV(u8, u8),
    /// `save.game()`: asks the player where and under what description to
    /// save the game, and saves it.
    SaveGame,
    /// `restore.game()`: asks the player which saved game to restore, and
    /// restores it. Logic 0 then runs again from the start, with the
    /// restored values and the interpreter's restore flag (f12) set.
    RestoreGame,
    /// `restart.game()`: asks the player whether to restart, and if so
    /// clears the variables and flags and runs logic 0 again from the start,
    /// with the restart flag (f6) set.
    RestartGame,
    /// `accept.input()`: shows the input line and lets the player type.
    AcceptInput,
    /// `status()`: shows the inventory screen, the names of the items
    /// carried, until a key is pressed.
    Status,
    /// `print(mN)`: messages are numbered from 1.
    Print(u8),
    /// `set.string(sN, mM)`: copies message `M` into string `N`.
    SetString(u8, u8),
    /// `quit(N)`: with 1, quits without asking; with 0, asks the player
    /// first.
    Quit(u8),
    /// `return()`
    Return,
    /// `if (COND) { BODY }`
    If(Cond, Vec<Instr>),
}

/// An `if` condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    /// `equaln(vN, VALUE)`
    EqualN(u8, u8),
    /// `equalv(vN, vM)`
    EqualV(u8, u8),
    /// `lessn(vN, VALUE)`
    LessN(u8, u8),
    /// `lessv(vN, vM)`
    LessV(u8, u8),
    /// `greatern(vN, VALUE)`
    GreaterN(u8, u8),
    /// `greaterv(vN, vM)`
    GreaterV(u8, u8),
    /// `isset(fN)`
    IsSet(u8),
    /// `controller(cN)`: whether controller N was set this cycle.
    Controller(u8),
    /// `has(iN)`: whether inventory item N is in room 255, carried.
    Has(u8),
    /// `obj.in.room(iN, vM)`: whether inventory item N is in the room
    /// numbered by variable M.
    ObjInRoom(u8, u8),
    /// `!COND`: COND must be a single test, not [`Cond::All`] or another
    /// [`Cond::Not`]. How Sierra's interpreter treats consecutive `!`
    /// markers has not been established.
    Not(Box<Cond>),
    /// `said(GROUP, ...)`: whether the line typed this cycle is these word
    /// groups, if no `said()` has matched it yet. A match marks it matched
    /// (flag 4). Group 1 matches any word, and 9999 the rest of the line,
    /// even nothing.
    Said(Vec<u16>),
    /// `COND && COND && ...`. The interpreter runs none after one that fails.
    All(Vec<Cond>),
}

/// Bytecode too large for a 16-bit length or block offset.
#[derive(Debug, PartialEq, Eq)]
pub struct TooLarge;

/// Encodes statements as AGI bytecode.
pub fn encode(code: &[Instr]) -> Result<Vec<u8>, TooLarge> {
    let mut out = Vec::new();
    for instr in code {
        match instr {
            Instr::Return => out.push(0x00),
            Instr::AssignN(var, value) => out.extend([0x03, *var, *value]),
            Instr::AssignV(var, from) => out.extend([0x04, *var, *from]),
            Instr::AddN(var, value) => out.extend([0x05, *var, *value]),
            Instr::AddV(var, other) => out.extend([0x06, *var, *other]),
            Instr::SubN(var, value) => out.extend([0x07, *var, *value]),
            Instr::SubV(var, other) => out.extend([0x08, *var, *other]),
            Instr::MulN(var, value) => out.extend([0xA5, *var, *value]),
            Instr::MulV(var, other) => out.extend([0xA6, *var, *other]),
            Instr::DivN(var, value) => out.extend([0xA7, *var, *value]),
            Instr::DivV(var, other) => out.extend([0xA8, *var, *other]),
            Instr::Set(flag) => out.extend([0x0C, *flag]),
            Instr::Reset(flag) => out.extend([0x0D, *flag]),
            Instr::Toggle(flag) => out.extend([0x0E, *flag]),
            Instr::NewRoom(room) => out.extend([0x12, *room]),
            Instr::CallV(var) => out.extend([0x17, *var]),
            Instr::LoadPic(var) => out.extend([0x18, *var]),
            Instr::DrawPic(var) => out.extend([0x19, *var]),
            Instr::ShowPic => out.push(0x1A),
            Instr::DiscardPic(var) => out.extend([0x1B, *var]),
            Instr::LoadView(view) => out.extend([0x1E, *view]),
            Instr::LoadViewV(var) => out.extend([0x1F, *var]),
            Instr::AnimateObj(object) => out.extend([0x21, *object]),
            Instr::Draw(object) => out.extend([0x23, *object]),
            Instr::Position(object, x, y) => out.extend([0x25, *object, *x, *y]),
            Instr::PositionV(object, x, y) => out.extend([0x26, *object, *x, *y]),
            Instr::SetView(object, view) => out.extend([0x29, *object, *view]),
            Instr::SetViewV(object, var) => out.extend([0x2A, *object, *var]),
            Instr::GetPosn(object, x, y) => out.extend([0x27, *object, *x, *y]),
            Instr::Distance(a, b, var) => out.extend([0x45, *a, *b, *var]),
            Instr::SetCel(object, cel) => out.extend([0x2F, *object, *cel]),
            Instr::SetLoop(object, lp) => out.extend([0x2B, *object, *lp]),
            Instr::CurrentLoop(object, var) => out.extend([0x33, *object, *var]),
            Instr::NumberOfLoops(object, var) => out.extend([0x35, *object, *var]),
            Instr::StepSize(object, var) => out.extend([0x4F, *object, *var]),
            Instr::CycleTime(object, var) => out.extend([0x4C, *object, *var]),
            Instr::NormalCycle(object) => out.extend([0x48, *object]),
            Instr::EndOfLoop(object, flag) => out.extend([0x49, *object, *flag]),
            Instr::MoveObjV(object, x, y, step, done) => {
                out.extend([0x52, *object, *x, *y, *step, *done]);
            }
            Instr::StopMotion(object) => out.extend([0x4D, *object]),
            Instr::GetDir(object, var) => out.extend([0x57, *object, *var]),
            Instr::SetLoopV(object, var) => out.extend([0x2C, *object, *var]),
            Instr::FixLoop(object) => out.extend([0x2D, *object]),
            Instr::ReleaseLoop(object) => out.extend([0x2E, *object]),
            Instr::LastCel(object, var) => out.extend([0x31, *object, *var]),
            Instr::CurrentCel(object, var) => out.extend([0x32, *object, *var]),
            Instr::StopCycling(object) => out.extend([0x46, *object]),
            Instr::StartCycling(object) => out.extend([0x47, *object]),
            Instr::Erase(object) => out.extend([0x24, *object]),
            Instr::ProgramControl => out.push(0x83),
            Instr::PlayerControl => out.push(0x84),
            Instr::IgnoreHorizon(object) => out.extend([0x3D, *object]),
            Instr::IgnoreObjs(object) => out.extend([0x43, *object]),
            Instr::SetKey(ascii, scan, controller) => {
                out.extend([0x79, *ascii, *scan, *controller]);
            }
            Instr::Get(item) => out.extend([0x5C, *item]),
            Instr::GetV(item) => out.extend([0x5D, *item]),
            Instr::Drop(item) => out.extend([0x5E, *item]),
            Instr::Put(item, var) => out.extend([0x5F, *item, *var]),
            Instr::PutV(item, var) => out.extend([0x60, *item, *var]),
            Instr::GetRoomV(item, room) => out.extend([0x61, *item, *room]),
            Instr::SaveGame => out.push(0x7D),
            Instr::RestoreGame => out.push(0x7E),
            Instr::RestartGame => out.push(0x80),
            Instr::AcceptInput => out.push(0x78),
            Instr::Status => out.push(0x7C),
            Instr::Print(message) => out.extend([0x65, *message]),
            Instr::SetString(string, message) => out.extend([0x72, *string, *message]),
            Instr::Quit(mode) => out.extend([0x86, *mode]),
            Instr::If(cond, body) => {
                out.push(0xFF);
                encode_cond(cond, &mut out);
                out.push(0xFF);
                let body = encode(body)?;
                let len = u16::try_from(body.len()).map_err(|_| TooLarge)?;
                out.extend(len.to_le_bytes());
                out.extend(body);
            }
        }
    }
    Ok(out)
}

fn encode_cond(cond: &Cond, out: &mut Vec<u8>) {
    match cond {
        Cond::EqualN(var, value) => out.extend([0x01, *var, *value]),
        Cond::EqualV(var, other) => out.extend([0x02, *var, *other]),
        Cond::LessN(var, value) => out.extend([0x03, *var, *value]),
        Cond::LessV(var, other) => out.extend([0x04, *var, *other]),
        Cond::GreaterN(var, value) => out.extend([0x05, *var, *value]),
        Cond::GreaterV(var, other) => out.extend([0x06, *var, *other]),
        Cond::IsSet(flag) => out.extend([0x07, *flag]),
        Cond::Controller(controller) => out.extend([0x0C, *controller]),
        Cond::Has(item) => out.extend([0x09, *item]),
        Cond::ObjInRoom(item, var) => out.extend([0x0A, *item, *var]),
        Cond::Said(groups) => {
            out.extend([0x0E, u8::try_from(groups.len()).expect("a few words")]);
            for group in groups {
                out.extend(group.to_le_bytes());
            }
        }
        Cond::Not(inner) => {
            assert!(
                !matches!(**inner, Cond::All(_) | Cond::Not(_)),
                "`!` applies to one test"
            );
            out.push(0xFD);
            encode_cond(inner, out);
        }
        Cond::All(conds) => {
            for cond in conds {
                encode_cond(cond, out);
            }
        }
    }
}

/// Builds a logic resource: a 2-byte code length, the bytecode, then the
/// message section. Message offsets are relative to the byte after the
/// message count, and the message text is encrypted.
pub fn resource(code: &[u8], messages: &[Vec<u8>]) -> Result<Vec<u8>, TooLarge> {
    let count = u8::try_from(messages.len()).map_err(|_| TooLarge)?;
    let table_len = 2 + 2 * messages.len();
    let mut text = Vec::new();
    let mut offsets = Vec::new();
    for message in messages {
        let offset = u16::try_from(table_len + text.len()).map_err(|_| TooLarge)?;
        offsets.push(offset);
        text.extend_from_slice(message);
        text.push(0);
    }
    xor(&mut text);
    let end = u16::try_from(table_len + text.len()).map_err(|_| TooLarge)?;
    let code_len = u16::try_from(code.len()).map_err(|_| TooLarge)?;

    let mut out = Vec::new();
    out.extend(code_len.to_le_bytes());
    out.extend_from_slice(code);
    out.push(count);
    out.extend(end.to_le_bytes());
    for offset in offsets {
        out.extend(offset.to_le_bytes());
    }
    out.extend(text);
    u16::try_from(out.len()).map_err(|_| TooLarge)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_round_trips() {
        let mut data = b"Hello, World!".to_vec();
        xor(&mut data);
        assert_eq!(
            &data[..4],
            &[b'H' ^ b'A', b'e' ^ b'v', b'l' ^ b'i', b'l' ^ b's']
        );
        xor(&mut data);
        assert_eq!(data, b"Hello, World!");
    }

    #[test]
    fn encodes_the_experiment_logic() {
        // The logic validated in docs/research/agi-backend.md:
        // if (!isset(f200)) { set(f200); print(m1); quit(1); } return();
        let code = [
            Instr::If(
                Cond::Not(Box::new(Cond::IsSet(200))),
                vec![Instr::Set(200), Instr::Print(1), Instr::Quit(1)],
            ),
            Instr::Return,
        ];
        assert_eq!(
            encode(&code).unwrap(),
            [
                0xFF, 0xFD, 0x07, 200, 0xFF, 6, 0, 0x0C, 200, 0x65, 1, 0x86, 1, 0x00
            ]
        );
    }

    #[test]
    fn other_commands() {
        let code = [Instr::NewRoom(3), Instr::CallV(0)];
        assert_eq!(encode(&code).unwrap(), [0x12, 3, 0x17, 0]);
        let code = [Instr::SaveGame, Instr::RestoreGame, Instr::RestartGame];
        assert_eq!(encode(&code).unwrap(), [0x7D, 0x7E, 0x80]);
        let code = [
            Instr::AssignN(200, 7),
            Instr::LoadPic(200),
            Instr::DrawPic(200),
            Instr::DiscardPic(200),
            Instr::ShowPic,
        ];
        assert_eq!(
            encode(&code).unwrap(),
            [0x03, 200, 7, 0x18, 200, 0x19, 200, 0x1B, 200, 0x1A]
        );
    }

    #[test]
    fn object_and_key_commands() {
        let code = [
            Instr::SetKey(0, 0x2C, 1),
            Instr::If(Cond::Controller(1), vec![Instr::Quit(0)]),
            Instr::If(Cond::EqualN(2, 4), vec![Instr::NewRoom(3)]),
            Instr::AnimateObj(0),
            Instr::LoadView(2),
            Instr::SetView(0, 2),
            Instr::If(
                Cond::IsSet(201),
                vec![Instr::Reset(201), Instr::Position(0, 80, 140)],
            ),
            Instr::Draw(0),
            Instr::GetPosn(0, 201, 202),
            Instr::Distance(0, 1, 203),
            Instr::AssignV(203, 201),
            Instr::If(
                Cond::All(vec![Cond::EqualV(201, 203), Cond::EqualN(6, 0)]),
                vec![Instr::StopCycling(0), Instr::SetCel(0, 0)],
            ),
            Instr::StartCycling(0),
        ];
        assert_eq!(
            encode(&code).unwrap(),
            [
                0x79, 0, 0x2C, 1, //
                0xFF, 0x0C, 1, 0xFF, 2, 0, 0x86, 0, //
                0xFF, 0x01, 2, 4, 0xFF, 2, 0, 0x12, 3, //
                0x21, 0, 0x1E, 2, 0x29, 0, 2, //
                0xFF, 0x07, 201, 0xFF, 6, 0, 0x0D, 201, 0x25, 0, 80, 140, //
                0x23, 0, //
                0x27, 0, 201, 202, 0x45, 0, 1, 203, 0x04, 203, 201, //
                0xFF, 0x02, 201, 203, 0x01, 6, 0, 0xFF, 5, 0, 0x46, 0, 0x2F, 0, 0, //
                0x47, 0,
            ]
        );
    }

    #[test]
    fn inventory_item_commands() {
        let code = [
            Instr::Get(1),
            Instr::Drop(2),
            Instr::PositionV(3, 40, 41),
            Instr::AssignN(220, 7),
            Instr::Put(255, 220),
            Instr::If(
                Cond::All(vec![
                    Cond::Has(1),
                    Cond::Not(Box::new(Cond::ObjInRoom(2, 220))),
                ]),
                vec![Instr::Return],
            ),
        ];
        assert_eq!(
            encode(&code).unwrap(),
            [
                0x5C, 1, 0x5E, 2, 0x26, 3, 40, 41, 0x03, 220, 7, 0x5F, 255, 220, //
                0xFF, 0x09, 1, 0xFD, 0x0A, 2, 220, 0xFF, 1, 0, 0x00,
            ]
        );
    }

    #[test]
    fn input_commands() {
        // As the probe encoded them (docs/research/agi-inventory-input).
        let code = [
            Instr::AcceptInput,
            Instr::If(Cond::Said(vec![2, 300]), vec![Instr::Status]),
        ];
        assert_eq!(
            encode(&code).unwrap(),
            [0x78, 0xFF, 0x0E, 2, 2, 0, 44, 1, 0xFF, 1, 0, 0x7C]
        );
    }

    #[test]
    fn arithmetic_and_comparisons() {
        let code = [
            Instr::AddN(40, 1),
            Instr::AddV(40, 41),
            Instr::SubN(40, 2),
            Instr::SubV(40, 41),
            Instr::MulN(40, 3),
            Instr::MulV(40, 41),
            Instr::DivN(40, 4),
            Instr::DivV(40, 41),
            Instr::Toggle(40),
            Instr::If(
                Cond::All(vec![
                    Cond::LessN(40, 5),
                    Cond::LessV(40, 41),
                    Cond::GreaterN(40, 6),
                    Cond::GreaterV(40, 41),
                ]),
                vec![],
            ),
        ];
        assert_eq!(
            encode(&code).unwrap(),
            [
                0x05, 40, 1, 0x06, 40, 41, 0x07, 40, 2, 0x08, 40, 41, //
                0xA5, 40, 3, 0xA6, 40, 41, 0xA7, 40, 4, 0xA8, 40, 41, //
                0x0E, 40, //
                0xFF, 0x03, 40, 5, 0x04, 40, 41, 0x05, 40, 6, 0x06, 40, 41, 0xFF, 0, 0,
            ]
        );
    }

    #[test]
    fn resource_layout() {
        let data = resource(&[0x00], &[b"Hi".to_vec(), b"".to_vec()]).unwrap();
        // Code length and code.
        assert_eq!(&data[..3], &[1, 0, 0x00]);
        // Two messages; text ends 6 + 3 + 1 bytes after the count.
        assert_eq!(&data[3..6], &[2, 10, 0]);
        // Offsets relative to the byte after the count.
        assert_eq!(&data[6..10], &[6, 0, 9, 0]);
        let mut text = data[10..].to_vec();
        xor(&mut text);
        assert_eq!(text, b"Hi\0\0");
    }

    #[test]
    fn too_many_messages() {
        let messages = vec![Vec::new(); 256];
        assert_eq!(resource(&[], &messages), Err(TooLarge));
    }

    #[test]
    fn too_large_block() {
        let body = vec![Instr::Return; 0x10000];
        let code = [Instr::If(Cond::IsSet(0), body)];
        assert_eq!(encode(&code), Err(TooLarge));
    }
}
