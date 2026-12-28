# name: elements
def largest(xs: list[int]) -> int:
    best: int = xs[0]
    for x in xs:
        if x > best:
            best = x
    return best


def f() -> int:
    xs: list[int] = [3, 1, 2]
    xs[1] = 7
    xs.append(5)
    xs[-1] = xs[xs[2]] * 2
    return largest(xs) * 100 + xs[3] * 10 + len(xs)


# name: sort
def ordered(xs: list[int]) -> int:
    n: int = len(xs)
    i: int = 0
    while i < n:
        j: int = 0
        while j < n - i - 1:
            if xs[j] > xs[j + 1]:
                t: int = xs[j]
                xs[j] = xs[j + 1]
                xs[j + 1] = t
            j = j + 1
        i = i + 1
    r: int = 0
    for x in xs:
        r = r * 10 + x
    return r


def f() -> int:
    ys: list[int] = [5, 2, 9, 1, 7]
    return ordered(ys)


# name: sieve
def f() -> int:
    s: list[bool] = []
    i: int = 0
    while i < 16:
        s.append(True)
        i = i + 1
    i = 2
    while i * i < 16:
        if s[i]:
            j: int = i * i
            while j < 16:
                s[j] = False
                j = j + i
        i = i + 1
    r: int = 0
    for k in range(2, 16):
        if s[k]:
            r = r * 7 + k
    return r


# name: floats
def total(xs: list[float]) -> float:
    t: float = 0.0
    for x in xs:
        t = t + x
    return t


def mean(xs: list[float]) -> float:
    return total(xs) / 2.0 + total(xs)


def f() -> float:
    ys: list[float] = [1.5]
    ys.append(2.0)
    return mean(ys)


# name: two_names
def f() -> int:
    xs: list[int] = [4, 5]
    ys = xs
    r: int = 0
    for i, x in enumerate(xs):
        r = r * 10 + i * x
    for a, b in zip(xs, ys):
        r = r * 10 + a + b
    if 5 in xs:
        r = r + 1000
    return r


# name: not_a_bool
def later(b: bool, n: int) -> int:
    while not b:
        b = n > 3
        n = n + 1
    if not b:
        n = 100
    return n


def f() -> int:
    return later(False, 1)


# name: index_error
def f() -> int:
    xs: list[int] = [1, 2, 3]
    i: int = 3
    return xs[i]


# name: scalars
def h(n: int) -> int:
    t: int = 0
    i: int = 0
    while i < n:
        t = t + i * 2
        i = i + 1
    if t > 3:
        t = t - 1
    return t + i


def f() -> int:
    return h(5) + h(1)

# name: strings
def turned(s: str) -> str:
    t: str = ""
    i: int = 0
    while i < len(s):
        t = s[i] + t
        i = i + 1
    return t

def same_both_ways(s: str) -> bool:
    i: int = 0
    while i < len(s) // 2:
        if s[i] != s[len(s) - 1 - i]:
            return False
        i = i + 1
    return True

def f() -> int:
    s: str = "héllo"
    r: int = len(turned(s) + "/" + chr(65))
    if same_both_ways("racecar"):
        r = r + 100
    if same_both_ways(s):
        r = r + 1000
    if turned(s) == "olléh":
        r = r + 10000
    if "llo" in s:
        r = r + 100000
    return r * 1000 + ord(s[1])

# name: words
def fizz(n: int) -> str:
    if n % 15 == 0:
        return "FizzBuzz"
    if n % 3 == 0:
        return "Fizz"
    return "é"

def f() -> str:
    r: str = ""
    i: int = 1
    while i <= 15:
        r = r + fizz(i) + " "
        i = i + 1
    return r + "."

# name: counts
def count(s: str) -> int:
    seen: dict[str, int] = {}
    i: int = 0
    while i < len(s):
        c: str = s[i]
        seen[c] = seen.get(c, 0) + 1
        i = i + 1
    return seen["l"] * 10 + len(seen)

def f() -> int:
    d: dict[int, int] = {1: 2, 5: 6}
    d[3] = 4
    d[1] += 10
    del d[5]
    x: int = d.pop(3)
    if 5 in d:
        x = x + 1000
    return count("hello all") * 100 + d[1] * 10 + x + len(d)

# name: key_error
def f() -> int:
    d: dict[str, int] = {"a": 1}
    return d["b"]
