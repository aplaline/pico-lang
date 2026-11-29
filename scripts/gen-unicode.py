#!/usr/bin/env python3
"""Generates stdlib/core/unicode.pi (#62) from the Unicode Character Database, and the
property names the compile-time regex check accepts:
`gen-unicode.py <ucd dir> stdlib/core/unicode.pi crates/pico-sema/src/unicode_names.rs`. The UCD files: extracted/DerivedGeneralCategory.txt,
Scripts.txt, ScriptExtensions.txt, PropList.txt, DerivedCoreProperties.txt,
extracted/DerivedBinaryProperties.txt, DerivedNormalizationProps.txt, emoji/emoji-data.txt,
CaseFolding.txt, PropertyValueAliases.txt, PropertyAliases.txt (all flat in <ucd dir>)."""
import sys, os, re

ucd, out = sys.argv[1], sys.argv[2]
rust_out = sys.argv[3] if len(sys.argv) > 3 else None
MAX = 0x10FFFF

def lines(name):
    for l in open(os.path.join(ucd, name), encoding='utf-8'):
        l = l.split('#', 1)[0].strip()
        if l:
            yield [f.strip() for f in l.split(';')]

def rng(field):
    if '..' in field:
        a, b = field.split('..')
        return int(a, 16), int(b, 16)
    v = int(field, 16)
    return v, v

def norm(ranges):
    ranges = sorted(ranges)
    outr = []
    for lo, hi in ranges:
        if outr and lo <= outr[-1][1] + 1:
            outr[-1] = (outr[-1][0], max(outr[-1][1], hi))
        else:
            outr.append((lo, hi))
    return outr

def b36(n):
    d = '0123456789abcdefghijklmnopqrstuvwxyz'
    if n == 0: return '0'
    s = ''
    while n: s = d[n % 36] + s; n //= 36
    return s

def enc(ranges):
    parts = []; prev = -1
    for lo, hi in norm(ranges):
        parts.append(b36(lo - prev - 1)); parts.append(b36(hi - lo)); prev = hi
    return ' '.join(parts)

def complement(ranges):
    outr = []; nxt = 0
    for lo, hi in norm(ranges):
        if lo > nxt: outr.append((nxt, lo - 1))
        nxt = hi + 1
    if nxt <= MAX: outr.append((nxt, MAX))
    return outr

tables = {}
# General_Category
gc = {}
for f in lines('DerivedGeneralCategory.txt'):
    gc.setdefault(f[1], []).append(rng(f[0]))
assigned = [r for k, v in gc.items() if k != 'Cn' for r in v]
gc['Cn'] = complement(assigned)
for k, v in gc.items(): tables['gc:' + k] = v
groups = {'L': ['Lu','Ll','Lt','Lm','Lo'], 'LC': ['Lu','Ll','Lt'], 'M': ['Mn','Mc','Me'], 'N': ['Nd','Nl','No'],
          'P': ['Pc','Pd','Ps','Pe','Pi','Pf','Po'], 'S': ['Sm','Sc','Sk','So'], 'Z': ['Zs','Zl','Zp'], 'C': ['Cc','Cf','Cs','Co','Cn']}
for g, ms in groups.items(): tables['gc:' + g] = [r for m in ms for r in gc.get(m, [])]
# Scripts and Script_Extensions
sc = {}
for f in lines('Scripts.txt'): sc.setdefault(f[1], []).append(rng(f[0]))
aliases = {'gc': {}, 'sc': {}}
for f in lines('PropertyValueAliases.txt'):
    if f[0] == 'gc': aliases['gc'][f[1]] = f[1:]
    if f[0] == 'sc': aliases['sc'][f[2]] = f[1:]
# sc long name -> short
long2short = {f[1]: f[0] for f in aliases['sc'].values() if len(f) > 1}
short_of = {}
for long_name in sc:
    short = next((v[0] for v in aliases['sc'].values() if long_name in v), long_name)
    short_of[long_name] = short
    tables['sc:' + short] = sc[long_name]
ext = {}
ext_cps = []
for f in lines('ScriptExtensions.txt'):
    lo, hi = rng(f[0]); ext_cps.append((lo, hi))
    for s in f[1].split():
        ext.setdefault(s, []).append((lo, hi))
def subtract(a, b):
    return norm([r for r in a for r in [r]] and _sub(norm(a), norm(b)))
def _sub(a, b):
    res = []
    for lo, hi in a:
        cur = lo
        for blo, bhi in b:
            if bhi < cur or blo > hi: continue
            if blo > cur: res.append((cur, blo - 1))
            cur = max(cur, bhi + 1)
            if cur > hi: break
        if cur <= hi: res.append((cur, hi))
    return res
for long_name, short in short_of.items():
    tables['scx:' + short] = _sub(norm(sc[long_name]), norm(ext_cps)) + ext.get(short, [])
# Binary properties
binary = {}
for name in ['PropList.txt', 'DerivedCoreProperties.txt', 'DerivedBinaryProperties.txt', 'DerivedNormalizationProps.txt', 'emoji-data.txt']:
    for f in lines(name):
        if len(f) == 2: binary.setdefault(f[1], []).append(rng(f[0]))
