"""Prints a small report. Uses textkit."""
import sys
import textkit


def main(argv):
    nums = [float(a) for a in argv[1:]] or [1.0]
    print(textkit.normalize("  monthly   report "), textkit.to_roman(len(nums)))
    print("average:", textkit.average(nums), "bucket:", textkit.bucket(sum(nums), 10))


if __name__ == "__main__":
    main(sys.argv)
