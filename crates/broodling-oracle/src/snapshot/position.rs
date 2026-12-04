//! SC:R stores a sprite's position obfuscated: each coordinate is a word that the game decodes
//! with a long arithmetic expression mixing in a per-process key (the process heap pointer, read
//! through the PEB at `fs:[0x30]` on x86 and `gs:[0x60]` on x64) and a few bytes of the
//! executable's data. The key changes every run, so the stored words differ between runs of the
//! same replay; the decoded coordinates do not.
//!
//! brooddump writes everything needed into the dump's metadata: for each axis the field
//! (`sprite_x_field` = `0x14+4` on x86, `0x20+8` on x64: offset and byte size) and the decoder as
//! scarf prints it (`sprite_x_decode`), `fs_30` or `fs_60` for the PEB pointer, and the bytes the
//! decoder reads as `sprite_position_key` ranges. Here the printed expression is parsed and
//! evaluated with the stored word as `Custom_0`. The game's decoder runs in the process's
//! registers, so every operation wraps at the word size (32 or 64 bits); only the low 16 bits are
//! the coordinate (the rest is left-over key material), read as `i16`.

use crate::dump::{Arch, Dump};
use crate::error::DumpError;

/// A binary operator of the printed expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
    Shl,
    Shr,
}

impl Op {
    /// Operators by their printed form, longest first so `<<` is not read as something shorter.
    const TOKENS: [(&'static str, Op); 8] = [
        ("<<", Op::Shl),
        (">>", Op::Shr),
        ("+", Op::Add),
        ("-", Op::Sub),
        ("*", Op::Mul),
        ("&", Op::And),
        ("|", Op::Or),
        ("^", Op::Xor),
    ];

    /// `a op b` in registers of `bits` bits, both operands already within them. A shift by the
    /// register width or more gives 0.
    fn apply(self, a: u64, b: u64, bits: u32) -> u64 {
        let mask = u64::MAX >> (64 - bits);
        let shift = u32::try_from(b).ok().filter(|&s| s < bits);
        let v = match self {
            Op::Add => a.wrapping_add(b),
            Op::Sub => a.wrapping_sub(b),
            Op::Mul => a.wrapping_mul(b),
            Op::And => a & b,
            Op::Or => a | b,
            Op::Xor => a ^ b,
            Op::Shl => shift.map_or(0, |s| a << s),
            Op::Shr => shift.map_or(0, |s| a >> s),
        };
        v & mask
    }
}

/// A parsed decoder expression.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Expr {
    Const(u64),
    /// `Custom_0`: the stored word.
    Stored,
    /// `Mem8/16/32/64[addr]`.
    Mem {
        bytes: u8,
        addr: Box<Expr>,
    },
    Bin(Op, Box<Expr>, Box<Expr>),
}

fn parse_err(text: &str, at: usize, what: &str) -> DumpError {
    let rest: String = text.get(at..).unwrap_or("").chars().take(24).collect();
    DumpError::SpritePosition(format!("{what} at byte {at} (`{rest}`)"))
}

