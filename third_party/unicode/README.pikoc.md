# Unicode data in pikoc

Generated from Unicode, Inc.'s data files, under the Unicode License v3 (`LICENSE` here):

- `stdlib/core/data/unicode.txt`: regex property classes and simple case folding (#62), from
  the Unicode Character Database 16.0 by `scripts/gen-unicode.py`.
- `stdlib/core/data/intl.txt`: date and time formats, names and zone names for ten locales
  (#61), from CLDR 48 (cldr-json) by `scripts/gen-intl.py`.

The compiler embeds these files (`comptime.readFile("<core>/data/…")`). A program that contains
their data (its linker map names `pikoc.classinfo.__UniData` or `pikoc.classinfo.__IntlData`, the objects caching them)
lists this license in its notices file.
