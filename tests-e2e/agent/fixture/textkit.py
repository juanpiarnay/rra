"""Small text and number helpers used by the report CLI."""


def to_roman(n):
    if not isinstance(n, int) or isinstance(n, bool):
        raise TypeError(f"expected int, got {type(n).__name__}")
    if not 0 < n < 4000:
        raise ValueError("number out of range (must be 1..3999)")
    out = []
    for value, sym in ((1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"),
                       (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")):
        while n >= value:
            out.append(sym)
            n -= value
    return "".join(out)


def bucket(x, size):
    """Which bucket of width `size` x falls in."""
    if size == 0:
        raise ZeroDivisionError("bucket size must not be zero")
    return x // size


def normalize(s):
    """Collapse whitespace and title-case: '  hello   wORLD ' -> 'Hello World'."""
    return " ".join(s.split()).title()


def average(xs):
    if not xs:
        raise ValueError("average of an empty list")
    return round(sum(xs) / len(xs), 2)
