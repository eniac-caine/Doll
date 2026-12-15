"""The loans benchmark as it is often written: binary floating point and round()."""


def interest_paid(amount: float, months: int) -> float:
    payment = round(amount * 0.006, 2)
    balance = amount
    paid = 0.0
    for _ in range(months):
        interest = round(balance * 0.005, 2)
        paid += interest
        balance = balance + interest - payment
    return paid


total = 0.0
for i in range(1, 2001):
    total += interest_paid(100000.00 + 100.03 * i, 360)
print(f"{total:.2f} USD")