ES_BINARY = ['ASCII_Hex_Digit','Alphabetic','Bidi_Control','Bidi_Mirrored','Case_Ignorable','Cased','Changes_When_Casefolded','Changes_When_Casemapped','Changes_When_NFKC_Casefolded','Changes_When_Lowercased','Changes_When_Titlecased','Changes_When_Uppercased','Dash','Default_Ignorable_Code_Point','Deprecated','Diacritic','Emoji','Emoji_Component','Emoji_Modifier','Emoji_Modifier_Base','Emoji_Presentation','Extended_Pictographic','Extender','Grapheme_Base','Grapheme_Extend','Hex_Digit','IDS_Binary_Operator','IDS_Trinary_Operator','ID_Continue','ID_Start','Ideographic','Join_Control','Logical_Order_Exception','Lowercase','Math','Noncharacter_Code_Point','Pattern_Syntax','Pattern_White_Space','Quotation_Mark','Radical','Regional_Indicator','Sentence_Terminal','Soft_Dotted','Terminal_Punctuation','Unified_Ideograph','Uppercase','Variation_Selector','White_Space','XID_Continue','XID_Start']
for b in ES_BINARY:
    if b not in binary: sys.exit(f'missing binary property {b}')
    tables['bin:' + b] = binary[b]
tables['bin:Any'] = [(0, MAX)]
tables['bin:ASCII'] = [(0, 0x7F)]
tables['bin:Assigned'] = assigned
prop_alias = {}
for f in lines('PropertyAliases.txt'):
    for a in f: prop_alias[a] = f[1] if len(f) > 1 else f[0]
# Case folding: simple (C + S)
scf = {}
for f in lines('CaseFolding.txt'):
    if f[1] in ('C', 'S'): scf[int(f[0], 16)] = int(f[2], 16)
orbits = {}
for c, t in scf.items(): orbits.setdefault(t, set([t])).add(c)

def pi_str(s):
    return '"' + s + '"'

o = []
o.append('// Unicode 16.0 character properties and simple case folding for regular expressions')
o.append('// (#62), generated by scripts/gen-unicode.py from the Unicode Character Database')
o.append('// (https://www.unicode.org/Public/16.0.0/ucd/; Unicode License v3): don\'t edit. A table is')
o.append('// its ranges as base-36 numbers: the gap since the last range\'s end, then the length - 1.')
o.append('')
o.append('/// The ranges of property `key` (`gc:Lu`, `sc:Latn`, `scx:Latn`, `bin:Alphabetic`), encoded.')
o.append('function __uniTable(key: string): string {')
o.append('  match (key) {')
for k in sorted(tables):
    o.append(f'    {pi_str(k)} => {pi_str(enc(tables[k]))}')
o.append('    _ => ""')
o.append('  }')
o.append('}')
o.append('')
def alias_fn(fname, doc, pairs):
    o.append(f'/// {doc}')
    o.append(f'function {fname}(name: string): string {{')
    o.append('  match (name) {')
    for a, k in sorted(pairs.items()):
        o.append(f'    {pi_str(a)} => {pi_str(k)}')
    o.append('    _ => ""')
    o.append('  }')
    o.append('}')
    o.append('')
gcp = {}
for short, f in aliases['gc'].items():
    for a in f:
        if 'gc:' + short in tables: gcp[a] = 'gc:' + short
alias_fn('__uniGc', 'A General_Category value (short or long name) as its table key, or "".', gcp)
scp = {}
for f in aliases['sc'].values():
    short = f[0]
    if 'sc:' + short in tables:
        for a in f: scp[a] = short
alias_fn('__uniSc', 'A Script value (short or long name) as its short name, or "".', scp)
binp = {}
for b in ES_BINARY + ['Any', 'ASCII', 'Assigned']:
    binp[b] = 'bin:' + b
    for a, full in prop_alias.items():
        if full == b: binp[a] = 'bin:' + b
alias_fn('__uniBin', 'A binary property (short or long name) as its table key, or "".', binp)
# case folding pairs: code point, folded (deltas from the previous code point)
parts = []; prev = 0
for c in sorted(scf):
    parts.append(b36(c - prev)); parts.append(b36(scf[c])); prev = c
o.append('/// Simple case folding (CaseFolding.txt, statuses C and S): code points (each the gap')
o.append('/// from the previous one) and what they fold to, base 36.')
o.append('const __UNI_FOLD = ' + pi_str(' '.join(parts)))
open(out, 'w').write('\n'.join(o) + '\n')
if rust_out:
    r = ['//! Unicode property names regexes accept (`\\p{…}`, #62), generated by scripts/gen-unicode.py', '//! from the Unicode 16.0 Character Database: don\'t edit. Sorted, for a binary search.', '']
    for const, names in (('GC', sorted(gcp)), ('SCRIPTS', sorted(scp)), ('BINARY', sorted(binp))):
        r.append(f'pub const {const}: &[&str] = &[')
        for n in names: r.append(f'    "{n}",')
        r.append('];')
        r.append('')
    open(rust_out, 'w').write('\n'.join(r))
total = sum(len(enc(v)) for v in tables.values())
print(f'{len(tables)} tables, {total} bytes of ranges, {len(scf)} folds, aliases gc {len(gcp)} sc {len(scp)} bin {len(binp)}')
