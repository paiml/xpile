//! Functions that give Ruchy 5 the meaning that Python has. They evaluate each
//! operand once. A program gets only the ones that it calls.

const HELPERS: &[(&str, &str)] = &[
    // `/` of Ruchy 5 rounds toward zero, `//` of Python down.
    (
        "py_floor_div",
        "\
def py_floor_div (a b : Int) : Int :=
  let q : Int := a / b
  if a % b != 0 && (a < 0) != (b < 0) then q - 1 else q
",
    ),
    // The sign of the divisor. The least Int `% -1` is a fault in Ruchy 5 and 0 in Python.
    (
        "py_mod",
        "\
def py_mod (a b : Int) : Int :=
  if b == (-1) then
    0
  else
    let r : Int := a % b
    if r != 0 && (r < 0) != (b < 0) then r + b else r
",
    ),
    // Python raises for a float divided by zero, where Ruchy 5 gives an infinity or NaN.
    (
        "py_div",
        "\
def py_div (a b : f64) : f64 := if b == 0.0 then int_to_f64 (1 / 0) else a / b
",
    ),
    // These two are `float_floor_div` and `float_rem` of CPython's floatobject.c.
    (
        "py_floor_div_f64",
        "\
def py_floor_div_f64 (a b : f64) : f64 :=
  let z : f64 := py_div a b
  let m : f64 := a % b
  let d : f64 := (a - m) / b
  let d : f64 := if m != 0.0 && (m < 0.0) != (b < 0.0) then d - 1.0 else d
  let f : f64 := floor_f64 d
  if d == 0.0 then
    copysign_f64 0.0 z
  else if d - f > 0.5 then
    f + 1.0
  else
    f
",
    ),
    (
        "py_mod_f64",
        "\
def py_mod_f64 (a b : f64) : f64 :=
  let m : f64 := if b == 0.0 then int_to_f64 (1 / 0) else a % b
  if m == 0.0 then
    copysign_f64 0.0 b
  else if (m < 0.0) != (b < 0.0) then
    m + b
  else
    m
",
    ),
    // Of two equal values, or beside a NaN, Python keeps the first one.
    (
        "py_min",
        "def py_min (a b : Int) : Int := if b < a then b else a\n",
    ),
    (
        "py_max",
        "def py_max (a b : Int) : Int := if b > a then b else a\n",
    ),
    (
        "py_min_f64",
        "def py_min_f64 (a b : f64) : f64 := if b < a then b else a\n",
    ),
    (
        "py_max_f64",
        "def py_max_f64 (a b : f64) : f64 := if b > a then b else a\n",
    ),
    (
        "py_abs",
        "def py_abs (a : Int) : Int := if a < 0 then -a else a\n",
    ),
];

pub fn is_helper(name: &str) -> bool {
    HELPERS.iter().any(|(n, _)| *n == name)
}

/// The helpers that `text` calls, with those that they call. No other function or
/// variable can have such a name, so a word of the text is enough to know.
pub fn called(text: &str) -> String {
    let mut out = String::new();
    // Each one stands after those it calls.
    for (name, helper) in HELPERS.iter().rev() {
        let part = |c: char| !c.is_alphanumeric() && c != '_';
        if text.split(part).chain(out.split(part)).any(|w| w == *name) {
            out.insert_str(0, helper);
        }
    }
    out
}
