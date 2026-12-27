// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! QR codes: a text as a square of dark and light, to be read by a phone. Bytes only, level M (a seventh of it may
//! be damaged), up to 213 bytes: enough for an address.

/// Error correction for versions 1 to 10: code words of each block for it, and the blocks as (how many, data words).
const BLOCKS: [(usize, &[(usize, usize)]); 10] = [
    (10, &[(1, 16)]), (16, &[(1, 28)]), (26, &[(1, 44)]), (18, &[(2, 32)]), (24, &[(2, 43)]), (16, &[(4, 27)]), (18, &[(4, 31)]), (22, &[(2, 38), (2, 39)]), (22, &[(3, 36), (2, 37)]), (26, &[(4, 43), (1, 44)]),
];
const MARKS: [&[usize]; 10] = [&[], &[6, 18], &[6, 22], &[6, 26], &[6, 30], &[6, 34], &[6, 22, 38], &[6, 24, 42], &[6, 26, 46], &[6, 28, 50]];

pub struct Code { pub size: usize, dark: Vec<bool>, /** Taken by the pattern, not by data. */ fixed: Vec<bool> }

impl Code {
    pub fn dark(&self, x: usize, y: usize) -> bool { self.dark[y * self.size + x] }
    fn put(&mut self, x: usize, y: usize, dark: bool) { let i = y * self.size + x; (self.dark[i], self.fixed[i]) = (dark, true); }

    fn pattern(version: usize) -> Code {
        let size = 17 + version * 4;
        let mut c = Code { size, dark: vec![false; size * size], fixed: vec![false; size * size] };
        for i in 0..size { c.put(6, i, i % 2 == 0); c.put(i, 6, i % 2 == 0); }
        // The three eyes with the light line around them.
        for (cx, cy) in [(3i32, 3i32), (size as i32 - 4, 3), (3, size as i32 - 4)] {
            for dy in -4..=4i32 { for dx in -4..=4i32 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 { continue; }
                let d = dx.abs().max(dy.abs());
                c.put(x as usize, y as usize, d != 2 && d != 4);
            } }
        }
        let m = MARKS[version - 1];
        for (i, &x) in m.iter().enumerate() { for (j, &y) in m.iter().enumerate() {
            let last = m.len() - 1;
            if (i, j) == (0, 0) || (i, j) == (0, last) || (i, j) == (last, 0) { continue; }
            for dy in 0..5usize { for dx in 0..5usize { c.put(x + dx - 2, y + dy - 2, dx.abs_diff(2).max(dy.abs_diff(2)) != 1); } }
        } }
        c.format(0);
        if version >= 7 {
            let mut rest = version as u32;
            for _ in 0..12 { rest = rest << 1 ^ (rest >> 11) * 0x1F25; }
            let bits = (version as u32) << 12 | rest;
            for i in 0..18 { let (a, b) = (size - 11 + i % 3, i / 3); let d = bits >> i & 1 != 0; c.put(a, b, d); c.put(b, a, d); }
        }
        c
    }

    /// Which mask was taken, twice, beside the eyes. Level M is 00.
    fn format(&mut self, mask: u32) {
        let mut rest = mask;
        for _ in 0..10 { rest = rest << 1 ^ (rest >> 9) * 0x537; }
        let bits = (mask << 10 | rest) ^ 0x5412;
        let (n, bit) = (self.size, |i: usize| bits >> i & 1 != 0);
        for i in 0..6 { self.put(8, i, bit(i)); }
        self.put(8, 7, bit(6)); self.put(8, 8, bit(7)); self.put(7, 8, bit(8));
        for i in 9..15 { self.put(14 - i, 8, bit(i)); }
        for i in 0..8 { self.put(n - 1 - i, 8, bit(i)); }
        for i in 8..15 { self.put(8, n - 15 + i, bit(i)); }
        self.put(8, n - 8, true);
    }

    /// The data goes up and down in columns of two, from the right.
    fn fill(&mut self, words: &[u8]) {
        let n = self.size;
        let mut i = 0;
        let mut right = n as i32 - 1;
        while right > 0 {
            if right == 6 { right = 5; }
            for v in 0..n { for j in 0..2 {
                let x = right as usize - j;
                let y = if (right + 1) & 2 == 0 { n - 1 - v } else { v };
                if !self.fixed[y * n + x] { if i < words.len() * 8 { self.dark[y * n + x] = words[i / 8] >> (7 - i % 8) & 1 != 0; } i += 1; }
            } }
            right -= 2;
        }
    }

    fn mask(&mut self, m: u32) {
        let n = self.size;
        for y in 0..n { for x in 0..n {
            let on = match m { 0 => (x + y) % 2 == 0, 1 => y % 2 == 0, 2 => x % 3 == 0, 3 => (x + y) % 3 == 0, 4 => (x / 3 + y / 2) % 2 == 0, 5 => x * y % 2 + x * y % 3 == 0, 6 => (x * y % 2 + x * y % 3) % 2 == 0, _ => ((x + y) % 2 + x * y % 3) % 2 == 0 };
            if on && !self.fixed[y * n + x] { self.dark[y * n + x] ^= true; }
        } }
    }

    /// How hard it is to read: long runs, full squares, what looks like an eye, too much of one colour.
    fn penalty(&self) -> u32 {
        let n = self.size;
        let mut sum = 0;
        for turned in [false, true] {
            let at = |line: usize, i: usize| if turned { self.dark(line, i) } else { self.dark(i, line) };
            for line in 0..n {
                let mut run = 1;
                for i in 1..=n { if i < n && at(line, i) == at(line, i - 1) { run += 1; } else { if run >= 5 { sum += run as u32 - 2; } run = 1; } }
                for i in 0..n.saturating_sub(10) {
                    let bits = (0..11).fold(0u32, |b, k| b << 1 | at(line, i + k) as u32);
                    if bits == 0b10111010000 || bits == 0b00001011101 { sum += 40; }
                }
            }
        }
        for y in 0..n - 1 { for x in 0..n - 1 { let d = self.dark(x, y); if d == self.dark(x + 1, y) && d == self.dark(x, y + 1) && d == self.dark(x + 1, y + 1) { sum += 3; } } }
        let dark = self.dark.iter().filter(|d| **d).count() as i32 * 20;
        let all = (n * n) as i32;
        sum + (((dark - all * 10).abs() + all - 1) / all - 1).max(0) as u32 * 10
    }
}

