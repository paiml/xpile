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
---
# with INT INT
def lower_one(a: int, b: int) -> int:
    if a > b:
        a = b
    return a
---
# with INT INT
def sign_of_difference(a: int, b: int) -> int:
    if a > b:
        return 1
    elif a == b:
        return 0
    return -1
---
# with FLOAT FLOAT
def first_unless_less(x: float, y: float) -> float:
    if y < x:
        return y
    else:
        return x
---
# with INT INT BOOL
def return_deep_inside(a: int, b: int, p: bool) -> int:
    if a > 0:
        if p:
            return b
        return a - 1
    b = a + 1
    if not b == 1:
        return b
    return 7
---
# with INT FLOAT
def chain(a: int, x: float) -> float:
    y = 0.5
    if a > 2:
        y = x
    elif a < 0:
        y = -x
        a = 0
    else:
        pass
    if a:
        y += 1.0
    return y
---
# with FLOAT FLOAT BOOL
def one_of(x: float, y: float, p: bool) -> float:
    return x if p else (y if x < y else x * y)
---
# with INT INT
def only_the_branch_that_runs(a: int, b: int) -> int:
    return a - b if a > 0 and b > 0 else (a + b if a < 0 and b > 0 else 3)
