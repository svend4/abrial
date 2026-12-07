//! Zero-dependency FIPS 180-4 SHA-512 and RFC 8032 PureEdDSA (Ed25519) implementation.
//!
//! Works identically on native targets and `wasm32-unknown-unknown` with zero external crates.
//! Verified against NIST FIPS 180-4 SHA-512 vectors and RFC 8032 §7.1 Ed25519 Test Vectors 1–3.

use crate::sha256::sha256_bytes;
use std::sync::OnceLock;

// =============================================================================
// 1. FIPS 180-4 SHA-512
// =============================================================================

const H0_512: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];

const K512: [u64; 80] = [
    0x428a2f98d728ae22,
    0x7137449123ef65cd,
    0xb5c0fbcfec4d3b2f,
    0xe9b5dba58189dbbc,
    0x3956c25bf348b538,
    0x59f111f1b605d019,
    0x923f82a4af194f9b,
    0xab1c5ed5da6d8118,
    0xd807aa98a3030242,
    0x12835b0145706fbe,
    0x243185be4ee4b28c,
    0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f,
    0x80deb1fe3b1696b1,
    0x9bdc06a725c71235,
    0xc19bf174cf692694,
    0xe49b69c19ef14ad2,
    0xefbe4786384f25e3,
    0x0fc19dc68b8cd5b5,
    0x240ca1cc77ac9c65,
    0x2de92c6f592b0275,
    0x4a7484aa6ea6e483,
    0x5cb0a9dcbd41fbd4,
    0x76f988da831153b5,
    0x983e5152ee66dfab,
    0xa831c66d2db43210,
    0xb00327c898fb213f,
    0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2,
    0xd5a79147930aa725,
    0x06ca6351e003826f,
    0x142929670a0e6e70,
    0x27b70a8546d22ffc,
    0x2e1b21385c26c926,
    0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df,
    0x650a73548baf63de,
    0x766a0abb3c77b2a8,
    0x81c2c92e47edaee6,
    0x92722c851482353b,
    0xa2bfe8a14cf10364,
    0xa81a664bbc423001,
    0xc24b8b70d0f89791,
    0xc76c51a30654be30,
    0xd192e819d6ef5218,
    0xd69906245565a910,
    0xf40e35855771202a,
    0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8,
    0x1e376c085141ab53,
    0x2748774cdf8eeb99,
    0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63,
    0x4ed8aa4ae3418acb,
    0x5b9cca4f7763e373,
    0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc,
    0x78a5636f43172f60,
    0x84c87814a1f0ab72,
    0x8cc702081a6439ec,
    0x90befffa23631e28,
    0xa4506cebde82bde9,
    0xbef9a3f7b2c67915,
    0xc67178f2e372532b,
    0xca273eceea26619c,
    0xd186b8c721c0c207,
    0xeada7dd6cde0eb1e,
    0xf57d4f7fee6ed178,
    0x06f067aa72176fba,
    0x0a637dc5a2c898a6,
    0x113f9804bef90dae,
    0x1b710b35131c471b,
    0x28db77f523047d84,
    0x32caab7b40c72493,
    0x3c9ebe0a15c9bebc,
    0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6,
    0x597f299cfc657e2a,
    0x5fcb6fab3ad6faec,
    0x6c44198c4a475817,
];

/// Computes the raw 64-byte SHA-512 digest of `data` according to FIPS 180-4.
pub fn sha512_bytes(data: &[u8]) -> [u8; 64] {
    sha512_chunks(&[data])
}

