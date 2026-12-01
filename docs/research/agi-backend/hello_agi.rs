//! Throwaway experiment for docs/research/agi-backend.md.
//!
//! This is not production code. It writes a minimal "Hello, World!" AGI game
//! directly from Rust, with no dependencies, to show that the resource layer is
//! small enough to own. Build and run it with:
//!
//!     rustc --edition 2024 -O hello_agi.rs -o hello_agi
//!     ./hello_agi v2 out/v2 [--pic] [--quit]
//!     ./hello_agi v3 out/v3 [GAME_ID] [--lzw] [--pic [--pic-compress]] [--quit]
//!
//! AGI 3 file names start with a game ID (default `QV`). Stock AGI 3
//! interpreters have their game's ID built in, so testing on one needs that
//! ID, for example `GR` for the Gold Rush! interpreter.
//!
//! With `--lzw`, logic 0 is stored LZW-compressed. To exercise 10- and 11-bit
//! codes and table resets, "Hello, World!" is then the last of 200 messages;
//! the first 199 are deterministic filler that is never printed.
//!
//! With `--pic`, logic 0 also draws and shows a test picture (picture 0)
//! before printing. With `--pic-compress` (AGI 3 only), that picture is stored
//! with AGI 3 picture compression.
//!
//! With `--quit`, the game exits to DOS once the message is dismissed.
//!
//! The output holds game data only. Interpreter binaries are not included.

use std::fs;
use std::path::Path;

const XOR_KEY: &[u8] = b"Avis Durgan";

fn xor(data: &mut [u8]) {
    for (i, b) in data.iter_mut().enumerate() {
        *b ^= XOR_KEY[i % XOR_KEY.len()];
    }
}

/// Encodes a logic resource: a 2-byte code length, the bytecode, then the
/// message section. Messages are numbered from 1. Offsets in the message
/// section are relative to the byte after the message count. Message text is
/// encrypted unless the logic will be stored compressed.
fn logic(code: &[u8], messages: &[String], encrypt: bool) -> Vec<u8> {
    let mut text = Vec::new();
    let mut offsets = Vec::new();
    let table_len = 2 + 2 * messages.len();
    for m in messages {
        offsets.push((table_len + text.len()) as u16);
        text.extend_from_slice(m.as_bytes());
        text.push(0);
    }
    if encrypt {
        xor(&mut text);
    }

    let mut out = Vec::new();
    out.extend_from_slice(&(code.len() as u16).to_le_bytes());
    out.extend_from_slice(code);
    out.push(messages.len() as u8);
    out.extend_from_slice(&((table_len + text.len()) as u16).to_le_bytes());
    for o in offsets {
        out.extend_from_slice(&o.to_le_bytes());
    }
    out.extend_from_slice(&text);
    out
}

/// AGI 3 LZW: codes are packed least significant bit first, 256 resets the
/// table, 257 ends the stream, and new entries start at 258. Code width grows
/// from 9 to at most 11 bits. The width of each code follows the decoder,
/// which adds a table entry one code later than the encoder does.
fn lzw_compress(data: &[u8]) -> Vec<u8> {
    use std::collections::HashMap;

    struct Writer {
        out: Vec<u8>,
        acc: u32,
        bits: u32,
        // Codes emitted since the last reset, including the first literal.
        count: u32,
    }
    impl Writer {
        fn emit(&mut self, code: u16) {
            // The decoder's next free entry when it reads this code.
            let decoder_next = 0x102 + self.count.saturating_sub(1);
            let width = match decoder_next {
                ..0x200 => 9,
                0x200..0x400 => 10,
                _ => 11,
            };
            self.acc |= u32::from(code) << self.bits;
            self.bits += width;
            while self.bits >= 8 {
                self.out.push(self.acc as u8);
                self.acc >>= 8;
                self.bits -= 8;
            }
            self.count += 1;
        }
        fn reset(&mut self) {
            self.emit(0x100);
            self.count = 0;
        }
    }

    // The decoder's table has 0x800 entries. When reading code n after a
    // reset (n >= 1) it writes entry 0x102 + n - 1, so reset before that
    // would pass 0x7FF.
    const MAX_CODES: u32 = 0x7FF - 0x102 + 1;

    let mut w = Writer {
        out: Vec::new(),
        acc: 0,
        bits: 0,
        count: 0,
    };
    let mut table: HashMap<(u16, u8), u16> = HashMap::new();
    let mut next = 0x102u16;
    w.reset();

    let mut prefix: Option<u16> = None;
    for &c in data {
        let Some(p) = prefix else {
            prefix = Some(u16::from(c));
            continue;
        };
        if let Some(&code) = table.get(&(p, c)) {
            prefix = Some(code);
            continue;
        }
        w.emit(p);
        table.insert((p, c), next);
        next += 1;
        prefix = Some(u16::from(c));
        if w.count >= MAX_CODES {
            w.reset();
            table.clear();
            next = 0x102;
        }
    }
    if let Some(p) = prefix {
        w.emit(p);
    }
    w.emit(0x101);
    if w.bits > 0 {
        w.out.push(w.acc as u8);
    }
    w.out
}

