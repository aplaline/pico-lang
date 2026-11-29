#!/usr/bin/env python3
"""Generates stdlib/core/data/intl.txt, the locale data of stdlib/core/intl.pi (#61), from CLDR JSON (cldr-json 48:
cldr-dates-full main/<locale>/ca-gregorian.json and cldr-core supplemental/timeData.json):
`gen-intl.py <cldr dir> stdlib/core/data/intl.txt` (the CLDR dir holding each locale's
ca-gregorian.json, timeZoneNames.json and numbers.json, and timeData.json, metaZones.json and
tz-bcp47.json from cldr-core and cldr-bcp47). Each locale is one array of strings (see `__intlData`)."""
import json, sys, os

cldr, out = sys.argv[1], sys.argv[2]
LOCALES = ["en", "en-GB", "de", "fr", "es", "it", "pl", "pt", "nl", "ja"]
# The region whose hour cycle a bare language uses (CLDR's likely subtags).
REGION = {"en": "US", "en-GB": "GB", "de": "DE", "fr": "FR", "es": "ES", "it": "IT", "pl": "PL", "pt": "BR", "nl": "NL", "ja": "JP"}

def ascii(d, k):
    """`d[k]` with U+202F and U+00A0 (no-break spaces) as U+0020, as V8 prints them."""
    return d[k].replace("\u202f", " ").replace("\u00a0", " ")

time_data = json.load(open(os.path.join(cldr, "timeData.json")))["supplemental"]["timeData"]
rows = []
for loc in LOCALES:
    g = json.load(open(os.path.join(cldr, loc, "ca-gregorian.json")))["main"][loc]["dates"]["calendars"]["gregorian"]
    a = []
    for ctx in ("format", "stand-alone"):
        for w in ("wide", "abbreviated", "narrow"):
            m = g["months"][ctx][w]
            a += [m[str(i)] for i in range(1, 13)]
    keys = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]
    for ctx in ("format", "stand-alone"):
        for w in ("wide", "abbreviated", "narrow", "short"):
            d = g["days"][ctx][w]
            a += [d[k] for k in keys]
    for w in ("abbreviated", "wide", "narrow"):
        p = g["dayPeriods"]["format"][w]
        a += [ascii(p, "am"), ascii(p, "pm")]
    for k in ("full", "long", "medium", "short"):
        a.append(ascii(g["dateFormats"], k))
    for k in ("full", "long", "medium", "short"):
        a.append(ascii(g["timeFormats"], k))
    for k in ("full", "long", "medium", "short"):
        a.append(g["dateTimeFormats"][k])
    at = g.get("dateTimeFormats-atTime", {}).get("standard", {})
    for k in ("full", "long", "medium", "short"):
        a.append(at.get(k, g["dateTimeFormats"][k]))
    e = g["eras"]["eraAbbr"]
    a += [e["0"], e["1"]]
    a.append(time_data[REGION[loc]]["_preferred"])
    nums = json.load(open(os.path.join(cldr, loc, "numbers.json")))["main"][loc]["numbers"]
    a.append(nums["symbols-numberSystem-latn"]["decimal"])
    en, er = g["eras"]["eraNames"], g["eras"]["eraNarrow"]
    a += [en["0"], en["1"], er["0"], er["1"]]
    af = g["dateTimeFormats"]["availableFormats"]
    for k in sorted(af):
        if "-alt-" in k or "-count-" in k or "W" in k or "w" in k or "Q" in k or "B" in k or "v" in k:
            continue
        a += [k, ascii(af, k)]
    rows.append((loc, a))

def lit(s):
    return json.dumps(s, ensure_ascii=False)

# Zones: each one's current metazone (the last `usesMetazone` without an end).
mi = json.load(open(os.path.join(cldr, "metaZones.json")))["supplemental"]["metaZones"]["metazoneInfo"]["timezone"]
zone_mz = {}
def walk_zones(d, path):
    for k, v in d.items():
        if isinstance(v, list):
            cur = [u["usesMetazone"]["_mzone"] for u in v if "_to" not in u["usesMetazone"]]
            if cur:
                zone_mz[path + k] = cur[-1]
        else:
            walk_zones(v, path + k + "/")
walk_zones(mi, "")
# IANA ids for CLDR's (`Asia/Calcutta` is `Asia/Kolkata`): every alias maps the same way.
tz = json.load(open(os.path.join(cldr, "tz-bcp47.json")))["keyword"]["u"]["tz"]
for v in tz.values():
    if not isinstance(v, dict) or not v.get("_alias"):
        continue
    ids = v["_alias"].split()
    mz = next((zone_mz[i] for i in ids if i in zone_mz), None)
    if mz:
        for i in ids:
            zone_mz.setdefault(i, mz)

def zone_names(loc):
    """Per locale: [gmtFormat, hourFormat, then for each metazone or zone override: id, long
    standard, long daylight, short standard, short daylight]."""
    z = json.load(open(os.path.join(cldr, loc, "timeZoneNames.json")))["main"][loc]["dates"]["timeZoneNames"]
    a = [z["gmtFormat"], z["hourFormat"]]
    for mz, v in sorted(z.get("metazone", {}).items()):
        lg = v.get("long", {})
        sh = v.get("short", {})
        a += [mz, lg.get("standard", ""), lg.get("daylight", ""), sh.get("standard", ""), sh.get("daylight", "")]
    def walk(d, path):
        for k, v in d.items():
            if isinstance(v, dict) and ("long" in v or "short" in v):
                lg = v.get("long", {})
                sh = v.get("short", {})
                yield ["@" + path + k, lg.get("standard", ""), lg.get("daylight", ""), sh.get("standard", ""), sh.get("daylight", "")]
            elif isinstance(v, dict):
                yield from walk(v, path + k + "/")
    for row in walk(z.get("zone", {}), ""):
        a += row
    return a

def row(tag, key, items):
    for x in items:
        assert "\t" not in x and "\n" not in x, x
    return "\t".join([tag, key] + list(items))

o = []
o.append("# Locale data for Intl.DateTimeFormat and toLocale…String (#61), generated by")
o.append("# scripts/gen-intl.py from CLDR 48 (Unicode License v3): don't edit. Embedded in the compiler and")
o.append("# read by <core>/intl.pi through comptime.readFile(\"<core>/data/intl.txt\"). Lines, tab-separated:")
o.append("# L the locales; D locale, then its strings: months (format then stand-alone; wide, abbreviated,")
o.append("# narrow: 72), weekdays from Sunday (format then stand-alone; wide, abbreviated, narrow, short:")
o.append("# 56), AM/PM (abbreviated, wide, narrow: 6), date, time, date-time and at-time formats (full,")
o.append("# long, medium, short: 16), the BC/AD abbreviations (2), the preferred hour cycle (1), the")
o.append("# decimal separator (1), the BC/AD names and narrow forms (4), then skeleton/pattern pairs; Z locale, then its GMT and hour formats and")
o.append("# for each metazone (or @zone override) its id, long standard, long daylight, short standard")
o.append("# and short daylight names; M each IANA zone's metazone now (zone=metazone, sorted).")
o.append(row("L", rows[0][0], [l for l, _ in rows[1:]]))
for loc, a in rows:
    o.append(row("D", loc, a))
for loc, _ in rows:
    o.append(row("Z", loc, zone_names(loc)))
mz = [f"{k}={v}" for k, v in sorted(zone_mz.items())]
o.append(row("M", mz[0], mz[1:]))
open(out, "w").write("\n".join(o) + "\n")
print(f"{len(rows)} locales, {sum(len(a) for _, a in rows)} strings")
