"""The loans benchmark with Python's exact decimal module."""

from decimal import ROUND_HALF_EVEN, Decimal, getcontext

getcontext().prec = 34
CENT = Decimal("0.01")
RATE = Decimal("0.005")
PAYMENT = Decimal("0.006")


def interest_paid(amount: Decimal, months: int) -> Decimal:
    payment = (amount * PAYMENT).quantize(CENT, rounding=ROUND_HALF_EVEN)
    balance = amount
    paid = Decimal("0.00")
    for _ in range(months):
        interest = (balance * RATE).quantize(CENT, rounding=ROUND_HALF_EVEN)
        paid += interest
        balance = balance + interest - payment
    return paid


total = Decimal("0.00")
for i in range(1, 2001):
    total += interest_paid(Decimal("100000.00") + Decimal("100.03") * i, 360)
print(f"{total} USD")
