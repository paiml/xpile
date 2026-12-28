# PMAT-1352: the DIVERGENT twin of `hybrid_sum` — the fixture that makes
# `xpile hybrid --verify` take its ComparisonResult::Divergence arm.
#
# The FFI boundary here is deliberately IDENTICAL to hybrid_sum's and is
# expected to agree: `square_sum(7)` must print 49 on both sides. That is the
# point. An FFI *mis-cast* cannot produce a divergence at all, because
# `ctypes_binding_for` (the CPython reference's binding) and the emitted shim
# are both derived from the SAME meta-HIR types — so whatever they get wrong,
# they get wrong identically. Both sides here really do call one cc-compiled
# `int square_sum(int)` through a c_int binding.
#
# The divergence is on the PYTHON side, and it is permanent (CHANGELOG "Known
# divergences", set order): a set keeps insertion order in the artifact, and
# CPython gives small ints in hash order, which is their own order.
#
# Until 0.1.621 this fixture printed `xs: list[float] = [1, 2.5]`. xpile now
# refuses that program. This is a carrier for the DIVERGENT arm, not a test of
# set order: if it stops diverging, point it at another known divergence.
from ._core import square_sum


def main() -> None:
    xs = {3, 1, 2}
    # Line 1 of stdout AGREES — proves the differential is not simply failing
    # everything, and puts the divergence on a non-zero line index so the
    # reported line number is meaningful.
    print(square_sum(7))
    # Line 2 DIVERGES: CPython `[1, 2, 3]` vs artifact `[3, 1, 2]`.
    print(list(xs))
