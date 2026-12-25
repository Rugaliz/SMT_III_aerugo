//! The cipher of save files: Rijndael with 256-bit blocks and a 256-bit key, in CBC mode with PKCS#7 padding.

use std::sync::LazyLock;

pub const BLOCK: usize = 32;
/// Words of a key and of a block, and rounds.
const WORDS: usize = 8;
const ROUNDS: usize = 14;
/// How far each row of a block is rotated.
const SHIFTS: [usize; 4] = [0, 1, 3, 4];

struct Tables {
    sbox: [u8; 256],
    inverse: [u8; 256],
    /// Products by 9, 11, 13 and 14.
    products: [[u8; 256]; 4],
}

/// Multiply in the field of the polynomial x⁸+x⁴+x³+x+1.
fn multiply(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0;
    while b != 0 {
        if b & 1 != 0 {
            p ^= a;
        }
        a = (a << 1) ^ if a & 0x80 != 0 { 0x1B } else { 0 };
        b >>= 1;
    }
    p
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let mut t = Tables { sbox: [0; 256], inverse: [0; 256], products: [[0; 256]; 4] };
    // Walk the field by a generator (3) and its inverse (0xF6) together.
    let (mut x, mut inv) = (1u8, 1u8);
    loop {
        let s =
            inv ^ inv.rotate_left(1) ^ inv.rotate_left(2) ^ inv.rotate_left(3) ^ inv.rotate_left(4) ^ 0x63;
        t.sbox[x as usize] = s;
        x = multiply(x, 3);
        inv = multiply(inv, 0xF6);
        if x == 1 {
            break;
        }
    }
    t.sbox[0] = 0x63;
    for (i, &s) in t.sbox.iter().enumerate() {
        t.inverse[s as usize] = i as u8;
    }
    for (products, by) in t.products.iter_mut().zip([9, 11, 13, 14]) {
        for (i, p) in products.iter_mut().enumerate() {
            *p = multiply(i as u8, by);
        }
    }
    t
});

/// The key of every round.
fn expand(key: &[u8; BLOCK]) -> Vec<[u8; BLOCK]> {
    let t = &*TABLES;
    let mut w: Vec<[u8; 4]> = key.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    let mut round = 1u8;
    for i in WORDS..WORDS * (ROUNDS + 1) {
        let mut x = w[i - 1];
        if i % WORDS == 0 {
            x.rotate_left(1);
            x = x.map(|b| t.sbox[b as usize]);
            x[0] ^= round;
            round = multiply(round, 2);
        } else if i % WORDS == 4 {
            x = x.map(|b| t.sbox[b as usize]);
        }
        let old = w[i - WORDS];
        w.push(std::array::from_fn(|k| old[k] ^ x[k]));
    }
    w.chunks_exact(WORDS)
        .map(|r| {
            let mut k = [0; BLOCK];
            k.copy_from_slice(r.as_flattened());
            k
        })
        .collect()
}

fn add(block: &mut [u8; BLOCK], key: &[u8]) {
    for (b, k) in block.iter_mut().zip(key) {
        *b ^= k;
    }
}

fn decrypt_block(block: &[u8; BLOCK], keys: &[[u8; BLOCK]]) -> [u8; BLOCK] {
    let t = &*TABLES;
    let mut b = *block;
    add(&mut b, &keys[ROUNDS]);
    for round in (0..ROUNDS).rev() {
        let mut shifted = [0; BLOCK];
        for column in 0..WORDS {
            for (row, shift) in SHIFTS.into_iter().enumerate() {
                let to = (column + shift) % WORDS;
                shifted[to * 4 + row] = t.inverse[b[column * 4 + row] as usize];
            }
        }
        b = shifted;
        add(&mut b, &keys[round]);
        if round > 0 {
            for c in b.chunks_exact_mut(4) {
                let s: [usize; 4] = std::array::from_fn(|i| c[i] as usize);
                let [p9, p11, p13, p14] = &t.products;
                for (i, out) in c.iter_mut().enumerate() {
                    *out = p14[s[i]] ^ p11[s[(i + 1) % 4]] ^ p13[s[(i + 2) % 4]] ^ p9[s[(i + 3) % 4]];
                }
            }
        }
    }
    b
}

