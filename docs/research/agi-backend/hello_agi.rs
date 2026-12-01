//! Throwaway experiment for docs/research/agi-backend.md.
//!
//! This is not production code. It writes a minimal "Hello, World!" AGI game
//! directly from Rust, with no dependencies, to show that the resource layer is
//! small enough to own. Build and run it with:
//!
//!     rustc --edition 2024 -O hello_agi.rs -o hello_agi
//!     ./hello_agi v2 out/v2
//!     ./hello_agi v3 out/v3 [GAME_ID]
//!
//! AGI 3 file names start with a game ID (default `QV`). Stock AGI 3
//! interpreters have their game's ID built in, so testing on one needs that
//! ID, for example `GR` for the Gold Rush! interpreter.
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
/// section are relative to the byte after the message count.
fn logic(code: &[u8], messages: &[&str]) -> Vec<u8> {
    let mut text = Vec::new();
    let mut offsets = Vec::new();
    let table_len = 2 + 2 * messages.len();
    for m in messages {
        offsets.push((table_len + text.len()) as u16);
        text.extend_from_slice(m.as_bytes());
        text.push(0);
    }
    xor(&mut text);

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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (version, out_dir, game_id) = match args.as_slice() {
        [_, v, dir] if v == "v2" || v == "v3" => (v.as_str(), Path::new(dir), "QV"),
        [_, v, dir, id] if v == "v3" => (v.as_str(), Path::new(dir), id.as_str()),
        _ => {
            eprintln!("usage: hello_agi v2 OUTPUT_DIR | hello_agi v3 OUTPUT_DIR [GAME_ID]");
            std::process::exit(2);
        }
    };
    fs::create_dir_all(out_dir).expect("create output directory");

    // Equivalent logic source:
    //     if (!isset(f200)) { set(f200); print("Hello, World!"); }
    //     return();
    let code = [
        0xFF, 0xFD, 0x07, 200, 0xFF, // if (!isset(200))
        0x04, 0x00, //                  skip 4 bytes when false
        0x0C, 200, //                   set(200)
        0x65, 0x01, //                  print(m1)
        0x00, //                        return
    ];
    let logic0 = logic(&code, &["Hello, World!"]);
    let picture0 = vec![0xFF]; // empty picture: end-of-picture command only

    // Each resource goes into VOL 0. In AGI v3 the stored size equals the
    // uncompressed size, which marks the resource as not compressed; the
    // picture flag is the top bit of the volume byte.
    let mut vol = Vec::new();
    let mut put = |data: &[u8], is_pic: bool| -> u32 {
        let offset = vol.len() as u32;
        vol.extend_from_slice(&[0x12, 0x34]);
        let len = (data.len() as u16).to_le_bytes();
        if version == "v2" {
            vol.push(0);
            vol.extend_from_slice(&len);
        } else {
            vol.push(if is_pic { 0x80 } else { 0 });
            vol.extend_from_slice(&len);
            vol.extend_from_slice(&len);
        }
        vol.extend_from_slice(data);
        offset
    };
    let logdir = dir_entry(0, put(&logic0, false)).to_vec();
    let picdir = dir_entry(0, put(&picture0, true)).to_vec();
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