/// Deterministic filler text, so compressed output is reproducible.
fn filler(n: usize, len: usize) -> String {
    let mut state = n as u32 * 2_654_435_761 + 1;
    (0..len)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            b"abcdefghijklmnopqrstuvwxyz "[(state >> 16) as usize % 27] as char
        })
        .collect()
}

/// A test picture with several visual and priority colour changes, so that
/// compressed colour nibbles shift the alignment of the bytes that follow.
/// Coordinates are (x, y) with x in 0..160 and y in 0..168.
fn test_picture() -> Vec<u8> {
    vec![
        0xF0, 0x04, 0xF6, 10, 10, 149, 10, 149, 157, 10, 157, 10, 10, // red box
        0xF2, 0x05, 0xF0, 0x0E, 0xF8, 20, 20, 0xF3, // yellow fill inside
        0xF0, 0x01, 0xF6, 10, 10, 149, 157, // blue diagonal
        0xF0, 0x02, 0xF6, 10, 157, 149, 10, // green diagonal
        0xF0, 0x0C, 0xF8, 2, 2, // light red fill outside
        0xF1, 0xF6, 0, 0, 159, 0, // visual drawing off: draws nothing
        0xF0, 0x00, 0xF6, 0, 167, 159, 167, // black bottom line
        0xFF,
    ]
}

/// AGI 3 picture compression: the colour argument after each 0xF0 (visual)
/// or 0xF2 (priority) byte is stored as one nibble. Every other byte keeps
/// 8 bits, even when that leaves it split across two stored bytes. Nibbles are
/// packed high first, and the last byte is padded with zero.
fn pic_compress(data: &[u8]) -> Vec<u8> {
    let mut nibbles = Vec::new();
    let mut colour_next = false;
    for &b in data {
        if colour_next {
            assert!(b < 16, "colour {b} does not fit in a nibble");
            nibbles.push(b);
        } else {
            nibbles.extend_from_slice(&[b >> 4, b & 0xF]);
        }
        colour_next = !colour_next && (b == 0xF0 || b == 0xF2);
    }
    nibbles
        .chunks(2)
        .map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or(0))
        .collect()
}

/// A 3-byte directory entry: 4-bit volume, 20-bit offset, big-endian.
fn dir_entry(vol: u8, offset: u32) -> [u8; 3] {
    assert!(vol < 16 && offset < 1 << 20);
    [
        (vol << 4) | (offset >> 16) as u8,
        (offset >> 8) as u8,
        offset as u8,
    ]
}

/// WORDS.TOK with no vocabulary: 26 empty letter offsets and a terminator.
fn words_tok() -> Vec<u8> {
    let mut out = vec![0; 52];
    out.push(0);
    out
}

