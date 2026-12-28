"""Runs each program of a file under CPython and prints one line for each call:
the program, the function, the types, the arguments for CPython, Rust and
Ruchy 5, and the result. `stop` is any exception."""

import itertools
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
}


def rust(v):
    if isinstance(v, bool):
        return text(v)
    if isinstance(v, int):
        return "i64::MIN" if v == MIN else f"({v}i64)"
    names = {"inf": "f64::INFINITY", "-inf": "f64::NEG_INFINITY", "nan": "f64::NAN"}
    return names.get(repr(v), f"({v!r}f64)")


def ruchy(v):
    if isinstance(v, bool):
        return text(v)
    names = {"inf": "(1.0 / 0.0)", "-inf": "(-1.0 / 0.0)", "nan": "(0.0 / 0.0)"}
    return names.get(repr(v), f"({v!r})")


def text(v):
    """Equal texts are equal bits; every NaN is one."""
    if isinstance(v, bool):
        return str(v).lower()
    if isinstance(v, int):
        return str(v) if MIN <= v <= MAX else "past 64 bits"
    return "nan" if v != v else struct.pack(">d", v).hex()


blocks = open(sys.argv[1]).read().split("---\n")
for number, source in enumerate(blocks):
    env = {}
    exec(source, env)
    name, params, ret = re.findall(r"^def (\w+)\((.*)\) -> (.*):$", source, re.M)[-1]
    kinds = re.search(r"^# with (.*)$", source, re.M)[1].split()
    types = [p.split(": ")[1] for p in params.split(", ")]
    for args in itertools.product(*(VALUES[k] for k in kinds)):
        try:
            result = env[name](*args)
            result = text(float(result) if ret == "float" else result)
        except ArithmeticError:
            result = "stop"
        columns = [str(number), name, ret, "|".join(types), ", ".join(map(repr, args))]
        columns += ["|".join(map(rust, args)), " ".join(map(ruchy, args)), result]
        print("\t".join(columns))
