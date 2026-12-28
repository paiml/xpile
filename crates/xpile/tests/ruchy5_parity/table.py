"""Runs each program of a file under CPython and prints one line for each call:
the program, the function, the types, the arguments for CPython, Rust and
Ruchy 5, and the result. `stop` is any exception. `past` and the result of CPython
stands for a call with an int step whose value is outside 64 bits.

    table.py <programs> <seed> <random calls of each program>"""

import itertools
import random
import re
import struct
import sys

MAX = 2**63 - 1
MIN = -(2**63)
INF = float("inf")
NAN = float("nan")
VALUES = {
    "INT": [0, 1, -1, 2, -2, 7, -7, 2**32, 2**53 + 1, MAX, MIN],
    "FLOAT": [0.0, -0.0, 1.0, 0.1, -2.5, 7.3, 2.0**53, 1e308, 5e-324, INF, -INF, NAN],
    "BOOL": [False, True],
    # How often a loop runs.
    "SMALL": [-2, 0, 1, 2, 5, 9],
    "INTS": [[], [3], [1, 2, 3], [-5, 0, MAX, 1]],
    "FLOATS": [[], [1.5], [0.1, 0.2, -0.0], [2.0, NAN, INF, 1e308]],
    "BOOLS": [[], [True], [False, True, True]],
}


def any_value(kind):
    """An edge value or one of a random size; a float is also one of any bits."""
    if kind == "SMALL":
        return random.randint(-3, 12)
    if kind.endswith("S"):
        return [any_value(kind[:-1]) for _ in range(random.randint(0, 6))]
    way = random.randrange(4)
    if kind == "BOOL" or way == 0:
        return random.choice(VALUES[kind])
    if kind == "INT":
        size = 4 if way == 1 else random.randint(1, 63)
        v = random.getrandbits(size)
        return random.choice([v, -v])
    if way == 1:
        return random.randint(-1000, 1000) / 10
    return struct.unpack(">d", random.getrandbits(64).to_bytes(8, "big"))[0]


class Past(Exception):
    pass


class Int(int):
    """An int that raises `Past` when a step of the program leaves 64 bits."""


def followed(name):
    step = getattr(int, name)

    def method(*args):
        v = step(*args)
        if type(v) is not int:
            return v
        if not MIN <= v <= MAX:
            raise Past
        return Int(v)

    return method


for step in ["add", "sub", "mul", "neg", "abs", "floordiv", "mod"]:
    for name in [f"__{step}__", f"__r{step}__"]:
        if hasattr(int, name):
            setattr(Int, name, followed(name))


def counted(*args):
    kind = Int if any(type(a) is Int for a in args) else int
    return map(kind, range(*args))


def rust(v):
    if isinstance(v, list):
        return "vec![" + ", ".join(map(rust, v)) + "]"
    if isinstance(v, bool):
        return text(v)
    if isinstance(v, int):
        return "i64::MIN" if v == MIN else f"({v}i64)"
    names = {"inf": "f64::INFINITY", "-inf": "f64::NEG_INFINITY", "nan": "f64::NAN"}
    return names.get(repr(v), f"({v!r}f64)")


def ruchy(v):
    if isinstance(v, list):
        return "[" + ", ".join(map(ruchy, v)) + "]"
    if isinstance(v, bool):
        return text(v)
    names = {"inf": "(1.0 / 0.0)", "-inf": "(-1.0 / 0.0)", "nan": "(0.0 / 0.0)"}
    return names.get(repr(v), f"({v!r})")


def text(v):
    """Equal texts are equal bits; every NaN is one."""
    if isinstance(v, bool):
        return str(v).lower()
    if isinstance(v, int):
        return str(int(v))
    return "nan" if v != v else struct.pack(">d", v).hex()


def own(v):
    if isinstance(v, list):
        return [own(x) for x in v]
    return Int(v) if type(v) is int else v


def result_of(function, args, ret):
    def run(args):
        try:
            result = function(*args)
            return text(float(result) if ret == "float" else result)
        except (ArithmeticError, IndexError):
            return "stop"

    try:
        return run([own(v) for v in args])
    except Past:
        return "past " + run(args)


random.seed(int(sys.argv[2]))
blocks = open(sys.argv[1]).read().split("---\n")
for number, source in enumerate(blocks):
    env = {"range": counted}
    exec(source, env)
    name, params, ret = re.findall(r"^def (\w+)\((.*)\) -> (.*):$", source, re.M)[-1]
    kinds = re.search(r"^# with (.*)$", source, re.M)[1].split()
    types = [p.split(": ")[1] for p in params.split(", ")]
    calls = list(itertools.product(*(VALUES[k] for k in kinds)))
    calls += [[any_value(k) for k in kinds] for _ in range(int(sys.argv[3]))]
    for args in calls:
        result = result_of(env[name], args, ret)
        columns = [str(number), name, ret, "|".join(types), ", ".join(map(repr, args))]
        columns += ["|".join(map(rust, args)), " ".join(map(ruchy, args)), result]
        print("\t".join(columns))
