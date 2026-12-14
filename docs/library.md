# Doll standard library (version 0.5)

This is the exact reference for Doll's built-in functions and standard library modules:
what each function takes, what it gives, and how it calculates. The design behind them is
in [DESIGN.md](DESIGN.md) §16–17.

## How the functions work

**Exact and approximate.** A function given `decimal` (or `whole`) numbers works exactly:
it calculates with at least 110 digits and rounds the answer to 34 significant digits
with banker's rounding, like division. Given `approximate` numbers, it uses the `libm`
maths library, which gives the same bits on every machine. A written number such as `2`
takes whichever kind the other inputs have.

```doll
use maths;
show sin(pi / 6);              // 0.5, exactly
show sqrt(2);                  // 1.414213562373095048801688724209698
x is 0.5 as approximate;
show sin(x);                   // 0.479425538604203
```

**Inputs outside a function's domain** stop the program with a message, such as
"`sqrt` needs a number of zero or more, but this is -1." Every built-in function also
accepts `or else` and `or stop`:

```doll
r is sqrt(x) or else 0;
```

**Functions that can fail** (`irr`, `xirr`, `bond_yield`, `implied_volatility`) have
no answer for some inputs. Like formulas that `fail`, they must be followed by `or else`
or `or stop` wherever they are used.

**Money** keeps its currency: `pmt(…, 200_000 USD)` gives USD. All money given to one
function must be in the same currency.

## Always available

| Function | Takes | Gives |
|---|---|---|
| `sqrt(x)` | a number | a number |
| `exp(x)` | a number | a number |
| `log(x)` | a number above zero | its natural logarithm |
| `power(x, y)` | two numbers | `x ^ y` |
| `abs(x)` | a number, money or a percentage | the same kind |
| `min(a, b, …)`, `max(a, b, …)` | two or more values of one kind (numbers, money in one currency, percentages, dates) | the smallest or largest |
| `quotient(a, b)`, `remainder(a, b)` | two whole numbers | a whole number, dividing toward zero |

| Value | Is |
|---|---|
| `pi` | π to 34 digits |
| `e` | e to 34 digits |
| `today` | today's date (UTC), the same throughout one run; formulas can't use it |

A program may give `pi`, `e` or `today` its own value; its own value wins.

`^` with a fraction, such as `2 ^ 0.5`, works for exact numbers too. A negative number
can't be raised to a power with a fraction.

## Module `maths`

| Functions | Takes | Gives |
|---|---|---|
| `sin`, `cos`, `tan` | radians | a number |
| `asin`, `acos` | from -1 to 1 | radians |
| `atan` | a number | radians |
| `atan2(y, x)` | two numbers | the angle of the point (x, y), in radians |
| `sinh`, `cosh`, `tanh`, `asinh` | a number | a number |
| `acosh` | 1 or more | a number |
| `atanh` | between -1 and 1 | a number |
| `degrees(r)`, `radians(d)` | an angle | the angle in the other unit |
| `cbrt(x)`, `root(x, n)` | a number; a whole `n` of 1 or more | the cube root; the `n`th root (no even root of a negative number) |
| `ln`, `log10`, `log2` | a number above zero | its logarithm |
| `factorial(n)` | a whole number of 0 or more | a decimal, exact up to 34 digits |
| `choose(n, k)` | whole numbers, 0 ≤ k ≤ n | a whole number |
| `gcd(a, b)`, `lcm(a, b)` | two whole numbers | a whole number |
| `floor`, `ceiling`, `truncate` | a number | the whole number below, above, or toward zero, as the same kind |
| `sign(x)` | a number | `-1`, `0` or `1` |
| `erf`, `erfc` | a number | the error function and its complement |
| `normal_cdf(x)`, `normal_pdf(x)` | a number | the standard normal distribution |
| `inverse_normal_cdf(p)` | a probability between 0 and 1 | the `x` with `normal_cdf(x) == p` |
| `math_gamma(x)` | an approximate number (not 0 or a negative whole number) | an approximate number |
| `beta(a, b)` | two approximate numbers above zero | an approximate number |