fn encrypt_block(block: &[u8; BLOCK], keys: &[[u8; BLOCK]]) -> [u8; BLOCK] {
    let t = &*TABLES;
    let mut b = *block;
    add(&mut b, &keys[0]);
    for (round, key) in keys.iter().enumerate().skip(1) {
        let mut shifted = [0; BLOCK];
        for column in 0..WORDS {
            for (row, shift) in SHIFTS.into_iter().enumerate() {
                let from = (column + shift) % WORDS;
                shifted[column * 4 + row] = t.sbox[b[from * 4 + row] as usize];
            }
        }
        b = shifted;
        if round < ROUNDS {
            for c in b.chunks_exact_mut(4) {
                let s = [c[0], c[1], c[2], c[3]];
                let all = s[0] ^ s[1] ^ s[2] ^ s[3];
                for (i, out) in c.iter_mut().enumerate() {
                    *out = s[i] ^ all ^ multiply(s[i] ^ s[(i + 1) % 4], 2);
                }
            }
        }
        add(&mut b, key);
    }
    b
}

/// Encrypt `data`.
pub fn encrypt(data: &[u8], key: &[u8; BLOCK], iv: &[u8; BLOCK]) -> Vec<u8> {
    let keys = expand(key);
    let pad = BLOCK - data.len() % BLOCK;
    let mut out = data.to_vec();
    out.resize(data.len() + pad, pad as u8);
    let mut last = *iv;
    for block in out.as_chunks_mut::<BLOCK>().0 {
        add(block, &last);
        *block = encrypt_block(block, &keys);
        last = *block;
    }
    out
}

/// Decrypt `data`; `None` if it is not whole blocks or its padding is wrong.
pub fn decrypt(data: &[u8], key: &[u8; BLOCK], iv: &[u8; BLOCK]) -> Option<Vec<u8>> {
    if data.is_empty() || !data.len().is_multiple_of(BLOCK) {
        return None;
    }
    let keys = expand(key);
    let mut out = Vec::with_capacity(data.len());
    let mut last: &[u8] = iv;
    for block in data.as_chunks::<BLOCK>().0 {
        let mut b = decrypt_block(block, &keys);
        add(&mut b, last);
        out.extend_from_slice(&b);
        last = block;
    }
    let pad = usize::from(*out.last()?);
    let ok = (1..=BLOCK).contains(&pad) && out[out.len() - pad..].iter().all(|&b| usize::from(b) == pad);
    ok.then(|| {
        out.truncate(out.len() - pad);
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitution_table() {
        // Known entries of the standard's table.
        assert_eq!(TABLES.sbox[0x00], 0x63);
        assert_eq!(TABLES.sbox[0x01], 0x7C);
        assert_eq!(TABLES.sbox[0x53], 0xED);
        assert_eq!(TABLES.sbox[0xFF], 0x16);
    }

    #[test]
    fn encrypted_data_comes_back() {
        let (key, iv) = ([7; BLOCK], [9; BLOCK]);
        for n in [0, 1, 31, 32, 100] {
            let data: Vec<u8> = (0..n).map(|i| (i * 3) as u8).collect();
            let hidden = encrypt(&data, &key, &iv);
            assert_eq!(hidden.len(), n / BLOCK * BLOCK + BLOCK);
            assert_eq!(decrypt(&hidden, &key, &iv), Some(data));
        }
    }

    #[test]
    fn rejects_broken_data() {
        let key = [1; BLOCK];
        assert_eq!(decrypt(&[], &key, &key), None);
        assert_eq!(decrypt(&[0; 31], &key, &key), None);
        assert_eq!(decrypt(&[0; 32], &key, &key), None);
    }
}
