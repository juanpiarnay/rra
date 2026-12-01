import pytest
import textkit


def test_roman():
    assert textkit.to_roman(1994) == "MCMXCIV"
    assert textkit.to_roman(3999) == "MMMCMXCIX"
    with pytest.raises(ValueError):
        textkit.to_roman(0)


def test_bucket():
    assert textkit.bucket(25, 10) == 2
    assert textkit.bucket(-1, 10) == -1


def test_normalize():
    assert textkit.normalize("  hello   wORLD ") == "Hello World"


def test_average():
    assert textkit.average([1, 2, 3, 4]) == 2.5
