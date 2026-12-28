# Python to Ruchy 5, form by form

This table says what `--target ruchy5` writes for each Python form today, or that
it refuses the form and why. `crates/xpile/tests/ruchy5_table.rs` reads this page
and runs every row, so a row cannot be wrong for long.

- Each row is the body of one function `f`, with the signature of the first column.
- The Ruchy column is the whole body that is written, or `refused:` and words from
  the message. A line break in a cell is a line break in the program.
- "stops" means that the program ends with an error and gives no number.

## Known differences

CPython, xpile's Rust, and Ruchy 5 interpreted or compiled give one answer, equal
by bits. `crates/xpile/tests/ruchy5_parity/` runs all four on edge values and on
random ones, and any difference that is not on this list turns it red:

- An int step whose value is outside 64 bits: CPython goes on, the other three stop.
  Only xpile's Rust goes on too for `(a * b) % m`: it multiplies in 128 bits and has CPython's value.

## Written

| Signature | Python | Ruchy 5 | Notes |
|---|---|---|---|
| `(a: int, b: int) -> int` | `return a + b - a * b` | `a + b - a * b` | **Overflow:** a result outside 64 bits stops the program. CPython goes on. |
| `(a: int) -> int` | `return -a` | `-a` | `-(-2**63)` stops too. |
| `(x: float, y: float) -> float` | `return x + y - x * y` | `x + y - x * y` | IEEE 754 in both. A result that is too large is an infinity in both. |
| `(a: int, b: int) -> bool` | `return a <= b` | `a <= b` | Also `<`, `>`, `>=`, `==`, `!=`. Both sides have one type. |
| `(x: float) -> bool` | `return x == x` | `x == x` | **NaN:** `false` for NaN, as in CPython. Every order with a NaN is `false`. |
| `(p: bool, q: bool) -> bool` | `return p and not q or p` | `p && !q \|\| p` | The right side runs only when it is needed, in both. |
| `(p: bool, q: bool) -> bool` | `return p < q` | `(if p then 1 else 0) < (if q then 1 else 0)` | Ruchy orders numbers only; Python has `False < True`. |
| `(a: int) -> bool` | `return bool(a)` | `a != 0` | |
| `(x: float) -> bool` | `return bool(x)` | `x != 0.0` | True for NaN, as in CPython. |
| `(a: int) -> int` | `return round(a)` | `a` | Of an `int` only. |
| `() -> float` | `return 3` | `3.0` | CPython returns the int `3`. |
| `(a: int, b: int) -> int` | `c = a`<br>`c = c + b`<br>`return c` | `let mut c : Int := a`<br>`c := c + b`<br>`c` | `mut` only when the name is assigned again. |
| `(a: int) -> int` | `c: int = 1`<br>`return c + a` | `let c : Int := 1`<br>`c + a` | |
| `(a: int) -> int` | `a += 1`<br>`return a` | `let mut a : Int := a`<br>`a := a + 1`<br>`a` | A parameter of Ruchy cannot change; a variable of its name can. |
| `(a: int) -> int` | `c = d = a`<br>`return c + d` | `let __chain : Int := a`<br>`let c : Int := __chain`<br>`let d : Int := __chain`<br>`c + d` | The value is computed once. |
| `(a: int, b: int) -> int` | `a, b = b, a`<br>`return a - b` | `let mut a : Int := a`<br>`let mut b : Int := b`<br>`let __unpack0 : Int := b`<br>`let __unpack1 : Int := a`<br>`a := __unpack0`<br>`b := __unpack1`<br>`a - b` | All values first, then the names. |
| `(a: int) -> int` | `pass`<br>`return a` | `a` | |
| `(a: int, b: int) -> int` | `if a > b:`<br>`    a = b`<br>`return a` | `let mut a : Int := a`<br>`if a > b then`<br>`  a := b`<br>`a` | A test that is a number is compared with 0. |
| `(a: int, b: int) -> int` | `if a > b:`<br>`    return 1`<br>`elif a == b:`<br>`    b += 1`<br>`return b` | `let mut b : Int := b`<br>`if a > b then`<br>`  1`<br>`else`<br>`  if a == b then`<br>`    b := b + 1`<br>`  b` | **Early `return`:** Ruchy has none. The rest of the function becomes the `else` block. |
| `(a: int, b: int) -> int` | `return a if a < b else b` | `if a < b then a else b` | Both values have one type. Only one is computed. |
| `(a: int, b: int) -> int` | `while a < b:`<br>`    a += 1`<br>`return a` | `let mut a : Int := a`<br>`while a < b do`<br>`  a := a + 1`<br>`a` | |
| `(n: int) -> int` | `s = 0`<br>`for i in range(n):`<br>`    s += i`<br>`return s` | `let mut s : Int := 0`<br>`for i in 0..n do`<br>`  s := s + i`<br>`s` | The bounds are read once, in both. |
| `(n: int) -> int` | `i = 7`<br>`for i in range(n):`<br>`    pass`<br>`return i` | `let mut i : Int := 7`<br>`for __for0 in 0..n do`<br>`  i := __for0`<br>`i` | **The variable after the loop:** Python keeps it, so it is assigned in each pass. The same when the body changes it. |
| `(n: int) -> int` | `s = 0`<br>`for i in range(n, 0, -1):`<br>`    s = i - s`<br>`return s` | `let mut s : Int := 0`<br>`let mut __for0 : Int := n`<br>`let __for1 : Int := 0`<br>`while __for0 > __for1 do`<br>`  let i : Int := __for0`<br>`  s := i - s`<br>`  __for0 := __for0 - 1`<br>`s` | Ruchy counts up only. |
| `(xs: list[int]) -> int` | `return xs[0]` | `xs[0]` | `xs : Vec Int ?`. Both stop outside of the list. |
| `(xs: list[int]) -> int` | `return xs[-1]` | `xs[xs.len - 1]` | **Negative index:** a literal only. It stops for an empty list. |
| `(xs: list[int]) -> int` | `s = 0`<br>`for i in range(len(xs)):`<br>`    s += xs[i]`<br>`return s` | `let mut s : Int := 0`<br>`for i in 0..xs.len do`<br>`  s := s + xs[i]`<br>`s` | `i` is a `Nat`, so it is an index and can be compared with a length. |
| `(xs: list[int]) -> int` | `s = 0`<br>`for x in xs:`<br>`    s += x`<br>`return s` | `let mut s : Int := 0`<br>`for __for0 in 0..xs.len do`<br>`  let x : Int := xs[__for0]`<br>`  s := s + x`<br>`s` | |
| `(a: int, b: int) -> int` | `return a // b` | `py_floor_div a b` | Python rounds down, Ruchy toward zero. A small function before the program corrects the result; so for each `py_` name below. **Division by zero** stops in both. |
| `(a: int, b: int) -> int` | `return a % b` | `py_mod a b` | Python gives the sign of `b`, Ruchy that of `a`. |
| `(x: float, y: float) -> float` | `return x / y` | `py_div x y` | **Division by zero** raises in Python and gives an infinity or NaN in Ruchy, so the divisor is tested first. |
| `(x: float, y: float) -> float` | `return x // y + x % y` | `py_floor_div_f64 x y + py_mod_f64 x y` | The steps of CPython's `float_floor_div` and `float_rem`. |
| `(x: float, y: float) -> float` | `return min(x, y)` | `py_min_f64 x y` | `if y < x then y else x`, not `min_f64`: beside a **NaN**, or for `0.0` and `-0.0`, Python keeps the first value. `max` is alike, and three values are two calls. |
| `(a: int) -> int` | `return abs(a)` | `py_abs a` | Of a float it is `abs_f64`. |
| `(a: int, x: float) -> float` | `return a * x` | `int_to_f64 a * x` | Both round to the nearest float. |
| `(a: int) -> int` | `total = a`<br>`return total` | `let total_ : Int := a`<br>`total_` | A word of Ruchy 5 gets a `_`. No two names become one: `total_` is written `total__`. |
| `(N: int) -> int` | `return N` | `v_N` | A name of Ruchy starts with a small letter or `_`. |