/// Multiplication in the field the code reckons in.
fn times(a: u8, b: u8) -> u8 {
    let mut z = 0u8;
    for i in (0..8).rev() { z = z << 1 ^ (z >> 7) * 0x1D; if b >> i & 1 != 0 { z ^= a; } }
    z
}
fn divisor(n: usize) -> Vec<u8> {
    let mut d = vec![0u8; n];
    d[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n { d[j] = times(d[j], root); if j + 1 < n { d[j] ^= d[j + 1]; } }
        root = times(root, 2);
    }
    d
}
fn rest(data: &[u8], by: &[u8]) -> Vec<u8> {
    let mut r = vec![0u8; by.len()];
    for b in data {
        let f = b ^ r.remove(0);
        r.push(0);
        for (x, d) in r.iter_mut().zip(by) { *x ^= times(*d, f); }
    }
    r
}

/// None when it is too long.
pub fn encode(text: &str) -> Option<Code> {
    let bytes = text.as_bytes();
    let room = |v: usize| BLOCKS[v - 1].1.iter().map(|b| b.0 * b.1).sum::<usize>();
    let version = (1..=10).find(|v| 4 + if *v < 10 { 8 } else { 16 } + bytes.len() * 8 <= room(*v) * 8)?;
    let mut bits: Vec<bool> = vec![];
    let mut put = |v: usize, n: usize| for i in (0..n).rev() { bits.push(v >> i & 1 != 0); };
    put(0b0100, 4);
    put(bytes.len(), if version < 10 { 8 } else { 16 });
    for b in bytes { put(*b as usize, 8); }
    let all = room(version) * 8;
    for _ in 0..4.min(all - bits.len()) { bits.push(false); }
    while bits.len() % 8 != 0 { bits.push(false); }
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |b, v| b << 1 | *v as u8)).collect();
    for p in [0xEC, 0x11].into_iter().cycle().take(room(version) - data.len()) { data.push(p); }

    let (each, groups) = BLOCKS[version - 1];
    let by = divisor(each);
    let mut blocks: Vec<(&[u8], Vec<u8>)> = vec![];
    let mut left = &data[..];
    for (n, size) in groups.iter() { for _ in 0..*n { let (a, b) = left.split_at(*size); blocks.push((a, rest(a, &by))); left = b; } }
    let longest = groups.iter().map(|g| g.1).max()?;
    let words: Vec<u8> = (0..longest).flat_map(|i| blocks.iter().filter_map(move |b| b.0.get(i).copied())).chain((0..each).flat_map(|i| blocks.iter().map(move |b| b.1[i]))).collect();

    (0..8u32).map(|m| { let mut c = Code::pattern(version); c.fill(&words); c.mask(m); c.format(m); (c.penalty(), c) }).min_by_key(|c| c.0).map(|c| c.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("qr_known.rs");

    /// Made by another program (python-qrcode): the same squares.
    #[test]
    fn the_same_as_others_make() {
        for (text, mask, wanted) in KNOWN {
            let c = encode(text).unwrap();
            // Both choose the best mask, but may weigh it differently: brought to the same one.
            let best = (0..8u32).find(|m| { let mut p = Code::pattern((c.size - 17) / 4); p.format(*m); (0..6).all(|i| p.dark(8, i) == c.dark(8, i)) && p.dark(8, 7) == c.dark(8, 7) && p.dark(7, 8) == c.dark(7, 8) && (0..6).all(|i| p.dark(i, 8) == c.dark(i, 8)) }).unwrap();
            let mut d = Code { size: c.size, dark: c.dark.clone(), fixed: Code::pattern((c.size - 17) / 4).fixed };
            d.mask(best); d.mask(*mask); d.format(*mask);
            let wrong: Vec<(usize, usize)> = wanted.split('\n').enumerate().flat_map(|(y, l)| l.chars().enumerate().map(move |(x, c)| (x, y, c == '1'))).filter(|p| d.dark(p.0, p.1) != p.2).map(|p| (p.0, p.1)).collect();
            assert!(wrong.is_empty(), "{text}, mask {best} to {mask}: {} wrong, the first {:?}", wrong.len(), &wrong[..wrong.len().min(12)]);
        }
    }

    #[test]
    fn grows_with_the_text_and_ends() {
        assert_eq!(encode("a").unwrap().size, 21);
        assert_eq!(encode(&"a".repeat(213)).unwrap().size, 57);
        assert!(encode(&"a".repeat(214)).is_none());
    }
}