`math_gamma` and `beta` work on `approximate` numbers in 0.3: write `math_gamma(x as approximate)`.

## Module `stats`

**List phrases** (with `use stats;`, in any form):

| Phrase | Gives |
|---|---|
| `standard deviation of xs` | the **sample** standard deviation (dividing by n − 1), in the items' kind |
| `variance of xs` | the sample variance, as a plain number (money squared has no currency) |
| `range of xs` | largest minus smallest, in the items' kind |
| `quartiles of xs` | a list of the 25th, 50th and 75th percentiles |

`median of xs` is always available, like `average of`.

| Function | Takes | Gives |
|---|---|---|
| `percentile(xs, p)` | a list of numbers, money or percentages; a percentage | the value at that percentile, by linear interpolation between the sorted items (as spreadsheets' PERCENTILE.INC) |
| `zscore(x, xs)` | a number; a list of numbers | how many sample standard deviations `x` is from the mean |
| `correlation(xs, ys)` | two lists of numbers or money, the same length | Pearson's correlation |
| `covariance(xs, ys)` | the same | the sample covariance |
| `regression(xs, ys)` | the same | a `Regression` record: `intercept`, `slope`, `r_squared` (least squares) |
| `normal_cdf`, `normal_pdf`, `inverse_normal_cdf` | as in `maths` | |
| `t_cdf(t, dof)` | an approximate number; degrees of freedom above zero | Student's t distribution |
| `chi_square_cdf(x, dof)` | the same | the chi-square distribution |

`normal_cdf` and its companions are the same functions in `maths` and `stats`, so using
both modules is fine.

## Module `random`

```doll
use random;
rng starts at random with seed 42;
z is next normal from rng;           // standard normal: mean 0, standard deviation 1
u is next uniform from rng;          // from 0 (included) to 1 (not included)
```

- The generator is xoshiro256\*\*, seeded through SplitMix64, with normal numbers by the
  Box–Muller method. The same seed gives the same numbers on every machine.
- A generator must `start at` something, because each number taken moves it on.
- The numbers are `approximate`.

## Module `finance`

**Rates are per period.** For monthly payments on a yearly rate, divide it:
`pmt(6% / 12, 360, 200_000 USD)`. Results are exact and not rounded: round them yourself
when an amount is paid.

### Loans and investments

| Function | Gives |
|---|---|
| `pmt(rate, periods, amount)` | the payment each period that repays `amount`: amount · r / (1 − (1 + r)^−n) |
| `pv(rate, periods, payment)` | the present value of a payment each period: payment · (1 − (1 + r)^−n) / r |
| `fv(rate, periods, payment)` | the future value of a payment each period: payment · ((1 + r)^n − 1) / r |
| `compound(amount, rate, periods)` | amount · (1 + r)^periods; `periods` may have a fraction |
| `npv(rate, flows)` | the net present value of a list of money; **the first flow is at time 0**, the next one period later, and so on |
| `irr(flows)` | the rate that makes `npv` zero; can fail |
| `xnpv(rate, flows, dates)` | `npv` with a date for each flow, counting actual days / 365 from the first date |
| `xirr(flows, dates)` | the rate that makes `xnpv` zero; can fail |
| `amortisation(amount, rate, periods)` | a list of `Installment` records: `number`, `payment`, `interest`, `principal`, `balance` |

`amortisation` rounds the payment and each period's interest to the currency's smallest
unit with banker's rounding, and the last payment clears what is left, so the schedule
always pays off exactly.

`irr` and `xirr` look for a rate between -99.9% and 10000%, choosing the one nearest
zero if there are several. They fail if the flows don't include both money paid and
money received.

### Fixed income

`frequency` is the number of coupons a year; `years` and `frequency` are whole numbers.
Prices are for a bond on a coupon date (no accrued interest).

| Function | Gives |
|---|---|
| `bond_price(face, coupon_rate, yield, years, frequency)` | the price |
| `bond_yield(price, face, coupon_rate, years, frequency)` | the yield to maturity; can fail |
| `duration(face, coupon_rate, yield, years, frequency)` | Macaulay duration, in years |
| `convexity(face, coupon_rate, yield, years, frequency)` | convexity, in years squared |
| `accrued_interest(face, coupon_rate, last_coupon, settlement)` | face · rate · days / 365, counting actual days between the two dates |

### Options

The option kind is `call` or `put` (the choice `OptionKind`). `rate` is a continuously
compounded yearly rate, `volatility` a yearly volatility and `years` the time to expiry.

| Function | Gives |
|---|---|
| `black_scholes(kind, spot, strike, rate, volatility, years)` | the Black–Scholes price |
| `delta(…)` | the change in price for a change of 1 in the spot price |
| `finance_gamma(…)` | the change in delta for a change of 1 in the spot price |
| `vega(…)` | the change in price for **1 percentage point** of volatility |
| `theta(…)` | the change in price over **one calendar day** (1/365 of a year) |
| `rho(…)` | the change in price for **1 percentage point** of the rate |
| `implied_volatility(kind, price, spot, strike, rate, years)` | the volatility that gives `price`; can fail |

### Risk

| Function | Gives |
|---|---|
| `returns(prices)` | a list of percentages: each price over the one before, minus 1 |
| `volatility(returns)` | the sample standard deviation of the returns, per period |
| `drawdown(prices)` | the largest fall from a peak, as a percentage of the peak |
| `sharpe(returns, risk_free)` | (average return − risk-free rate) / volatility, per period |
| `value_at_risk(returns, confidence)` | historical value at risk: the loss at the (1 − confidence) percentile of the returns, as a positive percentage (0% if that return is a gain) |

The gamma function is `math_gamma` and option gamma is `finance_gamma` (until 0.6 both
were called `gamma`), so `use maths;` and `use finance;` work together.

## Module `matrix`

These work on matrices of numbers, exact or approximate.

| Function | Gives | Can fail |
|---|---|---|
| `cholesky(m)` | lower triangular `L` with `m = L · transpose of L` | yes: `m` must be symmetric and positive definite |
| `lu(m)` | a list of three matrices `L`, `U`, `P` with `P · m = L · U` (partial pivoting) | no |
| `qr(m)` | a list of two matrices `Q`, `R` with `m = Q · R` (Householder; `R` has a non-negative diagonal) | no |
| `svd(m)` | a list of three matrices `U`, `S`, `V` with `m = U · S · transpose of V`, singular values largest first | no |
| `eigenvalues(m)` | a list, largest first | yes: 0.4 handles symmetric matrices only |
| `eigenvectors(m)` | a matrix whose columns are the eigenvectors, in the same order, each with its first non-zero part positive | yes: symmetric only |

`eigenvalues`, `eigenvectors` and `svd` are found by iteration (Jacobi rotations), so
their exact results keep 30 significant digits, not 34.

`covariance matrix of m` and `correlation matrix of m` come with `use stats`: the columns
of `m` are the variables and its rows the observations; the covariance is the sample one.

## Module `signal`

`signal` adds phrases rather than functions: `convolve`, `correlate`, `moving average of`,
`exponential average of`, `difference of`, `cumulative total of` and `lag`. Their rules
are in [types.md](types.md) §19. `decimal` series are worked out exactly.

## Module `dates`

`use dates;` brings in the calendar arithmetic of finance. Every answer depends only on
the inputs, so it is the same on every machine and every day.

| Function | Gives |
|---|---|
| `year_fraction(start, end, basis)` | the fraction of a year between two dates under a day count, an exact decimal |
| `day_count(start, end, basis)` | the days between them under that day count, a whole number |
| `is_holiday(d, calendar)` | yes if the calendar is closed on `d` for a holiday (weekends aren't holidays) |
| `is_business_day(d, calendar)` | yes if `d` is a weekday and not a holiday |
| `adjust(d, calendar, rule)` | `d` if it is a business day; otherwise moved by the rule |
| `add_business_days(d, n, calendar)` | `n` business days after `d` (before it for a negative `n`) |
| `business_days_between(a, b, calendar)` | the business days from `a` up to, but not including, `b`; negative if `b` is before `a` |
| `holidays(calendar, year)` | the holidays of a year that fall on weekdays, in order |
| `schedule(start, end, frequency)` | `start`, then every period after it while before `end`, then `end` |
| `end_of_month(d)`, `start_of_month(d)` | the last or first day of `d`'s month |
| `weekday(d)` | `monday` … `sunday`, options of the choice `Weekday` |
| `easter(year)` | Easter Sunday (years 1583 to 9999) |
| `date_in(t, zone)` | the date a clock in `zone` shows at time `t` |
| `hour_in(t, zone)`, `minute_in(t, zone)` | the hour (0 to 23) or minute it shows |
| `text_in(t, zone)` | the time as that clock shows it, with the offset: `2026-12-13 09:30:00 -05:00` |
| `at(d, clock, zone)` | the time when a clock in `zone` shows `clock` (text such as `"09:30"` or `"16:00:00.5"`) on date `d` |

Zones are named as in the IANA database, such as `"Europe/London"`, `"America/New_York"`
and `"Asia/Kolkata"`, or `"UTC"`. A zone or clock time written in the program is checked
before it runs. Doll carries its own copy of the zone database, so a program gives the
same answer on every machine; a new Doll version brings newer zone rules.

**Day counts** (`DayCount`):

| Option | Rule |
|---|---|
| `act_360` | actual days ÷ 360 |
| `act_365` | actual days ÷ 365 (ACT/365 Fixed) |
| `act_act` | ACT/ACT ISDA: the days in each calendar year ÷ that year's length (365 or 366) |
| `thirty_360` | 30/360 bond basis (ISDA 2006 4.16(f)): a 31st start is the 30th; a 31st end is the 30th when the start is the 30th or 31st |
| `thirty_e_360` | 30E/360 Eurobond (ISDA 2006 4.16(g)): every 31st is the 30th |

**Calendars** (`Calendar`), each closed on Saturdays and Sundays too:

| Option | Closed on |
|---|---|
| `weekends_only` | no holidays |
| `euro_target` | TARGET2: 1 January, Good Friday, Easter Monday, 1 May, 25 and 26 December |
| `us_federal` | United States federal holidays (5 U.S.C. 6103), Juneteenth from 2021; a Saturday holiday is kept on the Friday, a Sunday one on the Monday |
| `us_markets` | the New York Stock Exchange: as federal, without Columbus and Veterans Day, with Good Friday, Juneteenth from 2022, and no Friday for a Saturday New Year's Day |
| `uk_bank` | bank holidays in England and Wales, with substitute days and the one-off changes since 1995 (jubilees, 2020's VE Day, 2022's state funeral, 2023's coronation) |

A **list of dates** works as a calendar too: weekends plus those dates. Use one for a
market closure no rule predicts, or for an office's own days.

**Business-day rules** (`BusinessDayRule`): `following` (the next business day),
`preceding` (the one before), `modified_following` (the next, unless that is in the next
month, then the one before), and `modified_preceding` (the one before, unless that is in
the month before, then the next).

**Frequencies** (`Frequency`): `weekly`, `monthly`, `quarterly`, `half_yearly`,
`yearly`. When `start` is the last day of its month, month-based schedules keep to month
ends: quarterly from 31 January gives 30 April, 31 July, 31 October. To move schedule
dates to business days: `each adjust(it, euro_target, modified_following) in dates`.

## Module `market`

Records and functions for strategies and backtests (rules in [types.md](types.md) §25).
All money in one record is in one currency.

| Record | Fields |
|---|---|
| `Bar` | `time` (time), `open`, `high`, `low`, `close` (money), `volume` (whole) |
| `Instrument` | `symbol` (text), `tick` (money: the smallest price step), `multiplier` (decimal: value of a price move of 1 per unit, such as 50 for an index future), `commission` (money per unit) |
| `Position` | `quantity` (whole: above zero long, below zero short), `average_price` (money), `profit` (money: the gain or loss so far) |
| `Order` | `side` (`buying` or `selling`, choice `Side`), `quantity` (whole), `price` (money, or missing for a market order) |
| `Refusal` | `order` (Order), `reason` (text) |
| `Decision` | `orders` (list of Order), `refused` (list of Refusal) |
| `Fill` | `time`, `side`, `quantity`, `price`, `commission` (the total for the fill) |
| `Backtest` | `start`, `finish`, `profit` (money), `growth`, `drawdown` (percent), `fills` (list of Fill), `equity` (list of money, one per bar), `refused` (whole) |

Bars read from a file need a `time` column such as `2026-01-05T21:00:00Z`:
`bars are read from "bars.csv" as Bar in USD or stop;`.

Prices and ticks are money in one currency, or numbers. A tick must be above zero.

| Function | Gives |
|---|---|
| `round_to_tick(price, tick)` | the nearest whole number of ticks; halfway goes to the even one |
| `tick_below(price, tick)` | the highest whole number of ticks at or below the price |
| `tick_above(price, tick)` | the lowest whole number of ticks at or above the price |
| `on_tick(price, tick)` | `yes` if the price is a whole number of ticks |
| `ticks_between(from, to, tick)` | `(to − from) / tick` as a whole number; stops if it isn't one |

## Module `text`

`use text;` brings in functions for working with text and laying out reports. Lengths
and positions count characters, so `"€uro"` has 4. To turn any value into text, write
`text of x` (always available; it writes the value as `show` does), and join texts with
`+`: `"Total: " + text of total`.

| Function | Gives |
|---|---|
| `length(t)` | the number of characters, a whole number |
| `upper(t)`, `lower(t)`, `trim(t)` | capitals, small letters, no spaces at either end |
| `contains(t, part)`, `starts_with(t, part)`, `ends_with(t, part)` | yes or no |
| `replace(t, old, new)` | every `old` replaced with `new`; `old` can't be empty |
| `left(t, n)`, `right(t, n)` | the first or last `n` characters (all of `t` if it is shorter) |
| `pad_left(t, width)`, `pad_right(t, width)` | spaces added before or after to make `width` characters; longer text is never cut |
| `join(texts, separator)` | a list of texts joined into one |
| `parts(t, separator)` | `t` split at each separator, as a list; the separator can't be empty |
| `thousands(x)` | a number, amount or percentage written as `show` does, with its whole part grouped in threes: `1,234,567.50 USD` |

Nothing here rounds: write `round … to 2 decimals` first to show fewer decimals.

```doll
use text;
show pad_right(sale.region, 8) + pad_left(thousands(sale.amount), 15);   // North       12,400.00 EUR
```

## Calculus, solving and integrals

These are part of the language, not a module ([types.md](types.md) §19).

- **Derivatives** use forward-mode automatic differentiation: every operation, formula
  and maths function carries the exact first and second derivative, so there is no step
  size and `decimal` results are exact to 34 digits. Library functions without a rule of
  their own (`finance` and `stats`) are differentiated with a five-point difference,
  accurate to about 25 digits for `decimal` inputs.
- **Integrals** use double-exponential (tanh-sinh) quadrature, which handles infinite
  limits and calculations that are steep at an end. The level of detail doubles until two
  levels agree to the tolerance: a relative 10⁻²⁰ for `decimal` and 10⁻¹² for
  `approximate` unless `with tolerance` says otherwise. The result keeps the digits the
  tolerance vouches for, plus four. If the work limit is reached, or the calculation
  can't be worked out somewhere in the range, the integral fails.
- **`solve … between`** uses Brent's method and fails unless the two sides swap order
  between the limits. **`solve … starting at`** uses Newton's method with exact
  derivatives, for at most 100 steps.
- **`minimise` and `maximise`** narrow the range by golden section, refine with Newton's
  method on the exact derivative, and compare with both ends of the range.
