"""The dates oracle: Lina's dates, times, periods and time zones against
Python's `datetime` and `zoneinfo` (see ../README.md).

Lina's rules are in docs/spec/lexical.md (1.8 temporal literals),
docs/spec/dynamic.md (4.4 equality, 4.5 ordering, 4.7 coercion, 4.9
temporal values) and docs/reference/stdlib.md (lina::core::Dates,
lina::core::Periods, lina::Prelude, lina::util::Coercions). Where Lina's rule
is not Python's default, the code below encodes Lina's rule and names the
section.

Time zone data: Lina uses jiff, which reads the system database
(/usr/share/zoneinfo) on Unix and a bundled copy (jiff-tzdb) elsewhere;
zoneinfo reads the system database too, or the tzdata package. The inputs
avoid rules that recent tz releases changed: region zones are used from 1970
to 2037 only, in zones whose rules have been stable for decades.
"""

import sys
from datetime import date, datetime, time, timedelta, timezone
from decimal import Decimal
from pathlib import Path
from zoneinfo import ZoneInfo

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common import Oracle, show  # noqa: E402

oracle = Oracle(default_count=3000, description=__doc__)
R = oracle.random
UTC = timezone.utc
FAIL = object()  # the expected outcome of a case that must fail

ZONES = ["UTC", "Europe/Berlin", "Europe/London", "America/New_York", "America/Los_Angeles",
         "Asia/Tokyo", "Asia/Kolkata", "Australia/Sydney"]
DST_ZONES = ["Europe/Berlin", "Europe/London", "America/New_York", "America/Los_Angeles", "Australia/Sydney"]
OFFSETS = [0, 60, 120, -300, -480, 330, 345, -210, 540, 765, -660, 840, 600, -60, 270]  # minutes

# The weight of each kind in --count; every kind gets at least a few cases.
WEIGHTS = {
    "date-add-days": 3, "date-sub-days": 2, "date-add-months": 4, "date-add-years": 3,
    "date-add-mixed": 4, "date-sub-mixed": 3, "date-diff": 3, "days-between": 2,
    "period-between": 4, "ldt-add": 4, "ldt-diff": 2, "datetime-diff": 3, "between-units": 3,
    "zone-shift": 5, "zone-shift-local": 2, "zone-local": 3, "zone-gap": 3, "zone-overlap": 3,
    "zoned-add-date-period": 5, "zoned-add-overlap": 0, "zoned-add-duration": 3,
    "compare-instant": 4, "compare-date-datetime": 3, "compare-local": 3,
    "compare-time": 2, "compare-time-wrap": 1,
    "parts-zoned": 4, "timezone-field": 1, "day-of-week": 2, "day-of-year": 2, "days-in-month": 2, "leap-year": 2,
    "quarter": 1, "iso-week-derived": 2, "end-of": 3, "beginning-of": 3, "week-bounds": 2,
    "add-units": 3,
    "epoch-to": 3, "epoch-to-negative-fraction": 1, "epoch-from": 3, "epoch-from-fraction": 1,
    "format-date": 3, "format-local-date-time": 3, "format-date-time": 3, "format-time": 2,
    "format-zone-id": 2, "format-week": 1,
    "parse-date": 3, "parse-local-date-time": 3, "parse-date-time": 3, "parse-time": 2,
    "parse-zone-id": 2, "parse-two-digit-year": 1, "parse-kk": 1,
    "parse-invalid-day": 2, "parse-invalid-hour": 1, "parse-invalid-text": 2,
    "iso-parse": 4, "iso-parse-invalid": 3,
    "period-parse": 3, "period-arith": 3, "period-multiply": 2, "period-negate": 1,
    "period-number": 3, "period-number-negative-fraction": 1, "period-equality": 2, "periods-fn": 3,
    "local-time": 3, "compose": 2, "kind-errors": 1,
    "period-negate-zero": 0, "period-months-days-time": 0, "zero-period-wrong-kind": 0,
}
TOTAL = sum(WEIGHTS.values())


def count(kind):
    return max(6, round(oracle.count * WEIGHTS[kind] / TOTAL))


# Python values to Lina's printed forms (4.9.4) ------------------------------

def fraction(microsecond):
    """`.5`, `.123456`: trailing zeros trimmed, nothing for zero (4.9.4)."""
    return "." + f"{microsecond:06d}".rstrip("0") if microsecond else ""


def p_time(t):
    return f"{t.hour:02d}:{t.minute:02d}:{t.second:02d}{fraction(t.microsecond)}"


def p_offset(delta):
    """`Z` for a zero offset, else `+HH:MM` (4.9.4)."""
    seconds = int(delta.total_seconds())
    if seconds == 0:
        return "Z"
    sign = "+" if seconds > 0 else "-"
    seconds = abs(seconds)
    text = f"{sign}{seconds // 3600:02d}:{seconds % 3600 // 60:02d}"
    return text + (f":{seconds % 60:02d}" if seconds % 60 else "")


def p_ldt(dt):
    return f"{dt.date().isoformat()}T{p_time(dt.time())}"


def p_dt(dt):
    """A zone-aware datetime as Lina prints a DateTime: its offset, never the region (4.9.4)."""
    return p_ldt(dt.replace(tzinfo=None)) + p_offset(dt.utcoffset())


def p_duration(micros):
    """A duration in Lina's normal form: hours, minutes and seconds, each signed;
    days never appear (`PT26H`, `PT-1H-30M-0.5S`, 4.9.4 and 1.8)."""
    if micros == 0:
        return "PT0S"
    sign = "-" if micros < 0 else ""
    a = abs(micros)
    hours, rest = divmod(a, 3_600_000_000)
    minutes, rest = divmod(rest, 60_000_000)
    seconds, micro = divmod(rest, 1_000_000)
    text = "PT"
    if hours:
        text += f"{sign}{hours}H"
    if minutes:
        text += f"{sign}{minutes}M"
    if seconds or micro:
        text += f"{sign}{seconds}{fraction(micro)}S"
    return text


def p_period(years=0, months=0, days=0, micros=0):
    """A period: date components as they are (P1Y-2M stays), the time part
    normalized as a duration."""
    text = "P" + "".join(f"{n}{u}" for n, u in ((years, "Y"), (months, "M"), (days, "D")) if n)
    if micros:
        return text + p_duration(micros)[1:]
    return text if text != "P" else "P0D"


def lit_period(years=0, months=0, weeks=0, days=0, hours=0, minutes=0, seconds=0):
    """A period in literal or string form, components in order, possibly negative."""
    text = "P" + "".join(f"{n}{u}" for n, u in ((years, "Y"), (months, "M"), (weeks, "W"), (days, "D")) if n)
    time_part = "".join(f"{n}{u}" for n, u in ((hours, "H"), (minutes, "M"), (seconds, "S")) if n)
    return text + ("T" + time_part if time_part else "")


# Calendar rules ---------------------------------------------------------------