/// OBJECT with a single placeholder inventory item "?" in room 0.
fn object_file(max_animated_objects: u8) -> Vec<u8> {
    let names: &[&[u8]] = &[b"?\0"];
    let header_len = 3 * names.len();
    let mut out = Vec::new();
    out.extend_from_slice(&(header_len as u16).to_le_bytes());
    out.push(max_animated_objects);
    let mut offset = header_len;
    for name in names {
        out.extend_from_slice(&(offset as u16).to_le_bytes());
        out.push(0); // starting room
        offset += name.len();
    }
    for name in names {
        out.extend_from_slice(name);
    }
    xor(&mut out);
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Compression {
    None,
    Lzw,
    Picture,
}

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let mut flag = |name: &str| {
        let present = args.iter().any(|a| a == name);
        args.retain(|a| a != name);
        present
    };
    let lzw = flag("--lzw");
    let pic = flag("--pic");
    let quit = flag("--quit");
    let compress_pic = flag("--pic-compress");
    let v3_only = lzw || compress_pic;
    let (version, out_dir, game_id) = match args.as_slice() {
        _ if compress_pic && !pic => usage(),
        [_, v, dir] if v == "v2" && !v3_only => (v.as_str(), Path::new(dir), "QV"),
        [_, v, dir] if v == "v3" => (v.as_str(), Path::new(dir), "QV"),
        [_, v, dir, id] if v == "v3" => (v.as_str(), Path::new(dir), id.as_str()),
        _ => usage(),
    };
    fs::create_dir_all(out_dir).expect("create output directory");

    let mut messages: Vec<String> = Vec::new();
    if lzw {
        messages.extend((1..200).map(|n| filler(n, 40)));
    }
    messages.push("Hello, World!".to_string());

    // Equivalent logic source:
    //     if (!isset(f200)) {
    //         set(f200);
    //         // With --pic:
    //         v220 = 0; load.pic(v220); draw.pic(v220); show.pic();
    //         print(m_last);
    //         quit(1); // With --quit
    //     }
    //     return();
    let mut block = vec![0x0C, 200]; // set(f200)
    if pic {
        block.extend_from_slice(&[0x03, 220, 0]); // assignn(v220, 0)
        block.extend_from_slice(&[0x18, 220]); // load.pic(v220)
        block.extend_from_slice(&[0x19, 220]); // draw.pic(v220)
        block.push(0x1A); // show.pic()
    }
    block.extend_from_slice(&[0x65, messages.len() as u8]); // print(m_last)
    if quit {
        block.extend_from_slice(&[0x86, 1]); // quit(1): exit without asking
    }
    let mut code = vec![0xFF, 0xFD, 0x07, 200, 0xFF]; // if (!isset(f200))
    code.extend_from_slice(&(block.len() as u16).to_le_bytes()); // skip if false
    code.extend_from_slice(&block);
    code.push(0x00); // return

    let logic0 = logic(&code, &messages, !lzw);
    let picture0 = if pic {
        test_picture()
    } else {
        vec![0xFF] // empty picture: end-of-picture command only
    };

    // Each resource goes into VOL 0. In AGI v3 the top bit of the volume byte
    // marks a picture-compressed resource. The interpreter then always applies
    // picture decompression, even if the sizes are equal, so an uncompressed
    // picture must not set it. Otherwise a stored size equal to the
    // uncompressed size means not compressed, and a different size means LZW.
    let mut vol = Vec::new();
    let mut put = |name: &str, data: &[u8], compression: Compression| -> u32 {
        let offset = vol.len() as u32;
        vol.extend_from_slice(&[0x12, 0x34]);
        let len = (data.len() as u16).to_le_bytes();
        if version == "v2" {
            vol.push(0);
            vol.extend_from_slice(&len);
            vol.extend_from_slice(data);
        } else {
            let stored = match compression {
                Compression::None => data.to_vec(),
                Compression::Lzw => lzw_compress(data),
                Compression::Picture => pic_compress(data),
            };
            if compression != Compression::None {
                assert_ne!(stored.len(), data.len(), "compressed size must differ");
                eprintln!(
                    "{name}: {} bytes, stored {} bytes",
                    data.len(),
                    stored.len()
                );
            }
            vol.push(if compression == Compression::Picture {
                0x80
            } else {
                0
            });
            vol.extend_from_slice(&len);
            vol.extend_from_slice(&(stored.len() as u16).to_le_bytes());
            vol.extend_from_slice(&stored);
        }
        offset
    };
    let logic_compression = if lzw {
        Compression::Lzw
    } else {
        Compression::None
    };
    let pic_compression = if compress_pic {
        Compression::Picture
    } else {
        Compression::None
    };
    let logdir = dir_entry(0, put("logic 0", &logic0, logic_compression)).to_vec();
    let picdir = dir_entry(0, put("picture 0", &picture0, pic_compression)).to_vec();
    let viewdir: Vec<u8> = Vec::new();
    let snddir: Vec<u8> = Vec::new();

    let write = |name: &str, data: &[u8]| fs::write(out_dir.join(name), data).expect(name);
    write("WORDS.TOK", &words_tok());
    write("OBJECT", &object_file(16));

    if version == "v2" {
        write("LOGDIR", &logdir);
        write("PICDIR", &picdir);
        write("VIEWDIR", &viewdir);
        write("SNDDIR", &snddir);
        write("VOL.0", &vol);
    } else {
        let mut dir = Vec::new();
        let mut offset = 8u16;
        for block in [&logdir, &picdir, &viewdir, &snddir] {
            dir.extend_from_slice(&offset.to_le_bytes());
            offset += block.len() as u16;
        }
        for block in [&logdir, &picdir, &viewdir, &snddir] {
            dir.extend_from_slice(block);
        }
        write(&format!("{game_id}DIR"), &dir);
        write(&format!("{game_id}VOL.0"), &vol);
    }
}

fn usage() -> ! {
    eprintln!(
        "usage: hello_agi v2 OUTPUT_DIR [--pic] [--quit]\n       \
         hello_agi v3 OUTPUT_DIR [GAME_ID] [--lzw] [--pic [--pic-compress]] [--quit]"
    );
    std::process::exit(2);
}