## Refused now, planned

The notes say which Ruchy form is planned. A row moves to the first table in the
change that writes the form.

| Signature | Python | Ruchy 5 | Notes |
|---|---|---|---|
| `(a: int, b: int) -> float` | `return a / b` | refused: `/` of two ints | Python rounds once. Two conversions to `f64` round twice when an int is above 2^53. |

## Refused, and stays so for now

| Signature | Python | Ruchy 5 | Notes |
|---|---|---|---|
| `(a: int, b: int) -> int` | `if a > 0:`<br>`    if b > 0:`<br>`        return 1`<br>`    a = 3`<br>`return a` | refused: code after an `if` with a `return` in an inner `if` | The rest of the function would be written twice. |
| `(a: int, b: int) -> int` | `if a > 0:`<br>`    c = 1`<br>`return c` | refused: `c` is first bound inside an `if` | Python may stop here with no value for `c`. |
| `(n: int) -> int` | `s = 0`<br>`for i in range(0, n, 5):`<br>`    s += i`<br>`return s` | refused: a `range` with the step 5 | The counter could pass 2^63 where Python just ends the loop. |
| `(n: int) -> int` | `for i in range(n):`<br>`    return i`<br>`return 0` | refused: `Return` | **`return` in a loop:** as for `break`. |
| `(n: int) -> int` | `s = 0`<br>`for i in range(n):`<br>`    s = i`<br>`return i` | refused: `i`, which may have no value here | Python stops here when the loop runs no pass. |
| `(a: int) -> int` | `while a < 9:`<br>`    continue`<br>`return a` | refused: `Continue` | |
| `(a: int) -> int` | `while a < 9:`<br>`    break`<br>`return a` | refused: `Break` | **`break`:** Ruchy has none, and a flag in each test would hide the loop from its prover. |
| `(xs: list[int], a: int) -> int` | `xs.append(a)`<br>`return a` | refused: `Expr` | **A growing list:** a Ruchy vector keeps its length, and Python shows the change to the caller. |
| `(xs: list[int]) -> int` | `return len(xs)` | refused: a length as a number | Ruchy has no conversion from `Nat` to `Int`. |
| `(xs: list[int]) -> int` | `s = 0`<br>`for i in range(len(xs) - 1):`<br>`    s += xs[i]`<br>`return s` | refused: `Sub` on Nat and Int | For an empty list Python counts to -1, which is no `Nat`. |
| `(xs: list[int], a: int) -> int` | `return xs[a + 1]` | refused: a calculated index | **A calculated index:** Ruchy has no conversion from `Int` to `Nat`. |
| `(xs: list[float]) -> float` | `return sum(xs)` | refused: this call of `sum` | Python's `sum` of floats compensates its rounding (since 3.12); Ruchy's `sum` does not. Never one for the other. |
| `(a: int, x: float) -> bool` | `return a < x` | refused: `MixedIntFloatCmp` | Python compares the exact values. |
| `(a: int, b: int) -> bool` | `return a < b < 3` | refused: `Compare` | |
| `(a: int, b: int) -> int` | `return a ** b` | refused: `Pow` | |
| `(a: int, b: int) -> int` | `return a & b` | refused: `BitAnd` | Also `\|`, `^`, `~`, `<<` and `>>`. |
| `(a: int) -> int` | `return 9223372036854775808` | refused: integer literal does not fit in i64 | |
| `() -> float` | `return 9007199254740992.0` | refused: a returned float literal of 2^53 or more | The reader rounds an int literal returned as a float, so a large one cannot be trusted. |
| `(x: float) -> float` | `return -(x if x > 2.0 else 0)` | refused: an int where a float is needed | Python keeps the int, so the result can be `0`, and not `-0.0`. Write `0.0`. |
| `(a: int, b: int) -> int` | `return f(b, a)` | refused: recursion | CPython stops at a depth of 1000 calls, the others go on. A call of another function of the file is written: `g b a`. |
| `(x: float) -> int` | `return round(x)` | refused: `RoundToInt` | |
| `(s: str) -> str` | `return s` | refused: `s` in function `f`, which is not typed | |
| `(a: int = 3) -> int` | `return a` | refused: the default value of `a` | |
| `(a) -> int` | `return a` | refused: `a` in function `f`, which is not typed | |
| `(a: int, b: int) -> int` | `c, d = b, a`<br>`return c - d` | refused: `LetTuple` | A tuple of new names; names that have a value already are written. |
| `(a: int) -> int` | `print(a)`<br>`return a` | refused: `Expr` | |