/// Computes SHA-512 over a sequence of byte slices without intermediate concatenation copies.
pub fn sha512_chunks(parts: &[&[u8]]) -> [u8; 64] {
    let total_len: usize = parts.iter().map(|p| p.len()).sum();
    let bit_len: u128 = (total_len as u128).wrapping_mul(8);

    // Pad message: 0x80 byte, zeros until length ≡ 112 (mod 128), then 128-bit big-endian bit length.
    let rem = (total_len + 1) % 128;
    let pad_zeros = if rem <= 112 {
        112 - rem
    } else {
        128 - rem + 112
    };
    let mut padded = Vec::with_capacity(total_len + 1 + pad_zeros + 16);
    for p in parts {
        padded.extend_from_slice(p);
    }
    padded.push(0x80);
    padded.resize(padded.len() + pad_zeros, 0);
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut state = H0_512;
    for chunk in padded.chunks_exact(128) {
        let mut w = [0u64; 80];
        for i in 0..16 {
            let off = i * 8;
            w[i] = u64::from_be_bytes([
                chunk[off],
                chunk[off + 1],
                chunk[off + 2],
                chunk[off + 3],
                chunk[off + 4],
                chunk[off + 5],
                chunk[off + 6],
                chunk[off + 7],
            ]);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K512[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    let mut out = [0u8; 64];
    for (i, word) in state.iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Computes the lowercase 128-character hexadecimal SHA-512 digest of `data`.
pub fn sha512_hex(data: &[u8]) -> String {
    bytes_to_hex(&sha512_bytes(data))
}

// =============================================================================
// 2. Hex Helpers
// =============================================================================

/// Encodes arbitrary bytes as lowercase hexadecimal.
pub fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decodes a 64-character hexadecimal string into 32 bytes.
pub fn hex_to_bytes_32(hex: &str) -> Result<[u8; 32], String> {
    let s = hex.trim();
    if s.len() != 64 {
        return Err(format!("expected 64 hex chars (32 bytes), got {}", s.len()));
    }
    let raw = s.as_bytes();
    let mut out = [0u8; 32];
    for i in 0..32 {
        let hi = hex_nibble(raw[i * 2]).ok_or_else(|| format!("invalid hex at byte {i}"))?;
        let lo = hex_nibble(raw[i * 2 + 1]).ok_or_else(|| format!("invalid hex at byte {i}"))?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

/// Decodes a 128-character hexadecimal string into 64 bytes.
pub fn hex_to_bytes_64(hex: &str) -> Result<[u8; 64], String> {
    let s = hex.trim();
    if s.len() != 128 {
        return Err(format!(
            "expected 128 hex chars (64 bytes), got {}",
            s.len()
        ));
    }
    let raw = s.as_bytes();
    let mut out = [0u8; 64];
    for i in 0..64 {
        let hi = hex_nibble(raw[i * 2]).ok_or_else(|| format!("invalid hex at byte {i}"))?;
        let lo = hex_nibble(raw[i * 2 + 1]).ok_or_else(|| format!("invalid hex at byte {i}"))?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

// =============================================================================
// 3. Prime Field GF(2^255 - 19) using 5 × 51-bit Limbs
// =============================================================================

const MASK51: u64 = (1u64 << 51) - 1;
const TWO_P_LIMB0: u64 = (1u64 << 52) - 38;
const TWO_P_LIMB_OTHER: u64 = (1u64 << 52) - 2;

/// Element of $\mathbb{F}_p$ where $p = 2^{255} - 19$, kept reduced so every limb `< 2^51`.
#[derive(Debug, Clone, Copy)]
struct Fe([u64; 5]);

impl Fe {
    const ZERO: Fe = Fe([0, 0, 0, 0, 0]);
    const ONE: Fe = Fe([1, 0, 0, 0, 0]);

    const fn from_u64(v: u64) -> Self {
        let l0 = v & MASK51;
        let l1 = v >> 51;
        Fe([l0, l1, 0, 0, 0])
    }

    fn carry_reduce(mut l: [u128; 5]) -> Self {
        for _ in 0..2 {
            let c0 = l[0] >> 51;
            l[0] &= MASK51 as u128;
            l[1] += c0;
            let c1 = l[1] >> 51;
            l[1] &= MASK51 as u128;
            l[2] += c1;
            let c2 = l[2] >> 51;
            l[2] &= MASK51 as u128;
            l[3] += c2;
            let c3 = l[3] >> 51;
            l[3] &= MASK51 as u128;
            l[4] += c3;
            let c4 = l[4] >> 51;
            l[4] &= MASK51 as u128;
            l[0] += c4 * 19;
        }
        Fe([
            l[0] as u64,
            l[1] as u64,
            l[2] as u64,
            l[3] as u64,
            l[4] as u64,
        ])
    }

    fn add(self, rhs: Self) -> Self {
        Self::carry_reduce([
            (self.0[0] + rhs.0[0]) as u128,
            (self.0[1] + rhs.0[1]) as u128,
            (self.0[2] + rhs.0[2]) as u128,
            (self.0[3] + rhs.0[3]) as u128,
            (self.0[4] + rhs.0[4]) as u128,
        ])
    }

    fn sub(self, rhs: Self) -> Self {
        Self::carry_reduce([
            (self.0[0] + TWO_P_LIMB0 - rhs.0[0]) as u128,
            (self.0[1] + TWO_P_LIMB_OTHER - rhs.0[1]) as u128,
            (self.0[2] + TWO_P_LIMB_OTHER - rhs.0[2]) as u128,
            (self.0[3] + TWO_P_LIMB_OTHER - rhs.0[3]) as u128,
            (self.0[4] + TWO_P_LIMB_OTHER - rhs.0[4]) as u128,
        ])
    }

    fn neg(self) -> Self {
        Self::ZERO.sub(self)
    }

    fn mul(self, rhs: Self) -> Self {
        let a0 = self.0[0] as u128;
        let a1 = self.0[1] as u128;
        let a2 = self.0[2] as u128;
        let a3 = self.0[3] as u128;
        let a4 = self.0[4] as u128;

        let b0 = rhs.0[0] as u128;
        let b1 = rhs.0[1] as u128;
        let b2 = rhs.0[2] as u128;
        let b3 = rhs.0[3] as u128;
        let b4 = rhs.0[4] as u128;

        let c0 = a0 * b0 + 19 * (a1 * b4 + a2 * b3 + a3 * b2 + a4 * b1);
        let c1 = a0 * b1 + a1 * b0 + 19 * (a2 * b4 + a3 * b3 + a4 * b2);
        let c2 = a0 * b2 + a1 * b1 + a2 * b0 + 19 * (a3 * b4 + a4 * b3);
        let c3 = a0 * b3 + a1 * b2 + a2 * b1 + a3 * b0 + 19 * (a4 * b4);
        let c4 = a0 * b4 + a1 * b3 + a2 * b2 + a3 * b1 + a4 * b0;

        Self::carry_reduce([c0, c1, c2, c3, c4])
    }

    fn square(self) -> Self {
        self.mul(self)
    }

    /// Raises `self` to a 256-bit little-endian exponent using square-and-multiply.
    fn pow_le(self, exp: &[u8; 32]) -> Self {
        let mut acc = Fe::ONE;
        let mut base = self;
        for &byte in exp {
            for bit in 0..8 {
                if ((byte >> bit) & 1) == 1 {
                    acc = acc.mul(base);
                }
                base = base.square();
            }
        }
        acc
    }

    /// Multiplicative inverse $z^{p-2} = z^{2^{255}-21} \pmod p$.
    fn invert(self) -> Self {
        // p - 2 = 2^255 - 21 = 0x7fff...ffeb
        let mut exp = [0xffu8; 32];
        exp[0] = 0xeb;
        exp[31] = 0x7f;
        self.pow_le(&exp)
    }

    /// Computes $z^{(p-5)/8} = z^{2^{252}-3} \pmod p$.
    fn pow_p_minus_5_div_8(self) -> Self {
        // 2^252 - 3 = 0x0fff...fffd
        let mut exp = [0xffu8; 32];
        exp[0] = 0xfd;
        exp[31] = 0x0f;
        self.pow_le(&exp)
    }

    /// Canonical 32-byte little-endian encoding in $[0, p - 1]$.
    fn to_bytes(self) -> [u8; 32] {
        let mut t = self.0;
        // One more normalization pass to ensure all limbs < 2^51.
        let norm = Self::carry_reduce([
            t[0] as u128,
            t[1] as u128,
            t[2] as u128,
            t[3] as u128,
            t[4] as u128,
        ]);
        t = norm.0;

        // Constant-time test q = 1 iff t >= p = 2^255 - 19.
        let mut q = (t[0] + 19) >> 51;
        q = (t[1] + q) >> 51;
        q = (t[2] + q) >> 51;
        q = (t[3] + q) >> 51;
        q = (t[4] + q) >> 51;

        t[0] += 19 * q;
        let c0 = t[0] >> 51;
        t[0] &= MASK51;
        t[1] += c0;
        let c1 = t[1] >> 51;
        t[1] &= MASK51;
        t[2] += c1;
        let c2 = t[2] >> 51;
        t[2] &= MASK51;
        t[3] += c2;
        let c3 = t[3] >> 51;
        t[3] &= MASK51;
        t[4] += c3;
        t[4] &= MASK51;

        // Pack 5 × 51-bit limbs into 32 little-endian bytes.
        let mut out = [0u8; 32];
        let mut bit_pos = 0usize;
        for &limb in &t {
            for b in 0..51 {
                if ((limb >> b) & 1) == 1 {
                    out[bit_pos / 8] |= 1u8 << (bit_pos % 8);
                }
                bit_pos += 1;
            }
        }
        out
    }

    /// Decodes a canonical 255-bit integer ($< 2^{255}-19$) from 32 little-endian bytes (bit 255 cleared).
    fn from_bytes_canonical(raw: &[u8; 32]) -> Option<Self> {
        let mut b = *raw;
        b[31] &= 0x7f;
        // Reject non-canonical values >= p = [0xed, 0xff, ..., 0xff, 0x7f].
        if b[31] == 0x7f && b[1..31].iter().all(|&x| x == 0xff) && b[0] >= 0xed {
            return None;
        }
        let mut limbs = [0u64; 5];
        for bit_pos in 0..255 {
            let bit = ((b[bit_pos / 8] >> (bit_pos % 8)) & 1) as u64;
            limbs[bit_pos / 51] |= bit << (bit_pos % 51);
        }
        Some(Fe(limbs))
    }

    fn eq_canonical(self, rhs: Self) -> bool {
        self.to_bytes() == rhs.to_bytes()
    }

    fn is_zero(self) -> bool {
        self.to_bytes() == [0u8; 32]
    }
}

// =============================================================================
// 4. Twisted Edwards Curve25519 (-x^2 + y^2 = 1 + d*x^2*y^2)
// =============================================================================

struct CurveConstants {
    d: Fe,
    two_d: Fe,
    sqrt_m1: Fe,
    basepoint: ExtPoint,
}

fn curve_constants() -> &'static CurveConstants {
    static CONSTS: OnceLock<CurveConstants> = OnceLock::new();
    CONSTS.get_or_init(|| {
        // d = -121665 / 121666 mod p
        let d = Fe::from_u64(121665)
            .neg()
            .mul(Fe::from_u64(121666).invert());
        let two_d = d.add(d);

        // sqrt(-1) = 2^((p - 1) / 4) mod p
        // (p - 1) / 4 = 2^253 - 5 = 0x1fff...fffb
        let mut exp_i = [0xffu8; 32];
        exp_i[0] = 0xfb;
        exp_i[31] = 0x1f;
        let sqrt_m1 = Fe::from_u64(2).pow_le(&exp_i);

        // Basepoint B: y = 4 / 5 mod p, x = positive (even) root of (y^2 - 1) / (d*y^2 + 1)
        let by = Fe::from_u64(4).mul(Fe::from_u64(5).invert());
        let by2 = by.square();
        let u = by2.sub(Fe::ONE);
        let v = d.mul(by2).add(Fe::ONE);
        let v3 = v.square().mul(v);
        let v7 = v3.square().mul(v);
        let mut bx = u.mul(v3).mul(u.mul(v7).pow_p_minus_5_div_8());
        if !v.mul(bx.square()).eq_canonical(u) {
            bx = bx.mul(sqrt_m1);
        }
        if (bx.to_bytes()[0] & 1) == 1 {
            bx = bx.neg();
        }
        let basepoint = ExtPoint {
            x: bx,
            y: by,
            z: Fe::ONE,
            t: bx.mul(by),
        };

        CurveConstants {
            d,
            two_d,
            sqrt_m1,
            basepoint,
        }
    })
}

/// Extended twisted Edwards point $(X, Y, Z, T)$ with $x = X/Z, y = Y/Z, xy = T/Z$.
#[derive(Debug, Clone, Copy)]
struct ExtPoint {
    x: Fe,
    y: Fe,
    z: Fe,
    t: Fe,
}

impl ExtPoint {
    const IDENTITY: ExtPoint = ExtPoint {
        x: Fe::ZERO,
        y: Fe::ONE,
        z: Fe::ONE,
        t: Fe::ZERO,
    };

    fn basepoint() -> Self {
        curve_constants().basepoint
    }

    /// Complete unified point addition on Ed25519 (RFC 8032 §5.1.4).
    fn add(self, rhs: Self) -> Self {
        let two_d = curve_constants().two_d;
        let a = self.y.sub(self.x).mul(rhs.y.sub(rhs.x));
        let b = self.y.add(self.x).mul(rhs.y.add(rhs.x));
        let c = self.t.mul(two_d).mul(rhs.t);
        let d = self.z.add(self.z).mul(rhs.z);
        let e = b.sub(a);
        let f = d.sub(c);
        let g = d.add(c);
        let h = b.add(a);
        ExtPoint {
            x: e.mul(f),
            y: g.mul(h),
            z: f.mul(g),
            t: e.mul(h),
        }
    }

    fn double(self) -> Self {
        self.add(self)
    }

    /// Constant-time-shaped conditional selection (`flag` is 0 or 1).
    fn select(a: Self, b: Self, flag: u64) -> Self {
        let mask = 0u64.wrapping_sub(flag & 1);
        let sel_fe = |u: Fe, v: Fe| -> Fe {
            Fe([
                (u.0[0] & !mask) | (v.0[0] & mask),
                (u.0[1] & !mask) | (v.0[1] & mask),
                (u.0[2] & !mask) | (v.0[2] & mask),
                (u.0[3] & !mask) | (v.0[3] & mask),
                (u.0[4] & !mask) | (v.0[4] & mask),
            ])
        };
        ExtPoint {
            x: sel_fe(a.x, b.x),
            y: sel_fe(a.y, b.y),
            z: sel_fe(a.z, b.z),
            t: sel_fe(a.t, b.t),
        }
    }

    /// Scalar multiplication `[s] * self` for a 256-bit little-endian scalar `s`.
    fn scalar_mul(self, scalar: &[u8; 32]) -> Self {
        let mut r0 = Self::IDENTITY;
        let mut r1 = self;
        for byte_idx in (0..32).rev() {
            let byte = scalar[byte_idx];
            for bit_idx in (0..8).rev() {
                let bit = ((byte >> bit_idx) & 1) as u64;
                // Montgomery-ladder style constant-time step using complete addition.
                let sum = r0.add(r1);
                let d0 = r0.double();
                let d1 = r1.double();
                r0 = Self::select(d0, sum, bit);
                r1 = Self::select(sum, d1, bit);
            }
        }
        r0
    }

    /// Compresses this point to canonical 32-byte RFC 8032 format.
    fn encode(self) -> [u8; 32] {
        let z_inv = self.z.invert();
        let x = self.x.mul(z_inv);
        let y = self.y.mul(z_inv);
        let mut out = y.to_bytes();
        let x_parity = x.to_bytes()[0] & 1;
        out[31] |= x_parity << 7;
        out
    }

    /// Decompresses a 32-byte RFC 8032 point with strict canonical checks (§5.1.3).
    fn decode(bytes: &[u8; 32]) -> Result<Self, String> {
        let consts = curve_constants();
        let x_sign = (bytes[31] >> 7) & 1;
        let y = Fe::from_bytes_canonical(bytes)
            .ok_or_else(|| "non-canonical Ed25519 y-coordinate (>= p)".to_string())?;
        let y2 = y.square();
        let u = y2.sub(Fe::ONE);
        let v = consts.d.mul(y2).add(Fe::ONE);
        let v3 = v.square().mul(v);
        let v7 = v3.square().mul(v);
        let mut x = u.mul(v3).mul(u.mul(v7).pow_p_minus_5_div_8());

        let vx2 = v.mul(x.square());
        if vx2.eq_canonical(u) {
            // valid root
        } else if vx2.eq_canonical(u.neg()) {
            x = x.mul(consts.sqrt_m1);
        } else {
            return Err("point is not on the Ed25519 curve".to_string());
        }

        if x.is_zero() && x_sign == 1 {
            return Err("non-canonical Ed25519 zero x-coordinate with sign bit 1".to_string());
        }
        if (x.to_bytes()[0] & 1) != x_sign {
            x = x.neg();
        }
        Ok(ExtPoint {
            x,
            y,
            z: Fe::ONE,
            t: x.mul(y),
        })
    }

    fn eq_point(self, rhs: Self) -> bool {
        // X1 * Z2 == X2 * Z1 and Y1 * Z2 == Y2 * Z1
        self.x.mul(rhs.z).eq_canonical(rhs.x.mul(self.z))
            && self.y.mul(rhs.z).eq_canonical(rhs.y.mul(self.z))
    }
}

// =============================================================================
// 5. Group-Order Scalar Arithmetic mod L = 2^252 + 27742317777372353535851937790883648493
// =============================================================================

/// Little-endian 64-bit limbs of the Ed25519 basepoint order $\ell$.
const L_LIMBS: [u64; 4] = [
    0x5812631a5cf5d3ed,
    0x14def9dea2f79cd6,
    0x0000000000000000,
    0x1000000000000000,
];

fn u256_from_le(bytes: &[u8; 32]) -> [u64; 4] {
    [
        u64::from_le_bytes(bytes[0..8].try_into().unwrap()),
        u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
        u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
        u64::from_le_bytes(bytes[24..32].try_into().unwrap()),
    ]
}

fn u256_to_le(limbs: [u64; 4]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0..8].copy_from_slice(&limbs[0].to_le_bytes());
    out[8..16].copy_from_slice(&limbs[1].to_le_bytes());
    out[16..24].copy_from_slice(&limbs[2].to_le_bytes());
    out[24..32].copy_from_slice(&limbs[3].to_le_bytes());
    out
}

fn u256_gte(a: [u64; 4], b: [u64; 4]) -> bool {
    for i in (0..4).rev() {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
    }
    true
}

fn u256_sub(a: [u64; 4], b: [u64; 4]) -> [u64; 4] {
    let mut out = [0u64; 4];
    let mut borrow = 0u64;
    for i in 0..4 {
        let (d1, b1) = a[i].overflowing_sub(b[i]);
        let (d2, b2) = d1.overflowing_sub(borrow);
        out[i] = d2;
        borrow = (b1 as u64) + (b2 as u64);
    }
    out
}

/// Exact reduction of an arbitrary-length little-endian unsigned integer modulo $\ell$.
fn reduce_mod_l(bytes_le: &[u8]) -> [u8; 32] {
    let mut r = [0u64; 4];
    for &byte in bytes_le.iter().rev() {
        for bit_idx in (0..8).rev() {
            let bit = ((byte >> bit_idx) & 1) as u64;
            // Shift left by 1 bit and insert incoming bit.
            // Because r < L < 2^253, 2*r + 1 < 2^254 never overflows 256 bits.
            let c0 = r[0] >> 63;
            let c1 = r[1] >> 63;
            let c2 = r[2] >> 63;
            r[0] = (r[0] << 1) | bit;
            r[1] = (r[1] << 1) | c0;
            r[2] = (r[2] << 1) | c1;
            r[3] = (r[3] << 1) | c2;
            if u256_gte(r, L_LIMBS) {
                r = u256_sub(r, L_LIMBS);
            }
        }
    }
    u256_to_le(r)
}

/// Computes `(a * b + c) mod L` for 32-byte little-endian scalars `a, b, c`.
fn scalar_mul_add_mod_l(a: &[u8; 32], b: &[u8; 32], c: &[u8; 32]) -> [u8; 32] {
    let al = u256_from_le(a);
    let bl = u256_from_le(b);
    let cl = u256_from_le(c);

    // Full 512-bit product + 256-bit addend into 9 × 64-bit limbs.
    let mut prod = [0u64; 9];
    for i in 0..4 {
        let mut carry = 0u128;
        for j in 0..4 {
            let v = (al[i] as u128) * (bl[j] as u128) + (prod[i + j] as u128) + carry;
            prod[i + j] = v as u64;
            carry = v >> 64;
        }
        prod[i + 4] = carry as u64;
    }

    let mut carry = 0u128;
    for i in 0..4 {
        let v = (prod[i] as u128) + (cl[i] as u128) + carry;
        prod[i] = v as u64;
        carry = v >> 64;
    }
    for slot in prod.iter_mut().skip(4) {
        if carry == 0 {
            break;
        }
        let v = (*slot as u128) + carry;
        *slot = v as u64;
        carry = v >> 64;
    }

    let mut wide = [0u8; 72];
    for (i, limb) in prod.iter().enumerate() {
        wide[i * 8..i * 8 + 8].copy_from_slice(&limb.to_le_bytes());
    }
    reduce_mod_l(&wide)
}

fn scalar_is_canonical(s: &[u8; 32]) -> bool {
    !u256_gte(u256_from_le(s), L_LIMBS)
}

// =============================================================================
// 6. Public Ed25519 Keypair, Sign & Verify API (RFC 8032 §5.1)
// =============================================================================

/// RFC 8032 Ed25519 keypair (32-byte private seed + derived 32-byte public key).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed25519Keypair {
    seed: [u8; 32],
    public_key: [u8; 32],
}

impl Ed25519Keypair {
    /// Derives an Ed25519 keypair deterministically from a 32-byte private seed (RFC 8032 §5.1.5).
    pub fn from_seed(seed: [u8; 32]) -> Self {
        let h = sha512_bytes(&seed);
        let mut a = [0u8; 32];
        a.copy_from_slice(&h[0..32]);
        a[0] &= 248;
        a[31] &= 63;
        a[31] |= 64;
        let pub_point = ExtPoint::basepoint().scalar_mul(&a);
        Self {
            seed,
            public_key: pub_point.encode(),
        }
    }

    /// Derives an Ed25519 keypair deterministically from a 64-char hex seed.
    pub fn from_seed_hex(seed_hex: &str) -> Result<Self, String> {
        let seed = hex_to_bytes_32(seed_hex)?;
        Ok(Self::from_seed(seed))
    }

    /// Derives a reproducible Ed25519 keypair from `(actor_id, secret)` via SHA-256.
    pub fn from_passphrase(actor_id: &str, secret: &str) -> Self {
        let material = format!("abrial-ed25519-seed-v1|{}|{}", actor_id.trim(), secret);
        let seed = sha256_bytes(material.as_bytes());
        Self::from_seed(seed)
    }

    /// Generates a fresh Ed25519 keypair using zero-dependency entropy.
    ///
    /// On Unix-like OSes reads 32 bytes from `/dev/urandom`; on Windows / WASM mixes OS time,
    /// `RandomState` per-process SipHash keys, and an atomic counter through SHA-512.
    /// For high-security production keys, callers may import a 32-byte OS-CSPRNG seed via `from_seed`.
    pub fn generate() -> Self {
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        use std::sync::atomic::{AtomicU64, Ordering};

        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);

        let mut entropy = Vec::with_capacity(96);

        #[cfg(unix)]
        {
            use std::io::Read;
            if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
                let mut buf = [0u8; 32];
                if f.read_exact(&mut buf).is_ok() {
                    entropy.extend_from_slice(&buf);
                }
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Ok(dur) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                entropy.extend_from_slice(&dur.as_nanos().to_le_bytes());
            }
            entropy.extend_from_slice(&(std::process::id()).to_le_bytes());
        }

        entropy.extend_from_slice(&seq.to_le_bytes());
        for round in 0..4u64 {
            let mut h = RandomState::new().build_hasher();
            h.write_u64(seq.wrapping_add(round));
            entropy.extend_from_slice(&h.finish().to_le_bytes());
        }

        let digest = sha512_bytes(&entropy);
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&digest[0..32]);
        Self::from_seed(seed)
    }

    pub fn seed_bytes(&self) -> &[u8; 32] {
        &self.seed
    }

    pub fn seed_hex(&self) -> String {
        bytes_to_hex(&self.seed)
    }

    pub fn public_key_bytes(&self) -> &[u8; 32] {
        &self.public_key
    }

    pub fn public_key_hex(&self) -> String {
        bytes_to_hex(&self.public_key)
    }

    /// Computes a deterministic 64-byte RFC 8032 §5.1.6 Ed25519 signature over `message`.
    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        let h = sha512_bytes(&self.seed);
        let mut a = [0u8; 32];
        a.copy_from_slice(&h[0..32]);
        a[0] &= 248;
        a[31] &= 63;
        a[31] |= 64;
        let prefix = &h[32..64];

        // r = SHA-512(prefix || message) mod L
        let r_hash = sha512_chunks(&[prefix, message]);
        let r = reduce_mod_l(&r_hash);

        // R = [r] * B
        let r_encoded = ExtPoint::basepoint().scalar_mul(&r).encode();

        // k = SHA-512(R || A || message) mod L
        let k_hash = sha512_chunks(&[&r_encoded, &self.public_key, message]);
        let k = reduce_mod_l(&k_hash);

        // S = (r + k * a) mod L
        let s = scalar_mul_add_mod_l(&k, &a, &r);

        let mut sig = [0u8; 64];
        sig[0..32].copy_from_slice(&r_encoded);
        sig[32..64].copy_from_slice(&s);
        sig
    }

    /// Signs `message` and returns a 128-character lowercase hex Ed25519 signature.
    pub fn sign_hex(&self, message: &[u8]) -> String {
        bytes_to_hex(&self.sign(message))
    }
}

/// Validates a 32-byte compressed Ed25519 public key (must decode to a canonical point on curve).
pub fn validate_public_key_bytes(public_key: &[u8; 32]) -> Result<(), String> {
    ExtPoint::decode(public_key).map(|_| ())
}

/// Validates a 64-char hex Ed25519 public key.
pub fn validate_public_key_hex(public_key_hex: &str) -> Result<[u8; 32], String> {
    let pk = hex_to_bytes_32(public_key_hex)?;
    validate_public_key_bytes(&pk)?;
    Ok(pk)
}

/// Verifies an RFC 8032 §5.1.7 Ed25519 signature with strict canonical checks on `A`, `R`, and `S < L`.
pub fn verify_signature(
    public_key: &[u8; 32],
    message: &[u8],
    signature: &[u8; 64],
) -> Result<(), String> {
    let a_point =
        ExtPoint::decode(public_key).map_err(|e| format!("invalid Ed25519 public key: {e}"))?;

    let mut r_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&signature[0..32]);
    let r_point = ExtPoint::decode(&r_bytes)
        .map_err(|e| format!("invalid Ed25519 signature R component: {e}"))?;

    let mut s_bytes = [0u8; 32];
    s_bytes.copy_from_slice(&signature[32..64]);
    if !scalar_is_canonical(&s_bytes) {
        return Err("non-canonical Ed25519 signature S scalar (>= L)".to_string());
    }

    // k = SHA-512(R || A || message) mod L
    let k_hash = sha512_chunks(&[&r_bytes, public_key, message]);
    let k = reduce_mod_l(&k_hash);

    // Check [S]B == R + [k]A
    let lhs = ExtPoint::basepoint().scalar_mul(&s_bytes);
    let rhs = r_point.add(a_point.scalar_mul(&k));
    if lhs.eq_point(rhs) {
        Ok(())
    } else {
        Err("Ed25519 signature verification failed".to_string())
    }
}

