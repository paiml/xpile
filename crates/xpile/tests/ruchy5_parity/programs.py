# Programs for the parity test, with one form of the Ruchy 5 writer or a few in
# each. `# with` names the values of each parameter, from table.py.

# with INT INT
def plus(a: int, b: int) -> int:
    return a + b
---
# with INT INT
def minus(a: int, b: int) -> int:
    return a - b
---
# with INT INT
def times(a: int, b: int) -> int:
    return a * b
---
# with INT INT
def plus_minus_times(a: int, b: int) -> int:
    return a + b - a * b
---
# with INT
def opposite(a: int) -> int:
    return -a
---
# with FLOAT FLOAT
def float_plus(x: float, y: float) -> float:
    return x + y
---
# with FLOAT FLOAT
def float_minus(x: float, y: float) -> float:
    return x - y
---
# with FLOAT FLOAT
def float_times(x: float, y: float) -> float:
    return x * y
---
# with FLOAT
def float_opposite(x: float) -> float:
    return -x
---
# with INT INT
def equal(a: int, b: int) -> bool:
    return a == b
---
# with FLOAT FLOAT
def float_equal(a: float, b: float) -> bool:
    return a == b
---
# with BOOL BOOL
def bool_equal(a: bool, b: bool) -> bool:
    return a == b
---
# with INT INT
def unequal(a: int, b: int) -> bool:
    return a != b
---
# with FLOAT FLOAT
def float_unequal(a: float, b: float) -> bool:
    return a != b
---
# with BOOL BOOL
def bool_unequal(a: bool, b: bool) -> bool:
    return a != b
---
# with INT INT
def less(a: int, b: int) -> bool:
    return a < b
---
# with FLOAT FLOAT
def float_less(a: float, b: float) -> bool:
    return a < b
---
# with BOOL BOOL
def bool_less(a: bool, b: bool) -> bool:
    return a < b
---
# with INT INT
def at_most(a: int, b: int) -> bool:
    return a <= b
---
# with FLOAT FLOAT
def float_at_most(a: float, b: float) -> bool:
    return a <= b
---
# with BOOL BOOL
def bool_at_most(a: bool, b: bool) -> bool:
    return a <= b
---
# with INT INT
def more(a: int, b: int) -> bool:
    return a > b
---
# with FLOAT FLOAT
def float_more(a: float, b: float) -> bool:
    return a > b
---
# with BOOL BOOL
def bool_more(a: bool, b: bool) -> bool:
    return a > b
---
# with INT INT
def at_least(a: int, b: int) -> bool:
    return a >= b
---
# with FLOAT FLOAT
def float_at_least(a: float, b: float) -> bool:
    return a >= b
---
# with BOOL BOOL
def bool_at_least(a: bool, b: bool) -> bool:
    return a >= b
---
# with BOOL BOOL
def both(p: bool, q: bool) -> bool:
    return p and not q or q and not p
---
# with INT INT
def only_when_needed(a: int, b: int) -> bool:
    return a == 0 or a - b > 5
---
# with INT FLOAT BOOL
def truth(a: int, x: float, p: bool) -> bool:
    return bool(a) and bool(x) and not bool(p)
---
# with INT
def rounded(a: int) -> int:
    return round(a)
---
# with INT INT
def names(a: int, b: int) -> int:
    c: int = a
    c += b
    a = c - 1
    c = d = a - b
    c -= 2
    return c * d - a
---
# with FLOAT FLOAT
def swapped(x: float, y: float) -> float:
    x, y = y, x
    x -= y
    x *= 0.1
    return x
---
# with FLOAT
def whole(x: float) -> float:
    return 3
