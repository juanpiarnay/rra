import textkit


def test_roman():
    assert textkit.to_roman(1994) == "MCMXCIV"


def test_bucket():
    assert textkit.bucket(-1, 10) == -1


def test_normalize():
    assert textkit.normalize("  hello   wORLD ") == "Hello World"


def test_average():
    assert textkit.average([1, 2, 3, 4]) == 2.5
