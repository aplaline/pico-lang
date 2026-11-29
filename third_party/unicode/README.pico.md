# Unicode data in pico

Generated from Unicode, Inc.'s data files, under the Unicode License v3 (`LICENSE` here):

- `stdlib/core/unicode.pi`: regex property classes and simple case folding (#62), from the
  Unicode Character Database 16.0 by `scripts/gen-unicode.py`.
- `stdlib/core/intl_data.pi`: date and time formats, names and zone names for ten locales
  (#61), from CLDR 48 (cldr-json) by `scripts/gen-intl.py`.

A program that contains either (its linker map names `pico.__uniTable`, `pico.__intlData` or
`pico.__intlZoneNames`) lists this license in its notices file.
