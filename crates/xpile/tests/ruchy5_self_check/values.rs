//! The numbers of the self-check: literals in the programs and arguments of
//! the calls, drawn from the borders and from the whole range.

pub struct Rng(pub u64);

impl Rng {
    /// SplitMix64.
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    pub fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ty {
    Int,
    Float,
    Bool,
}

impl Ty {
    pub fn python(self) -> &'static str {
        ["int", "float", "bool"][self as usize]
    }

    pub fn ruchy(self) -> &'static str {
        ["Int", "f64", "Bool"][self as usize]
    }
}

#[derive(Clone, Copy, Debug)]
pub enum V {
    I(i64),
    F(f64),
    B(bool),
}

impl V {
    /// The value as CPython reads it, or as Ruchy 5 reads it.
    pub fn text(self, ruchy: bool) -> String {
        let text = match self {
            V::I(v) => v.to_string(),
            V::F(v) if v.is_finite() => format!("{v:?}"),
            V::F(v) if !ruchy && v.is_nan() => return "float('nan')".into(),
            // A literal too large for a float: the one way to write infinity.
            V::F(v) if !ruchy => format!("{}1e999", if v < 0.0 { "-" } else { "" }),
            V::F(v) if v.is_nan() => return "(0.0 / 0.0)".into(),
            V::F(v) => return format!("({:?} / 0.0)", 1f64.copysign(v)),
            V::B(v) if ruchy => v.to_string(),
            V::B(v) => ["False", "True"][usize::from(v)].into(),
        };
        match text.starts_with('-') {
            true => format!("({text})"),
            false => text,
        }
    }
}

/// Small values and the borders of 32 bits, 53 bits and `i64`.
#[rustfmt::skip]
const INTS: [i64; 20] = [
    0, 1, -1, 2, 3, 7, -13, 1000, 2147483647, 2147483648, -2147483649, 4294967295,
    4294967297, 9007199254740991, 9007199254740992, 9007199254740993,
    -9007199254740993, i64::MAX - 1, i64::MAX, i64::MIN,
];
/// Exact halves, 17 digits, the 53-bit border, the largest and the smallest.
#[rustfmt::skip]
const FLOATS: [f64; 18] = [
    0.0, -0.0, 1.0, -1.0, 0.5, 2.5, -3.5, 0.1, 0.30000000000000004, 1e16,
    9007199254740991.0, -9007199254740994.0, 1e300, f64::MAX, f64::MIN, 5e-324,
    2.2250738585072014e-308, f64::INFINITY,
];
/// Every float parameter gets the same one of these in one of the first calls.
#[rustfmt::skip]
const SPECIAL: [f64; 8] =
    [0.0, -0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 5e-324, f64::MAX, 1.5];
const SMALL: [i64; 8] = [0, 1, -1, 7, -13, 1000, 2, -2];

/// A value of `ty`: a border value, or any bit pattern, or a small fraction.
pub fn value(r: &mut Rng, ty: Ty) -> V {
    match (ty, r.below(3)) {
        (Ty::Int, 0) => V::I(r.pick(&INTS)),
        (Ty::Int, 1) => V::I(r.next() as i64 >> r.below(64)),
        (Ty::Int, _) => V::I(r.below(41) as i64 - 20),
        (Ty::Float, 0) => V::F(r.pick(&FLOATS)),
        (Ty::Float, 1) => V::F(f64::from_bits(r.next())),
        (Ty::Float, _) => V::F((r.below(41) as f64 - 20.0) / r.pick(&[2.0, 4.0, 10.0])),
        (Ty::Bool, _) => V::B(r.below(2) == 0),
    }
}

/// 24 argument lists: 8 with equal special values in the parameters of one
/// type, 8 of border values and 8 drawn from the whole range.
pub fn argument_sets(r: &mut Rng, params: &[Ty]) -> Vec<Vec<V>> {
    let one = |r: &mut Rng, row: usize, ty: Ty| match (row / 8, ty) {
        (0, Ty::Int) => V::I(SMALL[row]),
        (0, Ty::Float) => V::F(SPECIAL[row]),
        (1, Ty::Int) => V::I(r.pick(&INTS)),
        (1, Ty::Float) => V::F(r.pick(&SPECIAL)),
        _ => value(r, ty),
    };
    (0..24)
        .map(|row| params.iter().map(|t| one(r, row, *t)).collect())
        .collect()
}
