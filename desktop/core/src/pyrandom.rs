//! Python の `random.Random(seed)`（メルセンヌ・ツイスタ MT19937）の再現。
//!
//! 行分割の下調べ（`rowplan`）は、値の種類が多い列を `Random(20260808)` の標本抽出で数える。
//! Rust も同じ乱数の並びを出せれば、標本も Python と同じになる（`randrange` の使い方まで合わせる）。
//! 再現するのは、整数の種（32 ビットに収まるもの）と `randrange(n)`（n が 2 の 32 乗より小さいとき）だけ。それ以外は呼ぶ側が Python へ回す。

const N: usize = 624;
const M: usize = 397;

pub struct Random {
    mt: [u32; N],
    index: usize,
}

impl Random {
    /// `random.Random(seed)`（seed は 0 以上 2^32 未満の整数）。CPython は整数の種を `init_by_array([seed])` で混ぜる。
    pub fn new(seed: u32) -> Self {
        let mut r = Random { mt: [0; N], index: N };
        r.init_genrand(19_650_218);
        let key = [seed];
        let (mut i, mut j) = (1usize, 0usize);
        for _ in 0..N.max(key.len()) {
            let prev = r.mt[i - 1];
            r.mt[i] = (r.mt[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_664_525)).wrapping_add(key[j]).wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= N {
                r.mt[0] = r.mt[N - 1];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
        }
        for _ in 0..N - 1 {
            let prev = r.mt[i - 1];
            r.mt[i] = (r.mt[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_566_083_941)).wrapping_sub(i as u32);
            i += 1;
            if i >= N {
                r.mt[0] = r.mt[N - 1];
                i = 1;
            }
        }
        r.mt[0] = 0x8000_0000;
        r.index = N;
        r
    }

    fn init_genrand(&mut self, s: u32) {
        self.mt[0] = s;
        for i in 1..N {
            let prev = self.mt[i - 1];
            self.mt[i] = 1_812_433_253u32.wrapping_mul(prev ^ (prev >> 30)).wrapping_add(i as u32);
        }
        self.index = N;
    }

    fn twist(&mut self) {
        let mix = |u: u32, v: u32| (u & 0x8000_0000) | (v & 0x7fff_ffff);
        let mag = |y: u32| if y & 1 == 0 { 0 } else { 0x9908_b0df };
        for k in 0..N {
            let y = mix(self.mt[k], self.mt[(k + 1) % N]);
            self.mt[k] = self.mt[(k + M) % N] ^ (y >> 1) ^ mag(y);
        }
        self.index = 0;
    }

    /// 次の 32 ビット（`genrand_uint32`）。
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= N {
            self.twist();
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// `randrange(n)`（`_randbelow_with_getrandbits`）。n が 0、または 2 の 32 乗以上のときは None（`getrandbits` が 2 語以上になる。再現しない）。
    pub fn randrange(&mut self, n: u64) -> Option<u64> {
        if n == 0 || n >= 1 << 32 {
            return None;
        }
        let k = 64 - n.leading_zeros(); // n.bit_length()
        loop {
            let r = u64::from(self.next_u32() >> (32 - k));
            if r < n {
                return Some(r);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Python 3: `r = random.Random(20260808); [r.getrandbits(32) for _ in range(5)]`
    #[test]
    fn the_stream_matches_python() {
        let mut r = Random::new(20_260_808);
        let got: Vec<u32> = (0..5).map(|_| r.next_u32()).collect();
        assert_eq!(got, [2_750_719_949, 2_316_572_890, 145_126_398, 3_424_993_148, 1_478_025_148]);
        let mut z = Random::new(0);
        assert_eq!((z.next_u32(), z.next_u32(), z.next_u32()), (3_626_764_237, 1_654_615_998, 3_255_389_356));
    }

    /// Python 3: `r = random.Random(20260808); [r.randrange(n) for n in (1,2,3,10,4001,5000,100000,1000000,2**31)]`
    #[test]
    fn randrange_matches_python_including_the_rejections() {
        let mut r = Random::new(20_260_808);
        let got: Vec<u64> = [1u64, 2, 3, 10, 4001, 5000, 100_000, 1_000_000, 1 << 31].iter().map(|n| r.randrange(*n).unwrap()).collect();
        assert_eq!(got, [0, 1, 2, 9, 552, 222, 31839, 772_738, 2_135_043_483]);
    }

    #[test]
    fn what_is_not_reproduced_is_refused() {
        let mut r = Random::new(1);
        assert_eq!(r.randrange(0), None);
        assert_eq!(r.randrange(1 << 32), None);
    }
}