/// Verifies a hex-encoded Ed25519 signature against a hex-encoded public key and raw `message`.
pub fn verify_signature_hex(
    public_key_hex: &str,
    message: &[u8],
    signature_hex: &str,
) -> Result<(), String> {
    let pk = hex_to_bytes_32(public_key_hex)?;
    let sig = hex_to_bytes_64(signature_hex)?;
    verify_signature(&pk, message, &sig)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha512_nist_vectors() {
        assert_eq!(
            sha512_hex(b""),
            "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
        );
        assert_eq!(
            sha512_hex(b"abc"),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
        assert_eq!(
            sha512_hex(b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"),
            "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909"
        );
    }

    #[test]
    fn ed25519_basepoint_order_is_l() {
        let l_bytes = u256_to_le(L_LIMBS);
        let prod = ExtPoint::basepoint().scalar_mul(&l_bytes);
        assert!(prod.eq_point(ExtPoint::IDENTITY));
    }

    #[test]
    fn rfc8032_section_7_1_test_vector_1_empty() {
        let kp = Ed25519Keypair::from_seed_hex(
            "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
        )
        .unwrap();
        assert_eq!(
            kp.public_key_hex(),
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
        );
        let sig_hex = kp.sign_hex(b"");
        assert_eq!(
            sig_hex,
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        );
        assert!(verify_signature_hex(&kp.public_key_hex(), b"", &sig_hex).is_ok());
    }

    #[test]
    fn rfc8032_section_7_1_test_vector_2_one_byte() {
        let kp = Ed25519Keypair::from_seed_hex(
            "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb",
        )
        .unwrap();
        assert_eq!(
            kp.public_key_hex(),
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c"
        );
        let msg = [0x72u8];
        let sig_hex = kp.sign_hex(&msg);
        assert_eq!(
            sig_hex,
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"
        );
        assert!(verify_signature_hex(&kp.public_key_hex(), &msg, &sig_hex).is_ok());
    }

    #[test]
    fn rfc8032_section_7_1_test_vector_3_two_bytes() {
        let kp = Ed25519Keypair::from_seed_hex(
            "c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7",
        )
        .unwrap();
        assert_eq!(
            kp.public_key_hex(),
            "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025"
        );
        let msg = [0xafu8, 0x82u8];
        let sig_hex = kp.sign_hex(&msg);
        assert_eq!(
            sig_hex,
            "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a"
        );
        assert!(verify_signature_hex(&kp.public_key_hex(), &msg, &sig_hex).is_ok());
    }
}