def days_in_month(year, month):
    return (date(year + month // 12, month % 12 + 1, 1) - date(year, month, 1)).days


def add_months(d, n):
    """Adds months, clamping the day to the month's length: `|2024-01-31| +
    |P1M|` is `2024-02-29` (dyn.temporal.arith). Years and months of one period
    are added together as months (`|2024-02-29| + |P1Y1M|` is `2025-03-29`),
    then the days (spec silent on the order; this is the ISO calendar's rule)."""
    total = d.year * 12 + d.month - 1 + n
    year, month = divmod(total, 12)
    month += 1
    return d.replace(year=year, month=month, day=min(d.day, days_in_month(year, month)))


def add_date_period(d, years, months, days):
    return add_months(d, 12 * years + months) + timedelta(days=days)


def between(end, start):
    """`Periods::between`: whole months from `start`, then the days left, each
    with the sign of the difference, as the ISO calendar counts them."""
    total = (end.year * 12 + end.month) - (start.year * 12 + start.month)
    days = end.day - start.day
    if total > 0 and days < 0:
        total -= 1
        days = (end - add_months(start, total)).days
    elif total < 0 and days > 0:
        total += 1
        days -= days_in_month(end.year, end.month)
    years = abs(total) // 12 * (1 if total >= 0 else -1)
    return years, total - 12 * years, days


def zone_of(name):
    return UTC if name == "UTC" else ZoneInfo(name)


def resolve(wall, zone):
    """A wall-clock time in a zone: in a gap it moves forward by the gap's
    length; in an overlap the earlier instant, with the offset before the
    change (dyn.temporal.arith; Python's fold=0)."""
    return wall.replace(tzinfo=zone, fold=0).astimezone(UTC).astimezone(zone)


def wall_class(wall, zone):
    first = wall.replace(tzinfo=zone, fold=0).utcoffset()
    second = wall.replace(tzinfo=zone, fold=1).utcoffset()
    return "normal" if first == second else ("overlap" if first > second else "gap")


_transitions = {}


def transitions(name, year):
    """The UTC instants where the offset of zone `name` changes in `year`, with
    the offsets before and after."""
    key = (name, year)
    if key not in _transitions:
        zone, found = ZoneInfo(name), []
        t = datetime(year, 1, 1, tzinfo=UTC)
        before = t.astimezone(zone).utcoffset()
        for _ in range(366):
            nxt = t + timedelta(days=1)
            after = nxt.astimezone(zone).utcoffset()
            if after != before:
                lo, hi = t, nxt
                while hi - lo > timedelta(seconds=1):
                    mid = lo + (hi - lo) / 2
                    if mid.astimezone(zone).utcoffset() == before:
                        lo = mid
                    else:
                        hi = mid
                found.append((hi.replace(microsecond=0), before, after))
                before = after
            t = nxt
        _transitions[key] = found
    return _transitions[key]


# Random inputs ----------------------------------------------------------------

def r_date(lo=1900, hi=2037):
    """A date, often at the end of a month or on 29 February."""
    year = R.randint(lo, hi)
    month = R.randint(1, 12)
    roll = R.random()
    if roll < 0.15:
        leap = [y for y in range(lo, hi + 1) if y % 4 == 0 and (y % 100 or y % 400 == 0)]
        return date(R.choice(leap), 2, R.choice([28, 29]))
    if roll < 0.45:
        return date(year, month, days_in_month(year, month) - R.randint(0, 2))
    return date(year, month, R.randint(1, days_in_month(year, month)))


def r_micro(p_fraction=0.3, ms_only=False):
    if R.random() >= p_fraction:
        return 0
    if ms_only or R.random() < 0.6:
        return R.randint(1, 999) * 1000
    return R.randint(1, 999_999)


def r_time(**kw):
    return time(R.randint(0, 23), R.randint(0, 59), R.randint(0, 59), r_micro(**kw))


def r_ldt(lo=1900, hi=2037, **kw):
    return datetime.combine(r_date(lo, hi), r_time(**kw))


def r_offset():
    return timezone(timedelta(minutes=R.choice(OFFSETS)))


def r_instant(lo=1970, hi=2037, near=0.5, **kw):
    """A UTC instant, often within hours of a DST change."""
    if R.random() < near:
        name = R.choice(DST_ZONES)
        t, _, _ = R.choice(transitions(name, R.randint(max(lo, 1990), hi)))
        return t + timedelta(minutes=R.randint(-240, 240), seconds=R.choice([0, 0, R.randint(0, 59)]),
                             microseconds=r_micro(**kw))
    start = datetime(lo, 1, 1, tzinfo=UTC)
    span = int((datetime(hi, 12, 31, 23, 59, 59, tzinfo=UTC) - start).total_seconds())
    return start + timedelta(seconds=R.randint(0, span), microseconds=r_micro(**kw))


def r_wall_near_change(kind):
    """A zone and a wall-clock time in a gap or an overlap (`kind`), or near one."""
    while True:
        name = R.choice(DST_ZONES)
        zone = ZoneInfo(name)
        t, before, after = R.choice(transitions(name, R.randint(1990, 2037)))
        lo, hi = sorted([(t + before).replace(tzinfo=None), (t + after).replace(tzinfo=None)])
        if kind == "normal":
            wall = (t + before).replace(tzinfo=None) + timedelta(minutes=R.choice([-1, 1]) * R.randint(61, 300))
        else:
            wall = lo + timedelta(minutes=R.randint(0, int((hi - lo).total_seconds()) // 60 - 1), seconds=R.randint(0, 59))
        if wall_class(wall, zone) == kind:
            return name, zone, wall


def lit_dt(dt):
    """A DateTime literal or text for an aware datetime, with its offset."""
    return p_ldt(dt.replace(tzinfo=None)) + p_offset(dt.utcoffset())


def lit_utc(instant):
    return p_ldt(instant.astimezone(UTC).replace(tzinfo=None)) + "Z"


def zoned_expr(instant, name):
    """A Lina expression for `instant` in zone `name`."""
    return f"(|{lit_utc(instant)}| >> \"{name}\")"


def pick_zone_or_offset():
    if R.random() < 0.65:
        name = R.choice(ZONES)
        return f'"{name}"', zone_of(name)
    off = r_offset()
    text = p_offset(off.utcoffset(None)).replace("Z", "+00:00")
    return R.choice([f'"{text}"', f"|{text}|"]), off


# Cases ------------------------------------------------------------------------

cases = []  # (kind, expression, operands, expected)


def case(kind, expression, expected, operands=None):
    cases.append((kind, expression, operands, expected))


def gen_date_arith():
    for _ in range(count("date-add-days")):
        d, n = r_date(), R.randint(-900, 900) or 1
        p = f"P{n}D" if R.random() < 0.8 or n % 7 else f"P{n // 7}W"
        case("date-add-days", "(__V__.d as Date) + (__V__.p as Period)", (d + timedelta(days=n)).isoformat(),
             {"d": d.isoformat(), "p": p})
    for _ in range(count("date-sub-days")):
        d, n = r_date(), R.randint(-900, 900) or 1
        case("date-sub-days", "(__V__.d as Date) - (__V__.p as Period)", (d - timedelta(days=n)).isoformat(),
             {"d": d.isoformat(), "p": f"P{n}D"})
    for _ in range(count("date-add-months")):
        d, n = r_date(1902, 2035), R.randint(-30, 30) or 1
        form = R.random()
        if form < 0.5:
            expr = f"|{d}| + |P{n}M|"
        elif form < 0.75:
            expr = f"|{d}| + Periods::months({n})"
        else:
            expr = f"|{d}| - |P{-n}M|"
        case("date-add-months", expr, add_months(d, n).isoformat())
    for _ in range(count("date-add-years")):
        d, n = r_date(1910, 2027), R.randint(-10, 10) or 1
        expr = f"|{d}| + |P{n}Y|" if R.random() < 0.7 else f"|{d}| + Periods::years({n})"
        case("date-add-years", expr, add_months(d, 12 * n).isoformat())
    for kind in ("date-add-mixed", "date-sub-mixed"):
        for _ in range(count(kind)):
            d = r_date(1905, 2030)
            y, m, dd = R.randint(-3, 3), R.randint(-14, 14), R.randint(-40, 40)
            if not (y or m or dd):
                m = 1
            if kind == "date-add-mixed":
                expr, expected = f"|{d}| + |{lit_period(y, m, 0, dd)}|", add_date_period(d, y, m, dd)
            else:
                # `d - p` is `d + -p` (dyn.temporal.arith): the negated months first, then the days.
                expr, expected = f"|{d}| - |{lit_period(y, m, 0, dd)}|", add_date_period(d, -y, -m, -dd)
            case(kind, expr, expected.isoformat())
    for _ in range(count("date-diff")):
        a, b = r_date(), r_date()
        if R.random() < 0.3:
            b = a + timedelta(days=R.randint(-40, 40))
        case("date-diff", f"|{a}| - |{b}|", p_period(days=(a - b).days))
    for _ in range(count("days-between")):
        a, b = r_date(), r_date()
        case("days-between", f"daysBetween(|{a}|, |{b}|)", (b - a).days)
    for _ in range(count("period-between")):
        a = r_date(1905, 2035)
        b = a + timedelta(days=R.randint(-800, 800)) if R.random() < 0.7 else r_date(1905, 2035)
        y, m, dd = between(a, b)
        case("period-between", f"Periods::between(|{a}|, |{b}|)", p_period(y, m, dd))


def gen_datetime_arith():
    for _ in range(count("ldt-add")):
        t = r_ldt(1905, 2030)
        y, mo, d = R.choice([0, 0, R.randint(-2, 2)]), R.choice([0, R.randint(-14, 14)]), R.choice([0, R.randint(-40, 40)])
        h, mi, s = R.randint(-50, 50), R.choice([0, R.randint(-90, 90)]), R.choice([0, R.randint(-90, 90)])
        if y == mo == d == 0 and R.random() < 0.5:
            mo = R.randint(1, 5)
        if not (h or mi or s):
            h = 1
        # A period with date and time parts adds its date part, then its time
        # part (dyn.temporal.arith); days next to a time part are 24 hours (1.8),
        # which is the same thing for a LocalDateTime.
        expected = datetime.combine(add_date_period(t.date(), y, mo, d), t.time()) + timedelta(hours=h, minutes=mi, seconds=s)
        case("ldt-add", f"|{p_ldt(t)}| + |{lit_period(y, mo, 0, d, h, mi, s)}|", p_ldt(expected))
    for _ in range(count("ldt-diff")):
        a = r_ldt()
        b = a + timedelta(seconds=R.randint(-10**7, 10**7), microseconds=r_micro()) if R.random() < 0.7 else r_ldt()
        case("ldt-diff", f"|{p_ldt(a)}| - |{p_ldt(b)}|", p_duration((a - b) // timedelta(microseconds=1)))
    for _ in range(count("datetime-diff")):
        a = r_instant(1900, 2037, near=0)
        b = a + timedelta(seconds=R.randint(-10**6, 10**6), microseconds=r_micro()) if R.random() < 0.7 else r_instant(1900, 2037, near=0)
        oa, ob = r_offset(), r_offset()
        expr = f"|{lit_dt(a.astimezone(oa))}| - |{lit_dt(b.astimezone(ob))}|"
        if R.random() < 0.3:
            a, b = r_instant(), r_instant()
            expr = f"{zoned_expr(a, R.choice(ZONES))} - {zoned_expr(b, R.choice(ZONES))}"
        case("datetime-diff", expr, p_duration((a - b) // timedelta(microseconds=1)))
    for _ in range(count("between-units")):
        a = r_instant()
        b = a + timedelta(seconds=R.randint(-400000, 400000), microseconds=r_micro())
        fn, unit = R.choice([("hoursBetween", 3600), ("minutesBetween", 60), ("secondsBetween", 1)])
        micros = (b - a) // timedelta(microseconds=1)
        whole = abs(micros) // (unit * 1_000_000) * (1 if micros >= 0 else -1)  # whole units, toward zero
        case("between-units", f"{fn}({zoned_expr(a, R.choice(ZONES))}, {zoned_expr(b, R.choice(ZONES))})", whole)
    for _ in range(count("add-units")):
        fn = R.choice(["addDays", "addHours", "addMinutes", "addSeconds"])
        n = R.randint(-5000, 5000)
        if fn == "addDays" and R.random() < 0.4:
            d = r_date()
            case("add-units", f"addDays(|{d}|, {n})", (d + timedelta(days=n)).isoformat())
            continue
        t = r_ldt(1905, 2030)
        delta = {"addDays": timedelta(days=n), "addHours": timedelta(hours=n),
                 "addMinutes": timedelta(minutes=n), "addSeconds": timedelta(seconds=n)}[fn]
        case("add-units", f"{fn}(|{p_ldt(t)}|, {n})", p_ldt(t + delta))


def gen_zones():
    for _ in range(count("zone-shift")):
        instant = r_instant(near=0.6)
        target, zone = pick_zone_or_offset()
        source = r_offset()
        literal = f"|{lit_dt(instant.astimezone(source))}|"
        roll = R.random()
        if roll < 0.2:
            expr = f"withOffset({literal}, {target})"  # as `>>` does (lina::Prelude::withOffset)
        elif roll < 0.4 and target.startswith('"'):
            expr = f"{literal} >> ({target} as TimeZone)"
        else:
            expr = f"{literal} >> {target}"
        case("zone-shift", expr, p_dt(instant.astimezone(zone)))
    for _ in range(count("zone-shift-local")):
        # A LocalDateTime is treated as UTC first (dyn.temporal.shift).
        instant = r_instant(near=0.5)
        target, zone = pick_zone_or_offset()
        case("zone-shift-local", f"|{p_ldt(instant.replace(tzinfo=None))}| >> {target}", p_dt(instant.astimezone(zone)))
    for kind in ("zone-local", "zone-gap", "zone-overlap"):
        for _ in range(count(kind)):
            if kind == "zone-local" and R.random() < 0.5:
                name = R.choice(ZONES)
                zone, wall = zone_of(name), r_instant(near=0).replace(tzinfo=None)
                if name != "UTC" and wall_class(wall, zone) != "normal":
                    continue
            else:
                name, zone, wall = r_wall_near_change({"zone-local": "normal", "zone-gap": "gap", "zone-overlap": "overlap"}[kind])
            if R.random() < 0.6:
                expr = f'|{p_ldt(wall)}| ++ ("{name}" as TimeZone)'
            else:
                expr = (f"Dates::dateTime({{year: {wall.year}, month: {wall.month}, day: {wall.day}, hour: {wall.hour}, "
                        f'minutes: {wall.minute}, seconds: {wall.second}{fraction(wall.microsecond)}, timeZone: "{name}" as TimeZone}})')
            case(kind, expr, p_dt(resolve(wall, zone)))
    for _ in range(count("zoned-add-date-period")):
        # A date period keeps the wall-clock time; a result in a gap moves
        # forward, and one in an overlap (its own kind, zoned-add-overlap)
        # takes the earlier offset, as the same wall-clock time built from
        # parts does (dyn.temporal.arith).
        name, zone, target = r_wall_near_change(R.choice(["gap", "overlap", "normal"]))
        months, days = (R.randint(-3, 3), 0) if R.random() < 0.3 else (0, R.randint(-40, 40))
        start_wall = datetime.combine(add_date_period(target.date(), 0, -months, -days), target.time())
        start = resolve(start_wall, zone)
        wall = datetime.combine(add_date_period(start.replace(tzinfo=None).date(), 0, months, days), start.time())
        period = lit_period(0, months, 0, days) if months or days else "P0D"
        kind = "zoned-add-overlap" if wall_class(wall, zone) == "overlap" else "zoned-add-date-period"
        case(kind, f"{zoned_expr(start, name)} + |{period}|", p_dt(resolve(wall, zone)))
    for _ in range(count("zoned-add-duration")):
        # A duration adds exact time (dyn.temporal.arith).
        start = r_instant(near=0.8)
        name = R.choice(DST_ZONES)
        h, mi = R.randint(-30, 30), R.randint(-90, 90)
        if not (h or mi):
            h = 1
        case("zoned-add-duration", f"{zoned_expr(start, name)} + |{lit_period(hours=h, minutes=mi)}|",
             p_dt((start + timedelta(hours=h, minutes=mi)).astimezone(ZoneInfo(name))))


OPS = {"==": lambda a, b: a == b, "!=": lambda a, b: a != b, "<": lambda a, b: a < b,
       "<=": lambda a, b: a <= b, ">": lambda a, b: a > b, ">=": lambda a, b: a >= b}


def gen_compare():
    for _ in range(count("compare-instant")):
        a = r_instant(1900, 2037, near=0)
        b = R.choice([a, a, a + timedelta(seconds=R.choice([-1, 1, -3600, 3600, R.randint(-10**5, 10**5)]))])
        op = R.choice(list(OPS))
        left = f"|{lit_dt(a.astimezone(r_offset()))}|"
        right = zoned_expr(b, R.choice(ZONES)) if b.year >= 1970 and R.random() < 0.4 else f"|{lit_dt(b.astimezone(r_offset()))}|"
        case("compare-instant", f"{left} {op} {right}", OPS[op](a, b))
    for _ in range(count("compare-date-datetime")):
        # A Date counts as its start of day in UTC; it never equals a DateTime (dyn.ordering, dyn.equality.rules).
        d = r_date()
        start = datetime.combine(d, time(), UTC)
        b = start + timedelta(seconds=R.choice([0, 0, -1, 1, R.randint(-86400 * 2, 86400 * 2)]))
        op = R.choice(list(OPS))
        expected = (op == "!=") if op in ("==", "!=") else OPS[op](start, b)
        case("compare-date-datetime", f"|{d}| {op} |{lit_dt(b.astimezone(r_offset()))}|", expected)
    for _ in range(count("compare-local")):
        op = R.choice(list(OPS))
        which = R.random()
        if which < 0.35:
            a = r_date()
            b = R.choice([a, a + timedelta(days=R.randint(-3, 3)), r_date()])
            la, lb = str(a), str(b)
        elif which < 0.7:
            a = r_ldt()
            b = R.choice([a, a + timedelta(seconds=R.randint(-100, 100)), r_ldt()])
            la, lb = p_ldt(a), p_ldt(b)
        else:
            a = datetime.combine(date(2000, 1, 1), r_time())
            b = R.choice([a, a + timedelta(seconds=R.randint(-100, 100)), datetime.combine(date(2000, 1, 1), r_time())])
            if b.date() != a.date():
                b = a
            la, lb = p_time(a.time()), p_time(b.time())
        case("compare-local", f"|{la}| {op} |{lb}|", OPS[op](a, b))
    for kind in ("compare-time", "compare-time-wrap"):
        for _ in range(count(kind)):
            # Times compare by time of day in UTC, wrapping at midnight
            # (dyn.ordering, dyn.equality.rules): `01:00+02:00` is 23:00 UTC.
            while True:
                ta, tb = r_time(), r_time()
                oa, ob = r_offset(), r_offset()
                if R.random() < 0.4:  # the same time of day in UTC, written with other offsets
                    tb = (datetime.combine(date(2000, 1, 2), ta) - oa.utcoffset(None) + ob.utcoffset(None)).time()
                ua = (datetime.combine(date(2000, 1, 2), ta) - oa.utcoffset(None))
                ub = (datetime.combine(date(2000, 1, 2), tb) - ob.utcoffset(None))
                wraps = ua.day != 2 or ub.day != 2
                if wraps == (kind == "compare-time-wrap"):
                    break
            op = R.choice(list(OPS))
            a, b = ua.time(), ub.time()
            case(kind, f"|{p_time(ta)}{p_offset(oa.utcoffset(None))}| {op} |{p_time(tb)}{p_offset(ob.utcoffset(None))}|", OPS[op](a, b))


def gen_parts():
    fields = {"year": lambda t: t.year, "month": lambda t: t.month, "day": lambda t: t.day,
              "hour": lambda t: t.hour, "minutes": lambda t: t.minute, "seconds": lambda t: t.second,
              "nanoseconds": lambda t: t.microsecond * 1000, "dayOfWeek": lambda t: t.isoweekday(),
              "dayOfYear": lambda t: t.timetuple().tm_yday, "quarter": lambda t: (t.month - 1) // 3 + 1}
    for _ in range(count("parts-zoned")):
        # Fields of a DateTime are those of its local time in its zone (dyn.temporal.types).
        instant = r_instant(near=0.4)
        name = R.choice(ZONES)
        field = R.choice(list(fields))
        local = instant.astimezone(zone_of(name))
        if R.random() < 0.5:
            expr = f"{zoned_expr(instant, name)}.{field}"
        else:
            off = r_offset()
            local = instant.astimezone(off)
            expr = f"|{lit_dt(local)}|.{field}"
        case("parts-zoned", expr, fields[field](local))
    for _ in range(count("timezone-field")):
        # A DateTime keeps the zone it was shifted into, and `.timezone` gives
        # it: a region's id, or an offset (dyn.temporal.types).
        instant = r_instant(near=0.4)
        if R.random() < 0.6:
            name = R.choice(ZONES)
            expr, expected = zoned_expr(instant + timedelta(days=R.randint(0, 200)), name), name
            if R.random() < 0.5:
                expr = f"({expr} + |P{R.randint(1, 11)}M|)"
        else:
            off = r_offset()
            expr, expected = f"|{lit_dt(instant.astimezone(off))}|", p_offset(off.utcoffset(None))
        case("timezone-field", f"{expr}.timezone", expected)
    for _ in range(count("day-of-week")):
        d = r_date()
        expr = R.choice([f"dayOfWeek(|{d}|)", f"|{d}|.dayOfWeek", f"dayOfWeek(|{d}T12:00:00|)"])
        case("day-of-week", expr, d.isoweekday())  # Monday is 1 (dyn.temporal.types)
    for _ in range(count("day-of-year")):
        d = r_date()
        case("day-of-year", R.choice([f"dayOfYear(|{d}|)", f"|{d}|.dayOfYear"]), d.timetuple().tm_yday)
    for _ in range(count("days-in-month")):
        d = r_date()
        case("days-in-month", f"daysInMonth(|{d}|)", days_in_month(d.year, d.month))
    for _ in range(count("leap-year")):
        d = date(R.choice([1900, 2000, R.randint(1900, 2037)]), R.randint(1, 12), 1)
        leap = d.year % 4 == 0 and (d.year % 100 != 0 or d.year % 400 == 0)
        case("leap-year", R.choice([f"isLeapYear(|{d}|)", f"isLeapYear(|{d}T00:00:00|)"]), leap)
    for _ in range(count("quarter")):
        d = r_date()
        case("quarter", R.choice([f"quarter(|{d}|)", f"|{d}|.quarter"]), (d.month - 1) // 3 + 1)
    for _ in range(count("iso-week-derived")):
        # Lina has no ISO week function; the ISO week follows from dayOfWeek and
        # dayOfYear: the week's Thursday decides its year and number.
        d = r_date() if R.random() < 0.5 else date(R.randint(1901, 2036), R.choice([1, 12]), R.choice([1, 2, 3, 4, 28, 29, 30, 31]))
        iso = d.isocalendar()
        expr = (f"do {{ var t = |{d}| + |P1D| * (4 - dayOfWeek(|{d}|)) --- "
                f"[t.year, floor((dayOfYear(t) - 1) / 7) + 1] }}")
        case("iso-week-derived", expr, [iso[0], iso[1]])
    for _ in range(count("end-of")):
        d = r_date()
        roll = R.random()
        last = date(d.year, d.month, days_in_month(d.year, d.month))
        if roll < 0.3:
            case("end-of", f"atEndOfMonth(|{d}|)", last.isoformat())
        elif roll < 0.5:
            case("end-of", f"atEndOfYear(|{d}|)", date(d.year, 12, 31).isoformat())
        elif roll < 0.7:
            t = datetime.combine(d, r_time())
            fn, target = R.choice([("atEndOfMonth", datetime.combine(last, time(23, 59, 59))),
                                   ("atEndOfDay", datetime.combine(d, time(23, 59, 59))),
                                   ("atEndOfHour", t.replace(minute=59, second=59, microsecond=0))])
            case("end-of", f"{fn}(|{p_ldt(t)}|)", p_ldt(target))
        else:
            # Date-times keep their zone: the end is 23:59:59 local, with that day's offset.
            instant = r_instant(near=0)
            name = R.choice(ZONES)
            local = instant.astimezone(zone_of(name))
            ld = local.date()
            fn, wall = R.choice([("atEndOfMonth", datetime.combine(date(ld.year, ld.month, days_in_month(ld.year, ld.month)), time(23, 59, 59))),
                                 ("atEndOfYear", datetime.combine(date(ld.year, 12, 31), time(23, 59, 59))),
                                 ("atEndOfDay", datetime.combine(ld, time(23, 59, 59)))])
            case("end-of", f"{fn}({zoned_expr(instant, name)})", p_dt(resolve(wall, zone_of(name))))
    for _ in range(count("beginning-of")):
        roll = R.random()
        if roll < 0.4:
            d = r_date()
            fn, target = R.choice([("atBeginningOfMonth", d.replace(day=1)), ("atBeginningOfYear", d.replace(month=1, day=1))])
            case("beginning-of", f"Dates::{fn}(|{d}|)", target.isoformat())
        elif roll < 0.7:
            t = r_ldt()
            fn, target = R.choice([("atBeginningOfMonth", datetime.combine(t.date().replace(day=1), time())),
                                   ("atBeginningOfYear", datetime.combine(t.date().replace(month=1, day=1), time())),
                                   ("atBeginningOfDay", datetime.combine(t.date(), time())),
                                   ("atBeginningOfHour", t.replace(minute=0, second=0, microsecond=0))])
            case("beginning-of", f"Dates::{fn}(|{p_ldt(t)}|)", p_ldt(target))
        else:
            instant = r_instant(near=0.3)
            name = R.choice(ZONES)
            local = instant.astimezone(zone_of(name)).replace(tzinfo=None)
            fn, wall = R.choice([("atBeginningOfMonth", datetime.combine(local.date().replace(day=1), time())),
                                 ("atBeginningOfDay", datetime.combine(local.date(), time())),
                                 ("atBeginningOfYear", datetime.combine(local.date().replace(month=1, day=1), time()))])
            case("beginning-of", f"Dates::{fn}({zoned_expr(instant, name)})", p_dt(resolve(wall, zone_of(name))))
    for _ in range(count("week-bounds")):
        # Weeks run from Sunday to Saturday (lina::core::Dates::atBeginningOfWeek, atEndOfWeek).
        d = r_date()
        sunday = d - timedelta(days=d.isoweekday() % 7)
        saturday = sunday + timedelta(days=6)
        if R.random() < 0.6:
            fn, target = R.choice([("Dates::atBeginningOfWeek", sunday), ("atEndOfWeek", saturday)])
            case("week-bounds", f"{fn}(|{d}|)", target.isoformat())
        else:
            t = datetime.combine(d, r_time())
            fn, target = R.choice([("Dates::atBeginningOfWeek", datetime.combine(sunday, time())),
                                   ("atEndOfWeek", datetime.combine(saturday, time(23, 59, 59)))])
            case("week-bounds", f"{fn}(|{p_ldt(t)}|)", p_ldt(target))


EPOCH = datetime(1970, 1, 1, tzinfo=UTC)


def gen_epoch():
    for _ in range(count("epoch-to")):
        instant = r_instant(1900, 2037, near=0, p_fraction=0)
        seconds = int((instant - EPOCH).total_seconds())
        literal = f"|{lit_dt(instant.astimezone(r_offset()))}|"
        if R.random() < 0.5:
            case("epoch-to", R.choice([f"{literal} as Number", f'{literal} as Number {{unit: "seconds"}}']), seconds)
        else:
            millis = seconds * 1000 + R.choice([0, R.randint(1, 999)]) if seconds >= 0 else seconds * 1000
            instant = EPOCH + timedelta(milliseconds=millis)
            literal = f"|{lit_dt(instant.astimezone(r_offset()))}|"
            case("epoch-to", R.choice([f'{literal} as Number {{unit: "milliseconds"}}',
                                       f'Coercions::toNumber({literal}, "milliseconds")']), millis)
    for _ in range(count("epoch-to-negative-fraction")):
        # Before 1970 a fraction of a second rounds toward negative infinity,
        # to the second that contains the instant (dyn.coercion.table).
        micros = -R.randint(1, 10**9) * 1_000_000 - R.randint(1, 999) * 1000
        instant = EPOCH + timedelta(microseconds=micros)
        if R.random() < 0.5:
            case("epoch-to-negative-fraction", f"|{lit_utc(instant)}| as Number", micros // 1_000_000)
        else:
            case("epoch-to-negative-fraction", f'|{lit_utc(instant)}| as Number {{unit: "milliseconds"}}', micros // 1000)
    lo, hi = int((datetime(1900, 1, 1, tzinfo=UTC) - EPOCH).total_seconds()), int((datetime(2037, 12, 31, tzinfo=UTC) - EPOCH).total_seconds())
    for _ in range(count("epoch-from")):
        n = R.randint(lo, hi)
        if R.random() < 0.5:
            expr = R.choice(["(__V__ as Number) as DateTime", "Coercions::toDateTime(__V__ as Number)"])
            case("epoch-from", expr, lit_utc(EPOCH + timedelta(seconds=n)), str(n))
        else:
            ms = n * 1000 + R.randint(0, 999)
            expr = R.choice(['(__V__ as Number) as DateTime {unit: "milliseconds"}',
                             'Coercions::toDateTime(__V__ as Number, "milliseconds")'])
            case("epoch-from", expr, lit_utc(EPOCH + timedelta(milliseconds=ms)), str(ms))
    for _ in range(count("epoch-from-fraction")):
        # Fractional seconds are dropped (dyn.coercion.table): toward zero.
        whole, frac = R.randint(lo, hi), R.randint(1, 999)
        text = f"{whole}.{frac:03d}" if whole >= 0 else f"-{abs(whole)}.{frac:03d}"
        case("epoch-from-fraction", "(__V__ as Number) as DateTime", lit_utc(EPOCH + timedelta(seconds=whole)), text)


# Patterns: the letters dyn.coercion.explicit documents ---------------------

def fmt_token(token, t, zone_name=None):
    """The text of one pattern token for a datetime `t` (naive or aware)."""
    if token == "yyyy":
        return f"{t.year:04d}"
    if token == "yy":
        return f"{t.year % 100:02d}"
    if token in ("MM", "dd", "HH", "mm", "ss"):
        value = {"MM": t.month, "dd": t.day, "HH": t.hour, "mm": t.minute, "ss": t.second}[token]
        return f"{value:02d}"
    if token == "M":
        return str(t.month)
    if token == "d":
        return str(t.day)
    if token == "kk":  # hours 1 to 24, 24 at midnight (dyn.coercion.explicit)
        return f"{t.hour or 24:02d}"
    if token == "SSS":
        return f"{t.microsecond // 1000:03d}"
    if token == "XXX":  # a zero offset as `Z` (dyn.coercion.explicit)
        return p_offset(t.utcoffset())
    if token == "Z":  # `+0100`, as in the example of Coercions::toDateTimeOrNull
        s = int(t.utcoffset().total_seconds())
        return f"{'+' if s >= 0 else '-'}{abs(s) // 3600:02d}{abs(s) % 3600 // 60:02d}"
    if token == "VV":
        return zone_name
    if token.startswith("'"):
        inner = token[1:-1]
        return "'" if inner == "" else inner.replace("''", "'")
    return token


def date_tokens(two_digit=False):
    year = "yy" if two_digit else "yyyy"
    month, day = R.choice(["MM", "M"]), R.choice(["dd", "d"])
    sep = R.choice(["-", ".", "/", " "])
    order = R.choice([[year, month, day], [day, month, year], [month, day, year]])
    return [order[0], sep, order[1], sep, order[2]]


def time_tokens(seconds=None, kk=False):
    tokens = ["kk" if kk else "HH", ":", "mm"]
    if seconds if seconds is not None else R.random() < 0.7:
        tokens += [":", "ss"]
        if R.random() < 0.4:
            tokens += [".", "SSS"]
    return tokens


def joiner():
    return R.choice([[" "], ["'T'"], [" ", "'at'", " "], [", "], ["''"]])


def sunday_week(d):
    """The week-based year and week of `d` with weeks from Sunday and week 1
    the one holding 1 January."""
    def start(year):
        first = date(year, 1, 1)
        return first - timedelta(days=first.isoweekday() % 7)
    year = d.year + 1 if d >= start(d.year + 1) else d.year
    return year, (d - start(year)).days // 7 + 1


def render(tokens, t, zone_name=None):
    if not isinstance(t, datetime):
        t = datetime.combine(t, time())
    return "".join(fmt_token(tok, t, zone_name) for tok in tokens)


def pattern(tokens):
    return "".join(tokens)


def gen_formats():
    for _ in range(count("format-date")):
        d = r_date()
        tokens = date_tokens(two_digit=R.random() < 0.2)
        p = pattern(tokens)
        expr = R.choice([f'|{d}| as String {{format: "{p}"}}', f'formatDate(|{d}|, "{p}")',
                         f'Coercions::toString(|{d}|, "{p}")'])
        case("format-date", expr, render(tokens, d))
    for _ in range(count("format-week")):
        # `ww` and `YYYY` follow the locale's weeks (dyn.coercion.explicit):
        # without a region, weeks start on Sunday and week 1 holds 1 January,
        # which is not ISO 8601; `de-DE` gives ISO weeks.
        d = r_date(1901, 2036) if R.random() < 0.5 else date(R.randint(1901, 2036), R.choice([1, 12]), R.choice([1, 2, 3, 4, 5, 6, 7, 25, 26, 27, 28, 29, 30, 31]))
        if R.random() < 0.6:
            year, week = sunday_week(d)
            expr = f'|{d}| as String {{format: "YYYY-ww"}}'
        else:
            year, week, _ = d.isocalendar()
            expr = f'|{d}| as String {{format: "YYYY-ww", locale: "de-DE"}}'
        case("format-week", expr, f"{year:04d}-{week:02d}")
    for _ in range(count("format-local-date-time")):
        t = r_ldt(ms_only=True)
        tokens = date_tokens() + joiner() + time_tokens(kk=R.random() < 0.2)
        if R.random() < 0.2:
            tokens = time_tokens() + [" "] + date_tokens()
        p = pattern(tokens)
        expr = R.choice([f'|{p_ldt(t)}| as String {{format: "{p}"}}', f'formatDate(|{p_ldt(t)}|, "{p}")'])
        case("format-local-date-time", expr, render(tokens, t))
    for _ in range(count("format-date-time")):
        instant = r_instant(1900, 2037, near=0.2, ms_only=True)
        if instant.year >= 1970 and R.random() < 0.4:
            name = R.choice(ZONES)
            t, source = instant.astimezone(zone_of(name)), zoned_expr(instant, name)
        else:
            t = instant.astimezone(r_offset())
            source = f"|{lit_dt(t)}|"
        tokens = date_tokens() + joiner() + time_tokens() + [R.choice(["", " "]), R.choice(["XXX", "Z"])]
        case("format-date-time", f'{source} as String {{format: "{pattern(tokens)}"}}', render(tokens, t))
    for _ in range(count("format-time")):
        tt = r_time(ms_only=True)
        off = r_offset()
        t = datetime.combine(date(2000, 1, 1), tt, off)
        tokens = time_tokens() + R.choice([[], ["XXX"], [" ", "Z"]])
        zoned = tokens[-1] in ("XXX", "Z")
        literal = f"|{p_time(tt)}{p_offset(off.utcoffset(None))}|" if zoned else f"|{p_time(tt)}|"
        case("format-time", f'{literal} as String {{format: "{pattern(tokens)}"}}', render(tokens, t))
    for _ in range(count("format-zone-id")):
        instant = r_instant(near=0.3, ms_only=True)
        name = R.choice(ZONES[1:])
        t = instant.astimezone(ZoneInfo(name))
        tokens = date_tokens() + [" "] + time_tokens() + [" ", "VV"]
        case("format-zone-id", f'{zoned_expr(instant, name)} as String {{format: "{pattern(tokens)}"}}', render(tokens, t, name))


def gen_parsing():
    def parse_expr(type_name, text_var, p):
        if R.random() < 0.7:
            return f'({text_var} as {type_name} {{format: "{p}"}}) as String'
        return f'Coercions::to{type_name}({text_var}, "{p}") as String'

    for _ in range(count("parse-date")):
        d = r_date()
        tokens = date_tokens()
        case("parse-date", parse_expr("Date", "__V__", pattern(tokens)), d.isoformat(), render(tokens, d))
    for _ in range(count("parse-two-digit-year")):
        # `yy` reads as 2000 to 2099 (dyn.coercion.explicit).
        d = r_date(2000, 2037)
        tokens = date_tokens(two_digit=True)
        case("parse-two-digit-year", parse_expr("Date", "__V__", pattern(tokens)), d.isoformat(), render(tokens, d))
    for _ in range(count("parse-local-date-time")):
        t = r_ldt(ms_only=True)
        tokens = date_tokens() + joiner() + time_tokens(seconds=True)
        if "SSS" not in tokens:
            t = t.replace(microsecond=0)
        case("parse-local-date-time", parse_expr("LocalDateTime", "__V__", pattern(tokens)), p_ldt(t), render(tokens, t))
    for _ in range(count("parse-kk")):
        # `kk` counts hours 1 to 24, where 24 is midnight (dyn.coercion.explicit).
        t = r_ldt().replace(second=0, microsecond=0)
        if R.random() < 0.5:
            t = t.replace(hour=0)
        tokens = date_tokens() + [" "] + time_tokens(seconds=False, kk=True)
        case("parse-kk", parse_expr("LocalDateTime", "__V__", pattern(tokens)), p_ldt(t), render(tokens, t))
    for _ in range(count("parse-date-time")):
        t = r_instant(1900, 2037, near=0, ms_only=True).astimezone(r_offset())
        tokens = date_tokens() + joiner() + time_tokens(seconds=True) + [R.choice(["", " "]), R.choice(["XXX", "Z"])]
        if "SSS" not in tokens:
            t = t.replace(microsecond=0)
        case("parse-date-time", parse_expr("DateTime", "__V__", pattern(tokens)), p_dt(t), render(tokens, t))
    for _ in range(count("parse-zone-id")):
        name = R.choice(ZONES[1:])
        zone = ZoneInfo(name)
        t = r_instant(near=0).astimezone(zone).replace(microsecond=0)
        if wall_class(t.replace(tzinfo=None), zone) != "normal":
            continue
        tokens = date_tokens() + [" "] + time_tokens(seconds=True) + [" ", "VV"]
        if "SSS" in tokens:
            tokens = tokens[:-4] + tokens[-2:]
        case("parse-zone-id", f'(__V__ as DateTime {{format: "{pattern(tokens)}"}}) as String', p_dt(t), render(tokens, t, name))
    for _ in range(count("parse-time")):
        tt = r_time(p_fraction=0)
        off = r_offset()
        t = datetime.combine(date(2000, 1, 1), tt, off)
        tokens = time_tokens(seconds=True) + [R.choice(["XXX", "Z"])]
        if "SSS" in tokens:
            tokens = ["HH", ":", "mm", ":", "ss", tokens[-1]]
        if R.random() < 0.5:
            case("parse-time", f'(__V__ as Time {{format: "{pattern(tokens)}"}}) as String',
                 p_time(tt) + p_offset(off.utcoffset(None)), render(tokens, t))
        else:
            tokens = tokens[:-1]
            case("parse-time", f'(__V__ as LocalTime {{format: "{pattern(tokens)}"}}) as String', p_time(tt), render(tokens, t))
    # Strict parsing: every field in range, the whole text matched (dyn.coercion.explicit).
    for _ in range(count("parse-invalid-day")):
        year, month = R.randint(1900, 2037), R.randint(1, 12)
        if days_in_month(year, month) == 31 or R.random() < 0.2:
            day = 32
        else:
            day = R.randint(days_in_month(year, month) + 1, 31)
        if R.random() < 0.3:
            month, day = R.choice([13, 0]), R.randint(1, 28)
        text = f"{day:02d}.{month:02d}.{year}"
        case("parse-invalid-day", R.choice(['__V__ as Date {format: "dd.MM.yyyy"}', 'Coercions::toDate(__V__, "dd.MM.yyyy")']), FAIL, text)
    for _ in range(count("parse-invalid-hour")):
        d = r_date()
        if R.random() < 0.6:
            text, p = f"{d} {R.choice([24, 25, 31])}:{R.randint(0, 59):02d}", "yyyy-MM-dd HH:mm"
        elif R.random() < 0.5:
            text, p = f"{d} 00:{R.randint(0, 59):02d}", "yyyy-MM-dd kk:mm"
        else:
            text, p = f"{d} {R.randint(0, 23):02d}:{R.choice([60, 61, 99])}", "yyyy-MM-dd HH:mm"
        case("parse-invalid-hour", f'__V__ as LocalDateTime {{format: "{p}"}}', FAIL, text)
    for _ in range(count("parse-invalid-text")):
        d = r_date()
        roll = R.random()
        if roll < 0.25:
            text, p, t = f"{d}x", "yyyy-MM-dd", "Date"
        elif roll < 0.45:
            text, p, t = f" {d}", "yyyy-MM-dd", "Date"
        elif roll < 0.6:
            text, p, t = f"{d} 10:20", "yyyy-MM-dd HH:mm:ss", "LocalDateTime"
        elif roll < 0.75:
            text, p, t = f"{d} 10:20:30.{R.randint(1, 99)}", "yyyy-MM-dd HH:mm:ss.SSS", "LocalDateTime"
        elif roll < 0.9:
            text, p, t = f"{d.day:02d}/{d.month:02d}", "dd/MM/yyyy", "Date"
        else:
            text, p, t = f"{d} 10:20", "yyyy-MM-dd HH:mm", "DateTime"  # no zone in the pattern
        case("parse-invalid-text", f'__V__ as {t} {{format: "{p}"}}', FAIL, text)


def gen_iso():
    for _ in range(count("iso-parse")):
        roll = R.random()
        if roll < 0.2:
            d = r_date()
            case("iso-parse", "(__V__ as Date) as String", d.isoformat(), d.isoformat())
        elif roll < 0.4:
            t = r_ldt()
            text = p_ldt(t) if t.second or t.microsecond or R.random() < 0.5 else p_ldt(t)[:16]
            case("iso-parse", "(__V__ as LocalDateTime) as String", p_ldt(t), text)
        elif roll < 0.7:
            t = r_instant(1900, 2037, near=0)
            off = r_offset()
            local = t.astimezone(off)
            written = p_offset(off.utcoffset(None))
            if written == "Z":
                # `+00:00` and `-00:00` print as Z (4.9.4); no offset gets Z (dyn.coercion.table).
                written = R.choice(["Z", "+00:00", "-00:00", ""])
            text = p_ldt(local.replace(tzinfo=None)) + written
            case("iso-parse", "(__V__ as DateTime) as String", p_dt(local), text)
        elif roll < 0.85:
            tt, off = r_time(), r_offset()
            written = p_offset(off.utcoffset(None))
            text = p_time(tt) + (written if written != "Z" or R.random() < 0.5 else "")
            case("iso-parse", "(__V__ as Time) as String", p_time(tt) + written, text)
        else:
            tt = r_time()
            case("iso-parse", "(__V__ as LocalTime) as String", p_time(tt), p_time(tt))
    bad = [
        lambda: (f"{R.randint(1900, 2037)}-{R.choice([0, 13, 14, 99]):02d}-15", "Date"),
        lambda: (f"{R.choice([1900, 1999, 2023, 2025, 2031])}-02-29", "Date"),
        lambda: (f"{R.randint(1900, 2037)}-{R.choice([4, 6, 9, 11]):02d}-31", "Date"),
        lambda: (f"{R.randint(1900, 2037)}-01-{R.choice([0, 32]):02d}", "Date"),
        lambda: (f"{R.randint(1900, 2037)}-{R.randint(1, 9)}-{R.randint(1, 9)}", "Date"),
        lambda: (f"{r_date()} ", "Date"),
        lambda: (f"{r_date()}x", "Date"),
        lambda: (f"{r_date()}T{R.choice([24, 25])}:00:00Z", "DateTime"),
        lambda: (f"{r_date()}T10:{R.choice([60, 75])}:00Z", "DateTime"),
        lambda: (f"{r_date()}T10:00:{R.choice([60, 61])}Z", "DateTime"),
        lambda: (f"{r_date()}T10:00:00{R.choice(['+18:30', '+19:00', '-25:00'])}", "DateTime"),
        lambda: (f"{r_date()}T10:00:00Europe/Berlin", "DateTime"),
        lambda: (f"{r_date()} 10:00:00", "LocalDateTime"),
        lambda: (f"{R.choice([24, 25])}:00:00", "LocalTime"),
        lambda: (f"10:{R.choice([60, 99])}", "LocalTime"),
        lambda: ("", R.choice(["Date", "DateTime", "Time"])),
        lambda: (str(R.randint(0, 2**31)), "DateTime"),  # a number in text is not an epoch
    ]
    for _ in range(count("iso-parse-invalid")):
        text, type_name = R.choice(bad)()
        case("iso-parse-invalid", R.choice([f"__V__ as {type_name}", f"Coercions::to{type_name}(__V__)"]), FAIL, text)


def r_components(date_part=True, time_part=False):
    c = {"years": 0, "months": 0, "weeks": 0, "days": 0, "hours": 0, "minutes": 0, "seconds": 0}
    if date_part:
        for key, lo, hi in (("years", -5, 5), ("months", -20, 20), ("weeks", -3, 3), ("days", -50, 50)):
            if R.random() < 0.5:
                c[key] = R.randint(lo, hi)
    if time_part:
        for key, lo, hi in (("hours", -60, 60), ("minutes", -200, 200), ("seconds", -5000, 5000)):
            if R.random() < 0.5:
                c[key] = R.randint(lo, hi)
    return c


def fractional_duration(sign):
    """A duration with a fraction of a second (or of a millisecond) as a
    Number: truncated, toward zero (dyn.coercion.table)."""
    whole, frac = R.randint(0, 5000), R.randint(1, 999)
    minus = "-" if sign < 0 else ""
    if R.random() < 0.5:
        return f"|PT{minus}{whole}.{frac:03d}S| as Number", sign * whole
    return (f'|PT{minus}{whole}.{frac:03d}{R.randint(1, 9)}S| as Number {{unit: "milliseconds"}}',
            sign * (whole * 1000 + frac))


def gen_periods():
    for _ in range(count("period-parse")):
        # Weeks are 7 days; days next to a time part count as 24 hours; years and
        # months stay as written; the time part prints normalized (1.8, 4.9.4).
        shape = R.random()
        if shape < 0.4:
            c = r_components()
        else:
            c = r_components(date_part=False, time_part=True)
            if not any(c.values()):
                c["minutes"] = R.randint(1, 200)
            if shape >= 0.8:
                c["days"] = R.randint(-9, 9)  # days with a time part
            elif shape >= 0.65:
                c["years"], c["months"] = R.choice([0, R.randint(-3, 3)]), R.randint(-14, 14) or 1
        if not any(c.values()):
            c["days"] = 1
        text = lit_period(**c)
        micros = ((c["hours"] * 60 + c["minutes"]) * 60 + c["seconds"]) * 1_000_000
        has_time = any(c[k] for k in ("hours", "minutes", "seconds"))
        days = c["days"] + 7 * c["weeks"]
        sign = 1
        if R.random() < 0.2:
            text, sign = "-" + text, -1  # the whole period negated
        if has_time and not (c["years"] or c["months"]):
            expected = p_duration(sign * (micros + days * 86_400_000_000))
        else:
            expected = p_period(sign * c["years"], sign * c["months"], sign * days, sign * micros)
        expr = R.choice(["__V__ as Period", "Coercions::toPeriod(__V__)", "(__V__ as Period) as String"])
        case("period-parse", expr, expected, text)
    for _ in range(count("period-arith")):
        # Component by component (dyn.temporal.arith).
        roll = R.random()
        op = R.choice(["+", "-"])
        sign = 1 if op == "+" else -1
        if roll < 0.5:
            a, b = r_components(), r_components()
            for c in (a, b):
                if not any(c.values()):
                    c["days"] = 1
            y = a["years"] + sign * b["years"]
            m = a["months"] + sign * b["months"]
            d = a["days"] + 7 * a["weeks"] + sign * (b["days"] + 7 * b["weeks"])
            expected = p_period(y, m, d)
        else:
            a, b = r_components(False, True), r_components(False, True)
            for c in (a, b):
                if not any(c.values()):
                    c["hours"] = 1
            secs = lambda c: (c["hours"] * 60 + c["minutes"]) * 60 + c["seconds"]  # noqa: E731
            expected = p_duration((secs(a) + sign * secs(b)) * 1_000_000)
        case("period-arith", f"|{lit_period(**a)}| {op} |{lit_period(**b)}|", expected)
    for _ in range(count("period-multiply")):
        n = R.randint(-12, 12)
        if R.random() < 0.5:
            c = r_components()
            if not any(c.values()):
                c["months"] = 1
            expected = p_period(c["years"] * n, c["months"] * n, (c["days"] + 7 * c["weeks"]) * n)
        else:
            c = r_components(False, True)
            if not any(c.values()):
                c["minutes"] = 1
            expected = p_duration(((c["hours"] * 60 + c["minutes"]) * 60 + c["seconds"]) * n * 1_000_000)
        expr = R.choice([f"|{lit_period(**c)}| * {n}", f"{n} * |{lit_period(**c)}|"])
        case("period-multiply", expr, expected)
    for _ in range(count("period-negate")):
        if R.random() < 0.5:
            c = r_components()
            if not any(c.values()):
                c["days"] = 2
            expected = p_period(-c["years"], -c["months"], -(c["days"] + 7 * c["weeks"]))
        else:
            c = r_components(False, True)
            if not any(c.values()):
                c["hours"] = 2
            expected = p_duration(-((c["hours"] * 60 + c["minutes"]) * 60 + c["seconds"]) * 1_000_000)
        case("period-negate", f"-|{lit_period(**c)}|", expected)
    # `-p` negates a period (dyn.temporal.arith), so a zero duration stays a
    # duration: periods of days and durations differ (dyn.equality.rules).
    for text, expr, expected in [("PT0S", "-|PT0S|", "PT0S"), ("PT0S", "-|PT0S| == |PT0S|", True),
                                 ("PT0S", "|PT0S| * 0 == |PT0S|", True), ("P0D", "-|P0D| == |P0D|", True),
                                 ("PT1H-60M", "-|PT1H-60M|", "PT0S"), ("PT0S", '-("PT0S" as Period)', "PT0S")]:
        case("period-negate-zero", expr, expected)
    # Days next to a time part count as 24 hours only without years and
    # months; with them, days stay calendar days (lex.literals.temporal).
    for expr, expected in [("|P1M1DT2H|", "P1M1DT2H"), ('"P1M1DT2H" as Period', "P1M1DT2H"),
                           ("|P1M1DT2H| == |P1MT26H|", False), ("|P1Y2DT1M|", "P1Y2DT1M"),
                           ("|P1M| + |P1D| + |PT2H| == |P1M1DT2H|", True), ("|P1DT2H|", "PT26H")]:
        case("period-months-days-time", expr, expected)
    # A Date plus a time period, or a LocalTime plus a date period, fails
    # (dyn.temporal.arith), a zero one too.
    for expr in ["|2024-01-01| + |PT0S|", "|2024-01-01| - |PT0S|", "|2024-01-01| + |PT1H-60M|",
                 "|10:00:00| + |P0D|", "|10:00:00Z| - |P0D|", "|10:00:00| + |P1M-1M|"]:
        case("zero-period-wrong-kind", expr, FAIL)
    for _ in range(count("period-number")):
        # Durations in seconds, date periods in months, periods of days in days;
        # truncated; months with days fail (dyn.coercion.table).
        roll = R.random()
        if roll < 0.35:
            c = r_components(False, True)
            secs = (c["hours"] * 60 + c["minutes"]) * 60 + c["seconds"]
            if secs == 0:
                c["hours"], secs = 1, 3600 + secs
            if R.random() < 0.5:
                case("period-number", f"|{lit_period(**c)}| as Number", secs)
            else:
                case("period-number", f'|{lit_period(**c)}| as Number {{unit: "milliseconds"}}', secs * 1000)
        elif roll < 0.5:
            case("period-number", *fractional_duration(1))
        elif roll < 0.7:
            y, m = R.randint(-5, 5), R.randint(-20, 20)
            if not (y or m):
                m = 3
            case("period-number", f"|{lit_period(y, m)}| as Number", 12 * y + m)
        elif roll < 0.85:
            w, d = R.choice([0, R.randint(-5, 5)]), R.randint(-100, 100) or 1
            case("period-number", f"|{lit_period(0, 0, w, d)}| as Number", 7 * w + d)
        else:
            case("period-number", f"|{lit_period(R.randint(0, 3), R.randint(1, 11), 0, R.randint(1, 20))}| as Number", FAIL)
    for _ in range(count("period-number-negative-fraction")):
        case("period-number-negative-fraction", *fractional_duration(-1))
    for _ in range(count("period-equality")):
        # Periods compare by their components: `|PT1H| == |PT60M|`, `|P7D| ==
        # |P1W|`, but `|P1D| != |PT24H|` and `|P12M| != |P1Y|` (dyn.equality.rules).
        roll = R.random()
        if roll < 0.3:
            h = R.randint(-30, 30) or 1
            a, b, eq = f"PT{h}H", R.choice([f"PT{h * 60}M", f"PT{h * 3600}S", f"PT{h - 1}H60M", f"PT{h}H1S"]), None
            eq = not b.endswith("1S")
        elif roll < 0.5:
            w = R.randint(-10, 10) or 1
            a, b = f"P{w}W", R.choice([f"P{7 * w}D", f"P{7 * w + 1}D"])
            eq = b == f"P{7 * w}D"
        elif roll < 0.7:
            dd = R.randint(-10, 10) or 1
            a, b, eq = f"P{dd}D", f"PT{24 * dd}H", False
        elif roll < 0.85:
            y = R.randint(-5, 5) or 1
            a, b, eq = f"P{y}Y", f"P{12 * y}M", False
        else:
            m = R.randint(-20, 20) or 1
            a, b = f"P{m}M", R.choice([f"P{m}M", f"P0Y{m}M", f"P{m}M0D"])
            eq = True
        op = R.choice(["==", "!="])
        case("period-equality", f"|{a}| {op} |{b}|", eq if op == "==" else not eq)
    for _ in range(count("periods-fn")):
        roll = R.random()
        n = R.randint(-500, 500)
        if roll < 0.15:
            case("periods-fn", f"Periods::days({n})", p_period(days=n))
        elif roll < 0.25:
            # A fractional count of days gives an hour-based duration (lina::core::Periods::days).
            tenths = R.randint(-200, 200)
            if tenths % 10 == 0:
                tenths += 1
            text = f"{'-' if tenths < 0 else ''}{abs(tenths) // 10}.{abs(tenths) % 10}"
            case("periods-fn", f"Periods::days({text})", p_duration(tenths * 8_640_000_000))
        elif roll < 0.35:
            case("periods-fn", f"Periods::months({n})", p_period(months=n))
        elif roll < 0.45:
            case("periods-fn", f"Periods::years({n})", p_period(years=n))
        elif roll < 0.6:
            fn, unit = R.choice([("hours", 3600), ("minutes", 60), ("seconds", 1)])
            case("periods-fn", f"Periods::{fn}({n})", p_duration(n * unit * 1_000_000))
        elif roll < 0.8:
            parts = {k: R.randint(-100, 100) for k in ("days", "hours", "minutes", "seconds") if R.random() < 0.6} or {"hours": 1}
            micros = (((parts.get("days", 0) * 24 + parts.get("hours", 0)) * 60 + parts.get("minutes", 0)) * 60 + parts.get("seconds", 0)) * 1_000_000
            body = ", ".join(f"{k}: {v}" for k, v in parts.items())
            case("periods-fn", f"Periods::duration({{{body}}})", p_duration(micros))
        else:
            parts = {k: R.randint(-30, 30) for k in ("years", "months", "days") if R.random() < 0.6} or {"days": 1}
            body = ", ".join(f"{k}: {v}" for k, v in parts.items())
            case("periods-fn", f"Periods::period({{{body}}})", p_period(parts.get("years", 0), parts.get("months", 0), parts.get("days", 0)))


def gen_local_and_compose():
    for _ in range(count("local-time")):
        roll = R.random()
        tt = r_time()
        base = datetime.combine(date(2000, 1, 2), tt)
        if roll < 0.4:
            # Times wrap around midnight.
            h, mi, s = R.randint(-50, 50), R.randint(-120, 120), R.randint(-300, 300)
            result = (base + timedelta(hours=h, minutes=mi, seconds=s)).time()
            case("local-time", f"|{p_time(tt)}| + |{lit_period(hours=h, minutes=mi, seconds=s) if h or mi or s else 'PT1S'}|",
                 p_time(result if h or mi or s else (base + timedelta(seconds=1)).time()))
        elif roll < 0.6:
            off = p_offset(r_offset().utcoffset(None))
            h = R.randint(-50, 50) or 5
            case("local-time", f"|{p_time(tt)}{off}| + |PT{h}H|", p_time((base + timedelta(hours=h)).time()) + off)
        elif roll < 0.8:
            other = r_time()
            micros = (base - datetime.combine(date(2000, 1, 2), other)) // timedelta(microseconds=1)
            case("local-time", f"|{p_time(tt)}| - |{p_time(other)}|", p_duration(micros))
        else:
            fn = R.choice(["addHours", "addMinutes", "addSeconds"])
            n = R.randint(-3000, 3000)
            delta = {"addHours": timedelta(hours=n), "addMinutes": timedelta(minutes=n), "addSeconds": timedelta(seconds=n)}[fn]
            case("local-time", f"{fn}(|{p_time(tt)}|, {n})", p_time((base + delta).time()))
    for _ in range(count("compose")):
        # `++` joins a date and a time into a date-time (lina::Core `++`).
        d, tt = r_date(), r_time()
        roll = R.random()
        if roll < 0.3:
            case("compose", R.choice([f"|{d}| ++ |{p_time(tt)}|", f"|{p_time(tt)}| ++ |{d}|"]), p_ldt(datetime.combine(d, tt)))
        elif roll < 0.6:
            off = p_offset(r_offset().utcoffset(None))
            case("compose", R.choice([f"|{d}| ++ |{p_time(tt)}{off}|", f"|{p_time(tt)}{off}| ++ |{d}|"]), f"{p_ldt(datetime.combine(d, tt))}{off}")
        elif roll < 0.8:
            off = p_offset(r_offset().utcoffset(None))
            off_lit = "|Z|" if off == "Z" else f"|{off}|"
            case("compose", R.choice([f"|{p_ldt(datetime.combine(d, tt))}| ++ {off_lit}", f"{off_lit} ++ |{p_ldt(datetime.combine(d, tt))}|"]),
                 f"{p_ldt(datetime.combine(d, tt))}{off}")
        else:
            name = R.choice(ZONES)
            d = r_date(1970, 2037)
            wall = datetime.combine(d, time())
            case("compose", f'|{d}| ++ ("{name}" as TimeZone)', p_dt(resolve(wall, zone_of(name))))
    errors = [
        "|2024-01-01T10:00:00Z| - |2024-01-01|", "|2024-01-01| - |2024-01-01T10:00:00Z|",
        "|2024-01-31| + |PT1H|", "|2024-01-31| + |P1DT1H|", "|10:00:00| + |P1D|", "|10:00:00Z| + |P1M|",
        "|P1D| < |P2D|", "|PT1H| > |PT30M|", '"2024-03-07" + |P1D|', "|P1M| * 1.5", "|P1D| / 2",
        "|2024-01-01T10:00:00| - |2024-01-01T10:00:00Z|", "|10:00:00| - |10:00:00Z|",
        "isLeapYear(2024)", 'daysBetween("2024-01-01", "2024-02-01")', '"2024-02-29".year',
        "|2024-01-01T10:00:00Z| >> \"Mars/Olympus\"", "|2024-01-01| >> \"Europe/Berlin\"",
        "Dates::date({year: 2023, month: 2, day: 29})", "Dates::localTime({hour: 24, minutes: 0, seconds: 0})",
        'Dates::time({hour: 9, minutes: 30, seconds: 0, timeZone: "Europe/Berlin" as TimeZone})',
        "Periods::months(1.5)", "Periods::years(0.5)", "addDays(|2024-03-15|, 1.5)",
    ]
    for _ in range(count("kind-errors")):
        case("kind-errors", R.choice(errors), FAIL)


# Invalid literals: compile errors, run one script each (lex.literals.temporal).
INVALID_LITERALS = ["|2023-02-29|", "|1900-02-29|", "|2024-13-01|", "|2024-04-31|", "|24:00|", "|10:60|",
                    "|10:00:60|", "|2024-01-01T24:00:00Z|", "|+18:30|", "|Europe/Berlin|", "|P|", "|PT|",
                    "|P1D1Y|", "|2020-01-01T00:00:00Z[Europe/Berlin]|", "|2024-1-01|"]


def equal(got, expected):
    if isinstance(expected, bool):
        return got is expected
    if isinstance(expected, int):
        return isinstance(got, Decimal) and got == expected
    if isinstance(expected, list):
        return isinstance(got, list) and len(got) == len(expected) and all(equal(g, e) for g, e in zip(got, expected))
    return got == expected


def main():
    for gen in (gen_date_arith, gen_datetime_arith, gen_zones, gen_compare, gen_parts, gen_epoch,
                gen_formats, gen_parsing, gen_iso, gen_periods, gen_local_and_compose):
        gen()
    header = "import lina::core::Dates\nimport lina::core::Periods\nimport lina::util::Coercions"
    results = oracle.batch([(expr, operands) for _, expr, operands, _ in cases], header=header)
    numbers = {}
    for (kind, expr, operands, expected), result in zip(cases, results):
        numbers[kind] = numbers.get(kind, 0) + 1
        case_id = f"{kind}-{numbers[kind]}"
        if "crash" in result:
            passed, got = False, f"crash: {result['crash']}"
        elif expected is FAIL:
            passed = not result.get("success")
            got = result.get("result") if result.get("success") else f"error {result['error'].get('kind')}"
        elif result.get("success"):
            got = result["result"]
            passed = equal(got, expected)
        else:
            passed, got = False, f"error {result['error'].get('kind')}: {result['error'].get('message')}"
        wanted = "an error" if expected is FAIL else show(expected)
        detail = f"{expr}" + (f" with __V__ = {show(operands)}" if operands is not None else "") + f": got {show(got)}, expected {wanted}"
        oracle.report(case_id, kind, passed, detail)
    for index, literal in enumerate(INVALID_LITERALS, 1):
        result = oracle.batch([(literal, None)], header=header)[0]
        error = result.get("error") or {}
        passed = not result.get("success") and "crash" not in result and error.get("kind") in ("LP001", "LC005")
        oracle.report(f"literal-invalid-{index}", "literal-invalid", passed,
                      f"{literal}: got {show(result.get('result', error.get('kind') or result.get('crash')))}, expected LP001 or LC005")


main()
