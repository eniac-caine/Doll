"""The sum benchmark in Python."""


def basel(n: int) -> float:
    total = 0.0
    for i in range(1, n + 1):
        x = float(i)
        total += 1 / (x * x)
    return total


print(repr(basel(20_000_000)))