/// Recursive-descent parser over the expression with spaces removed. scarf parenthesizes every
/// binary operation except the outermost one inside `Mem[...]`, so a chain is read left to right
/// without precedence.
struct Parser<'t> {
    text: &'t str,
    at: usize,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        self.text.get(self.at..).unwrap_or("")
    }

    fn eat(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn expect(&mut self, token: &str) -> Result<(), DumpError> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(parse_err(
                self.text,
                self.at,
                &format!("expected `{token}`"),
            ))
        }
    }

    fn op(&mut self) -> Option<Op> {
        Op::TOKENS
            .iter()
            .find(|(t, _)| self.rest().starts_with(t))
            .map(|&(t, op)| {
                self.at += t.len();
                op
            })
    }

    /// `term (op term)*`, left-associative.
    fn chain(&mut self) -> Result<Expr, DumpError> {
        let mut left = self.term()?;
        while let Some(op) = self.op() {
            let right = self.term()?;
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn term(&mut self) -> Result<Expr, DumpError> {
        if self.eat("(") {
            let inner = self.chain()?;
            self.expect(")")?;
            return Ok(inner);
        }
        if self.eat("Custom_0") {
            return Ok(Expr::Stored);
        }
        for (token, bytes) in [("Mem8[", 1), ("Mem16[", 2), ("Mem32[", 4), ("Mem64[", 8)] {
            if self.eat(token) {
                let addr = self.chain()?;
                self.expect("]")?;
                return Ok(Expr::Mem {
                    bytes,
                    addr: Box::new(addr),
                });
            }
        }
        let digits = self
            .rest()
            .bytes()
            .take_while(u8::is_ascii_hexdigit)
            .count();
        let value = self
            .text
            .get(self.at..self.at + digits)
            .filter(|d| !d.is_empty())
            .and_then(|d| u64::from_str_radix(d, 16).ok())
            .ok_or_else(|| parse_err(self.text, self.at, "expected a term"))?;
        self.at += digits;
        Ok(Expr::Const(value))
    }
}

fn parse(text: &str) -> Result<Expr, DumpError> {
    let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let mut p = Parser {
        text: &squeezed,
        at: 0,
    };
    let expr = p.chain()?;
    if p.at != squeezed.len() {
        return Err(parse_err(&squeezed, p.at, "trailing text"));
    }
    Ok(expr)
}

/// How one coordinate is stored and decoded.
#[derive(Clone, Debug)]
struct Axis {
    offset: u32,
    bytes: u32,
    expr: Expr,
}

impl Axis {
    fn from_meta(dump: &Dump, axis: &str) -> Result<Self, DumpError> {
        let missing = |key: String| DumpError::SpritePosition(format!("no `{key}` metadata"));
        let field_key = format!("sprite_{axis}_field");
        let field = dump
            .meta_value(&field_key)
            .ok_or_else(|| missing(field_key.clone()))?;
        let bad_field = || DumpError::SpritePosition(format!("bad {field_key} {field:?}"));
        let (offset, bytes) = field.trim().split_once('+').ok_or_else(bad_field)?;
        let offset =
            u32::from_str_radix(offset.trim_start_matches("0x"), 16).map_err(|_| bad_field())?;
        let bytes: u32 = bytes.parse().map_err(|_| bad_field())?;
        if ![1, 2, 4, 8].contains(&bytes) {
            return Err(bad_field());
        }
        let decode_key = format!("sprite_{axis}_decode");
        let text = dump
            .meta_value(&decode_key)
            .ok_or_else(|| missing(decode_key))?;
        Ok(Self {
            offset,
            bytes,
            expr: parse(text)?,
        })
    }
}

/// Decodes sprite positions with the decoder a dump describes.
#[derive(Clone, Debug)]
pub struct PositionDecoder {
    x: Axis,
    y: Axis,
    /// The register width the decoder runs in.
    bits: u32,
}

impl PositionDecoder {
    /// Read the decoder from the dump's metadata.
    pub fn from_dump(dump: &Dump) -> Result<Self, DumpError> {
        Ok(Self {
            x: Axis::from_meta(dump, "x")?,
            y: Axis::from_meta(dump, "y")?,
            bits: match dump.arch() {
                Arch::X86 => 32,
                Arch::X64 => 64,
            },
        })
    }

    /// The stored `(x, y)` words of a sprite record.
    pub fn stored(&self, sprite: &[u8]) -> Result<(u64, u64), DumpError> {
        Ok((stored(sprite, &self.x)?, stored(sprite, &self.y)?))
    }

    /// The decoded `(x, y)` of a sprite record.
    pub fn decode(&self, dump: &Dump, sprite: &[u8]) -> Result<(i16, i16), DumpError> {
        let (sx, sy) = self.stored(sprite)?;
        let coord = |expr: &Expr, word| eval(expr, dump, word, self.bits).map(|v| v as u16 as i16);
        Ok((coord(&self.x.expr, sx)?, coord(&self.y.expr, sy)?))
    }
}

fn stored(sprite: &[u8], axis: &Axis) -> Result<u64, DumpError> {
    let at = axis.offset as usize;
    let bytes = sprite
        .get(at..at + axis.bytes as usize)
        .ok_or_else(|| DumpError::SpritePosition("field lies past the sprite record".into()))?;
    Ok(bytes
        .iter()
        .rev()
        .fold(0u64, |acc, &b| (acc << 8) | u64::from(b)))
}

/// Read `bytes` at `addr`: the `fs_<addr>` metadata value if the dump has one (the decoder reads
/// `fs:[0x30]` or `gs:[0x60]`, which scarf prints as `Mem32[30]` or `Mem64[60]`), otherwise the
/// dumped memory.
fn read_mem(dump: &Dump, addr: u64, bytes: u8) -> Result<u64, DumpError> {
    if let Some(v) = dump.meta_value(&format!("fs_{addr:x}")) {
        let v = u64::from_str_radix(v.trim().trim_start_matches("0x"), 16)
            .map_err(|_| DumpError::SpritePosition(format!("bad fs_{addr:x} value {v:?}")))?;
        let mask = u64::MAX >> (64 - 8 * u32::from(bytes));
        return Ok(v & mask);
    }
    match bytes {
        1 => dump.u8_abs(addr).map(u64::from),
        2 => dump.u16_abs(addr).map(u64::from),
        4 => dump.u32_abs(addr).map(u64::from),
        _ => dump
            .read_abs(addr, 8)
            .map(|b| u64::from_le_bytes(b.try_into().expect("eight bytes were read"))),
    }
}

fn eval(expr: &Expr, dump: &Dump, word: u64, bits: u32) -> Result<u64, DumpError> {
    let mask = u64::MAX >> (64 - bits);
    Ok(match expr {
        Expr::Const(v) => *v & mask,
        Expr::Stored => word & mask,
        Expr::Mem { bytes, addr } => read_mem(dump, eval(addr, dump, word, bits)?, *bytes)? & mask,
        Expr::Bin(op, a, b) => {
            op.apply(eval(a, dump, word, bits)?, eval(b, dump, word, bits)?, bits)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::csv_and_bin;

    #[test]
    fn parses_scarf_printing() {
        let e = parse("((Custom_0 ^ (Mem32[Mem32[30] + 18] >> 3)) - f948)").unwrap();
        let mem = Expr::Mem {
            bytes: 4,
            addr: Box::new(Expr::Bin(
                Op::Add,
                Box::new(Expr::Mem {
                    bytes: 4,
                    addr: Box::new(Expr::Const(0x30)),
                }),
                Box::new(Expr::Const(0x18)),
            )),
        };
        let want = Expr::Bin(
            Op::Sub,
            Box::new(Expr::Bin(
                Op::Xor,
                Box::new(Expr::Stored),
                Box::new(Expr::Bin(Op::Shr, Box::new(mem), Box::new(Expr::Const(3)))),
            )),
            Box::new(Expr::Const(0xf948)),
        );
        assert_eq!(e, want);
        assert!(parse("(Custom_0 ^").is_err());
        assert!(parse("Custom_0 )").is_err());
        assert!(parse("Register(eax)").is_err());
    }

    #[test]
    fn decodes_through_fs_and_dumped_key_bytes() {
        // x = stored ^ Mem32[Mem32[fs:30] + 18]; y = (stored - Mem8[0x900]) << 1, both 32-bit.
        let meta = [
            ("exe_base", "fc0000"),
            ("arch", "32"),
            ("sim_frame", "0"),
            ("boundary", "init"),
            ("step_index", "0"),
            ("build", "13515"),
            ("fs_30", "800"),
            ("sprite_x_field", "0x4+4"),
            ("sprite_x_decode", "(Custom_0 ^ Mem32[Mem32[30] + 18])"),
            ("sprite_y_field", "0x8+4"),
            ("sprite_y_decode", "((Custom_0 - Mem8[900]) << 1)"),
        ];
        let ranges = vec![
            (
                "sprite_position_key",
                0x818,
                0xabcd_0000u32.to_le_bytes().to_vec(),
            ),
            ("sprite_position_key", 0x900, vec![3]),
        ];
        let (csv, bin) = csv_and_bin(&meta, &ranges);
        let dump = Dump::parse(&csv, bin).unwrap();
        let dec = PositionDecoder::from_dump(&dump).unwrap();
        let mut sprite = [0u8; 12];
        sprite[4..8].copy_from_slice(&(0xabcd_0000u32 ^ 1234).to_le_bytes());
        sprite[8..12].copy_from_slice(&(0x1_0000u32 + 1003).to_le_bytes());
        assert_eq!(
            dec.stored(&sprite).unwrap(),
            (0xabcd_0000 ^ 1234, 0x1_0000 + 1003)
        );
        // y: (0x10000 + 1003 - 3) << 1 = 0x20000 + 2000; the high bits are dropped.
        assert_eq!(dec.decode(&dump, &sprite).unwrap(), (1234, 2000));
    }

    #[test]
    fn a_64_bit_decoder_reads_mem64_and_wraps_at_64_bits() {
        // x = (stored ^ Mem64[Mem64[gs:60] + 110]) >> 0x20: the key's address is 40 bits wide,
        // and the shift keeps the high half; y = stored - 1 in 64 bits (wrapping below zero).
        let meta = [
            ("exe_base", "7ff6b9ba0000"),
            ("arch", "64"),
            ("sim_frame", "0"),
            ("boundary", "init"),
            ("step_index", "0"),
            ("build", "13515"),
            ("fs_60", "6782bce000"),
            ("sprite_x_field", "0x20+8"),
            (
                "sprite_x_decode",
                "((Custom_0 ^ Mem64[Mem64[60] + 110]) >> 20)",
            ),
            ("sprite_y_field", "0x28+8"),
            ("sprite_y_decode", "(Custom_0 - 1)"),
        ];
        let key = 0x1234_5678_9abc_def0u64;
        let ranges = vec![(
            "sprite_position_key",
            0x67_82bc_e110u64,
            key.to_le_bytes().to_vec(),
        )];
        let (csv, bin) = csv_and_bin(&meta, &ranges);
        let dump = Dump::parse(&csv, bin).unwrap();
        let dec = PositionDecoder::from_dump(&dump).unwrap();
        let mut sprite = [0u8; 0x30];
        sprite[0x20..0x28].copy_from_slice(&(key ^ (777u64 << 32)).to_le_bytes());
        sprite[0x28..0x30].copy_from_slice(&0u64.to_le_bytes());
        assert_eq!(dec.stored(&sprite).unwrap(), (key ^ (777 << 32), 0));
        // y: 0 - 1 is all ones; its low 16 bits read as -1.
        assert_eq!(dec.decode(&dump, &sprite).unwrap(), (777, -1));
    }
}
