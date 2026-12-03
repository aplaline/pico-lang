# Generates the TextMate grammars (pikoc.tmLanguage.json, pikoc.markdown.tmLanguage.json): edit
# this, then run `python3 editors/vscode/syntaxes/generate.py` from the repository root.
# crates/pikoc-tests/tests/vscode.rs checks the result (keywords, regular expressions).
import json
ID = r"[A-Za-z_$][A-Za-z0-9_$]*"
KW = {
  "keyword.control.pikoc": "await break case catch continue default do else finally for if loop match return switch tailcall throw try while yield",
  "keyword.control.import.pikoc": "import export",
  "storage.type.pikoc": "class const decorator enum extern function interface let struct",
  "storage.modifier.pikoc": "abstract async comptime distinct final immutable override private protected public readonly static throws unsafe using virtual",
  "keyword.operator.expression.pikoc": "as extends implements in instanceof is new operator typeof where",
}
PRIM = "int number i8 i16 i32 i64 u8 u16 u32 u64 isize usize f32 f64 bool char string void never object c_char c_schar c_uchar c_short c_ushort c_int c_uint c_long c_ulong c_longlong c_ulonglong c_float c_double"
def words(ws): return r"(?<![\w$.])(" + "|".join(ws.split()) + r")(?![\w$])"
esc = {"name": "constant.character.escape.pikoc", "match": r"\\(x[0-9A-Fa-f]{2}|u\{[0-9A-Fa-f]+\}|.)"}
g = {
  "$schema": "https://raw.githubusercontent.com/martinring/tmlanguage/master/tmlanguage.json",
  "name": "pikoc",
  "scopeName": "source.pikoc",
  "fileTypes": ["pi"],
  "patterns": [{"include": "#code"}],
  "repository": {
    "code": {"patterns": [
      {"include": "#comments"}, {"include": "#strings"}, {"include": "#decorators"},
      {"include": "#declarations"}, {"include": "#keywords"}, {"include": "#constants"},
      {"include": "#types"}, {"include": "#numbers"}, {"include": "#calls"},
      {"include": "#operators"}, {"include": "#braces"}, {"include": "#identifiers"}]},
    "comments": {"patterns": [
      {"name": "comment.block.documentation.pikoc", "begin": r"/\*\*(?!/)", "end": r"\*/",
       "beginCaptures": {"0": {"name": "punctuation.definition.comment.pikoc"}},
       "endCaptures": {"0": {"name": "punctuation.definition.comment.pikoc"}}},
      {"name": "comment.block.pikoc", "begin": r"/\*", "end": r"\*/",
       "beginCaptures": {"0": {"name": "punctuation.definition.comment.pikoc"}},
       "endCaptures": {"0": {"name": "punctuation.definition.comment.pikoc"}}},
      {"name": "comment.line.documentation.pikoc", "match": r"///.*$"},
      {"name": "comment.line.double-slash.pikoc", "match": r"//.*$"}]},
    "strings": {"patterns": [
      {"name": "string.quoted.double.pikoc", "begin": '"', "end": r'"|$',
       "patterns": [esc]},
      {"name": "string.quoted.single.pikoc", "begin": "'", "end": r"'|$",
       "patterns": [esc]},
      {"name": "string.template.pikoc", "begin": "`", "end": "`",
       "patterns": [esc, {"include": "#interpolation"}]}]},
    "interpolation": {
      "name": "meta.template.expression.pikoc", "contentName": "meta.embedded.line.pikoc",
      "begin": r"\$\{", "end": r"\}",
      "beginCaptures": {"0": {"name": "punctuation.definition.template-expression.begin.pikoc"}},
      "endCaptures": {"0": {"name": "punctuation.definition.template-expression.end.pikoc"}},
      "patterns": [{"include": "#code"}]},
    "braces": {"begin": r"\{", "end": r"\}", "patterns": [{"include": "#code"}]},
    "decorators": {"match": r"(@)(" + ID + ")",
      "captures": {"1": {"name": "punctuation.decorator.pikoc"}, "2": {"name": "entity.name.function.decorator.pikoc"}}},
    "declarations": {"patterns": [
      {"match": r"(?<![\w$])(class|interface|struct|enum|decorator)\s+(" + ID + ")",
       "captures": {"1": {"name": "storage.type.pikoc"}, "2": {"name": "entity.name.type.pikoc"}}},
      {"match": r"(?<![\w$])(type)\s+(" + ID + r")(?=\s*(<[^=]*>)?\s*=)",
       "captures": {"1": {"name": "storage.type.pikoc"}, "2": {"name": "entity.name.type.alias.pikoc"}}},
      {"match": r"(?<![\w$])(function)(\s*\*)?\s+(" + ID + ")",
       "captures": {"1": {"name": "storage.type.function.pikoc"}, "2": {"name": "keyword.generator.asterisk.pikoc"}, "3": {"name": "entity.name.function.pikoc"}}},
      {"match": r"(?<![\w$])(const|let)\s+(" + ID + ")",
       "captures": {"1": {"name": "storage.type.pikoc"}, "2": {"name": "variable.other.declaration.pikoc"}}},
      # `reactive count = 0`, also as a field (`private reactive step = 1`): contextual, a
      # keyword only before the declared name (spec §16.1).
      {"match": r"(?<![\w$.])(reactive)\s+(" + ID + ")",
       "captures": {"1": {"name": "storage.type.pikoc"}, "2": {"name": "variable.other.declaration.pikoc"}}}]},
    "keywords": {"patterns": [{"name": k, "match": words(v)} for k, v in KW.items()] + [
      # Contextual words (identifiers elsewhere): `for (x of xs)`, `import … from "m"`,
      # `arena { … }`.
      {"name": "keyword.control.pikoc", "match": r"(?<=\s)of(?=\s)"},
      {"name": "keyword.control.import.pikoc", "match": r"(?<![\w$.])from(?=\s*[\"'])"},
      {"name": "keyword.control.pikoc", "match": r"(?<![\w$.])arena(?=\s*\{)"},
      # `get size()` / `set size(v)`: a keyword only before a member name.
      {"name": "storage.type.pikoc", "match": r"(?<![\w$.])(get|set)(?=\s+[A-Za-z_$#\[])"}]},
    "constants": {"patterns": [
      {"name": "constant.language.pikoc", "match": words("true false null")},
      {"name": "variable.language.pikoc", "match": words("this super")}]},
    "types": {"patterns": [
      {"name": "support.type.primitive.pikoc", "match": words(PRIM)},
      {"name": "entity.name.type.pikoc", "match": r"(?<![\w$])[A-Z][A-Za-z0-9_$]*(?![\w$])"}]},
    "numbers": {"name": "constant.numeric.pikoc",
      "match": r"(?<![\w$])(0[xX][0-9A-Fa-f_]+|0[oO][0-7_]+|0[bB][01_]+|[0-9][0-9_]*(\.[0-9][0-9_]*)?([eE][+-]?[0-9]+)?)(i8|i16|i32|i64|u8|u16|u32|u64|isize|usize|f32|f64)?(?![\w$])"},
    "calls": {"match": "(" + ID + r")(?=\s*(<[A-Za-z0-9_$<>,\s\[\]?|]*>)?\()",
      "captures": {"1": {"name": "entity.name.function.pikoc"}}},
    # Last: what the rules above didn't claim (keywords, types and calls win at the same
    # position). Scoped like TypeScript's, so themes color them, also inside `${…}`.
    "identifiers": {"patterns": [
      {"name": "variable.other.property.pikoc", "match": r"(?<=[^.]\.)" + ID + r"(?![\w$])"},
      {"name": "variable.other.object.pikoc", "match": ID + r"(?=\s*\??\.(?!\.))"},
      {"name": "variable.other.readwrite.pikoc", "match": ID}]},
    "operators": {"patterns": [
      {"name": "storage.type.function.arrow.pikoc", "match": "=>"},
      {"name": "keyword.operator.spread.pikoc", "match": r"\.\.\.|\.\."},
      {"name": "keyword.operator.optional.pikoc", "match": r"\?\?=?|\?\."},
      {"name": "keyword.operator.comparison.pikoc", "match": r"===?|!==?|<=|>="},
      {"name": "keyword.operator.logical.pikoc", "match": r"&&=?|\|\|=?|!"},
      {"name": "keyword.operator.assignment.pikoc", "match": r"(\*\*|<<|>>>|>>|[-+*/%&|^])?="},
      {"name": "keyword.operator.arithmetic.pikoc", "match": r"\+\+|--|\*\*|[-+*/%]"},
      {"name": "keyword.operator.bitwise.pikoc", "match": r"<<|>>>|>>|[&|^~]"}]},
  },
}
open("editors/vscode/syntaxes/pikoc.tmLanguage.json", "w").write(json.dumps(g, indent=2) + "\n")
md = {
  "scopeName": "markdown.pikoc.codeblock",
  "injectionSelector": "L:text.html.markdown",
  "patterns": [{"include": "#pikoc-code-block"}],
  "repository": {"pikoc-code-block": {
    "name": "markup.fenced_code.block.markdown",
    "begin": r"(^|\G)(\s*)(`{3,}|~{3,})\s*(?i:(pikoc)(\s+[^`~]*)?$)",
    "end": r"(^|\G)(\2|\s{0,3})(\3)\s*$",
    "beginCaptures": {"3": {"name": "punctuation.definition.markdown"}, "4": {"name": "fenced_code.block.language.markdown"}},
    "endCaptures": {"3": {"name": "punctuation.definition.markdown"}},
    "patterns": [{"begin": r"(^|\G)(\s*)(.*)", "while": r"(^|\G)(?!\s*([`~]{3,})\s*$)",
                  "contentName": "meta.embedded.block.pikoc", "patterns": [{"include": "source.pikoc"}]}]}},
}
open("editors/vscode/syntaxes/pikoc.markdown.tmLanguage.json", "w").write(json.dumps(md, indent=2) + "\n")
