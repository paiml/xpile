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
---
# with SMALL
def sum_below(n: int) -> int:
    s = 0
    for i in range(n):
        s += i * i
    return s
---
# with SMALL SMALL INT
def between(a: int, b: int, c: int) -> int:
    for i in range(a, b):
        c = c + i
    return c
---
# with INT
def edge(a: int) -> int:
    n = 0
    for i in range(a, a):
        n += 1
    for i in range(9223372036854775804, 9223372036854775807):
        n += 1 if i > a else 10
    return n
---
# with SMALL SMALL
def down(a: int, b: int) -> int:
    s = 1
    for i in range(b, a, -1):
        s = s * 3 - i
        b = 0
    return s + b
---
# with SMALL SMALL
def after(a: int, b: int) -> int:
    i = 42
    for i in range(a, b):
        pass
    return i
---
# with SMALL SMALL
def bound_once(a: int, b: int) -> int:
    s = 0
    for i in range(b):
        for j in range(i):
            if j > 2:
                s += j + i
            else:
                t = j * a
                s -= t
        b -= 1
    for i in range(b):
        t = i + a
        s += t
    return s - b
---
# with SMALL
def own_variable(n: int) -> int:
    s = 0
    for i in range(n):
        i = i * 10
        for i in range(i, i + 2):
            s += i
        s = s * 2 + i
    return s
---
# with SMALL SMALL
def climb(a: int, b: int) -> int:
    n = 0
    while a < b:
        a = a + 2
        n += 1
        if n > 3 and a - n > 3:
            a += 1
    return n * 100 + a
---
# with SMALL FLOAT
def power(n: int, x: float) -> float:
    y = 1.0
    while n > 0:
        y = y * x
        n -= 1
    return y
---
# with INT SMALL
def doubled(a: int, n: int) -> int:
    for _ in range(n):
        a = a + a
    return a
---
# with SMALL BOOL
def after_a_return(n: int, p: bool) -> int:
    if p:
        for k in range(n):
            n += k
        return n
    while not p:
        p = True
        n = n * 7
    return n
---
# with FLOATS FLOATS
def dot(xs: list[float], ys: list[float]) -> float:
    s = 0.0
    for i in range(len(xs)):
        s += xs[i] * ys[i]
    return s
---
# with INTS
def total_of(xs: list[int]) -> int:
    s = 0
    for x in xs:
        s += x
    return s
---
# with INTS
def ends_of(xs: list[int]) -> int:
    return xs[0] - xs[-1] + xs[-2]
---
# with FLOATS INT
def largest(xs: list[float], a: int) -> float:
    m = xs[0]
    for i in range(1, len(xs)):
        if xs[i] > m:
            m = xs[i]
    return m if a > 0 else -m
---
# with INTS INTS
def above_the_diagonal(xs: list[int], ys: list[int]) -> int:
    s = 1
    for i in range(len(xs)):
        for j in range(i):
            if j < len(ys) and i != 2:
                s += xs[i] * ys[j]
        for j in range(i, len(ys)):
            s -= ys[j]
    return s
---
# with BOOLS
def all_of(ps: list[bool]) -> bool:
    ok = len(ps) > 0
    for p in ps:
        ok = ok and p
    return ok
---
# with INTS INTS
def same_length(xs: list[int], ys: list[int]) -> bool:
    if xs and 1 < len(ys):
        return len(xs) == len(ys)
    return not xs
---
# with INTS
def last_or(xs: list[int]) -> int:
    x = 7
    for x in xs:
        x += 1
    for y in xs:
        y = y * 2
        x -= y
    return x
---
# with INT INT
def floor_div(a: int, b: int) -> int:
    return a // b
---
# with INT INT
def remainder(a: int, b: int) -> int:
    return a % b
---
# with FLOAT FLOAT
def divided(x: float, y: float) -> float:
    return x / y
---
# with FLOAT FLOAT
def float_floor_div(x: float, y: float) -> float:
    return x // y
---
# with FLOAT FLOAT
def float_remainder(x: float, y: float) -> float:
    return x % y
---
# with INT INT
def smallest_int(a: int, b: int) -> int:
    return min(a, b, 3) - max(-a, b)
---
# with FLOAT FLOAT
def smallest(x: float, y: float) -> float:
    return min(x, y, 7.0)
---
# with FLOAT FLOAT
def greatest(x: float, y: float) -> float:
    return max(x, y)
---
# with INT FLOAT
def sizes(a: int, x: float) -> float:
    if abs(a) > 3:
        return abs(x)
    return abs(-x - 1.0)
---
# with INT FLOAT
def int_beside_float(a: int, x: float) -> float:
    return a * x + (a - 1) / (x + 3) - x % 2
---
# with SMALL INT
def digits(n: int, a: int) -> int:
    s = 0
    for i in range(n):
        s += a % 10 * i
        a //= 10
        if s % 3 == 0:
            s -= abs(a) % 7
    return s
---
# with INTS
def nearest_to_two(xs: list[int]) -> int:
    d = 100
    for x in xs:
        d = min(d, abs(x - 2))
    return d
---
# with INT INT INT
def product_modulo(a: int, b: int, m: int) -> int:
    return (a * b) % m
---
# with INT INTS
def total(sum: int, xs: list[int]) -> int:
    fold = last_of(xs) + py_mod(sum, 7)
    return fold * 2


def py_mod(N: int, n: int) -> int:
    return N % n + n


def last_of(xs: list[int]) -> int:
    return xs[-1]


def secret(sum: int, xs: list[int]) -> int:
    total_ = total(sum, xs)
    return total_ - total(3, xs) if sum > 0 else total_
---
# with FLOAT SMALL
def half(X: float) -> float:
    return X / 2


def halves(x: float, n: int) -> float:
    for match in range(n):
        x = half(x) + half(-x) * 0.5
    return x
