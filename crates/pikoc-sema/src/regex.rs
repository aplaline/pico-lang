//! Compile-time checking of regex literals (spec §1, §13.7): the same rules and messages as
//! the runtime parser in `stdlib/core/regex.pi` (`__RParser`), so `/(abc/` is a compile
//! error and a literal that passes can't fail at runtime.

/// Checks `pattern` and `flags`; the message JavaScript would give otherwise.
pub fn validate(pattern: &str, flags: &str) -> Result<(), String> {
    let mut seen = String::new();
    for f in flags.chars() {
        if !"dgimsuvy".contains(f) || seen.contains(f) {
            return Err(format!(
                "Invalid flags supplied to RegExp constructor '{flags}'"
            ));
        }
        seen.push(f);
    }
    let src = if pattern.is_empty() { "(?:)" } else { pattern };
    let mut p = Parser {
        p: src.chars().map(|c| c as i64).collect(),
        i: 0,
        groups: 0,
        names: Vec::new(),
        refs: Vec::new(),
        max_backref: 0,
        unicode: flags.contains('u') || flags.contains('v'),
        vmode: flags.contains('v'),
    };
    p.parse()
        .map_err(|m| format!("Invalid regular expression: /{src}/{flags}: {m}"))
}

struct Parser {
    p: Vec<i64>,
    i: usize,
    groups: i64,
    names: Vec<String>,
    refs: Vec<String>,
    max_backref: i64,
    /// `u` or `v`: `\p{…}` is a property (#62).
    unicode: bool,
    /// `v`: class set expressions.
    vmode: bool,
}

type R<T> = Result<T, &'static str>;

/// What an atom was, for "Nothing to repeat".
#[derive(PartialEq)]
enum Atom {
    Repeatable,
    Assertion,
}

fn hex_value(c: i64) -> Option<i64> {
    char::from_u32(c as u32)?.to_digit(16).map(i64::from)
}

impl Parser {
    fn peek(&self) -> i64 {
        self.p.get(self.i).copied().unwrap_or(-1)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == c as i64 {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn parse(&mut self) -> R<()> {
        self.alternation()?;
        if self.i < self.p.len() {
            return Err("Unmatched ')'");
        }
        for r in &self.refs {
            if !self.names.contains(r) {
                return Err("Invalid named capture referenced");
            }
        }
        if self.max_backref > self.groups {
            return Err("Invalid escape");
        }
        Ok(())
    }

    fn alternation(&mut self) -> R<()> {
        self.sequence()?;
        while self.eat('|') {
            self.sequence()?;
        }
        Ok(())
    }

    fn sequence(&mut self) -> R<()> {
        while self.i < self.p.len() && self.peek() != '|' as i64 && self.peek() != ')' as i64 {
            self.quantified()?;
        }
        Ok(())
    }

    fn number(&mut self) -> Option<i64> {
        let mut n: i64 = 0;
        let mut digits = 0;
        while (48..=57).contains(&self.peek()) {
            n = (n * 10 + self.peek() - 48).min(100_000_000);
            self.i += 1;
            digits += 1;
        }
        (digits > 0).then_some(n)
    }

    /// `{n}`, `{n,}`, `{n,m}`: (min, max or -1); `None` (position unchanged) if it isn't one.
    fn braces(&mut self) -> Option<(i64, i64)> {
        let save = self.i;
        if !self.eat('{') {
            return None;
        }
        let Some(min) = self.number() else {
            self.i = save;
            return None;
        };
        let max = if self.eat(',') {
            self.number().unwrap_or(-1)
        } else {
            min
        };
        if !self.eat('}') {
            self.i = save;
            return None;
        }
        Some((min, max))
    }

    fn quantified(&mut self) -> R<()> {
        let atom = self.atom()?;
        let c = self.peek();
        let quantified = if c == '*' as i64 || c == '+' as i64 || c == '?' as i64 {
            self.i += 1;
            true
        } else if c == '{' as i64 {
            match self.braces() {
                Some((min, max)) => {
                    if max >= 0 && max < min {
                        return Err("numbers out of order in {} quantifier");
                    }
                    true
                }
                None => false,
            }
        } else {
            false
        };
        if quantified {
            if atom == Atom::Assertion {
                return Err("Nothing to repeat");
            }
            self.eat('?');
        }
        Ok(())
    }

    fn atom(&mut self) -> R<Atom> {
        let c = self.peek();
        self.i += 1;
        match char::from_u32(c as u32).unwrap_or('\0') {
            '^' | '$' => Ok(Atom::Assertion),
            '*' | '+' | '?' => Err("Nothing to repeat"),
            '{' => {
                self.i -= 1;
                if self.braces().is_some() {
                    return Err("Nothing to repeat");
                }
                self.i += 1;
                Ok(Atom::Repeatable)
            }
            '(' => self.group(),
            '[' => {
                self.char_class()?;
                Ok(Atom::Repeatable)
            }
            '\\' => self.escape(),
            _ => Ok(Atom::Repeatable),
        }
    }

    fn close(&mut self) -> R<()> {
        if self.eat(')') {
            Ok(())
        } else {
            Err("Unterminated group")
        }
    }

    fn group(&mut self) -> R<Atom> {
        if self.eat('?') {
            let c = self.peek();
            self.i += 1;
            match char::from_u32(c as u32).unwrap_or('\0') {
                ':' => {
                    self.alternation()?;
                    self.close()?;
                    return Ok(Atom::Repeatable);
                }
                '=' | '!' => {
                    self.alternation()?;
                    self.close()?;
                    return Ok(Atom::Repeatable);
                }
                '<' => {
                    if self.eat('=') || self.eat('!') {
                        self.alternation()?;
                        self.close()?;
                        return Ok(Atom::Assertion);
                    }
                    let name = self.group_name()?;
                    if self.names.contains(&name) {
                        return Err("Duplicate capture group name");
                    }
                    self.names.push(name);
                    self.groups += 1;
                    self.alternation()?;
                    self.close()?;
                    return Ok(Atom::Repeatable);
                }
                _ => return Err("Invalid group"),
            }
        }
        self.groups += 1;
        self.alternation()?;
        self.close()?;
        Ok(Atom::Repeatable)
    }

    fn group_name(&mut self) -> R<String> {
        let mut name = String::new();
        loop {
            let c = self.peek();
            if c < 0 {
                return Err("Invalid capture group name");
            }
            self.i += 1;
            if c == '>' as i64 {
                break;
            }
            let ch = char::from_u32(c as u32).unwrap_or('\0');
            let ok = ch.is_ascii_alphabetic()
                || ch == '_'
                || ch == '$'
                || (ch.is_ascii_digit() && !name.is_empty())
                || c > 127;
            if !ok {
                return Err("Invalid capture group name");
            }
            name.push(ch);
        }
        if name.is_empty() {
            return Err("Invalid capture group name");
        }
        Ok(name)
    }

    fn hex(&mut self, count: usize) -> R<i64> {
        let mut v = 0;
        for _ in 0..count {
            let d = hex_value(self.peek()).ok_or("Invalid Unicode escape")?;
            v = v * 16 + d;
            self.i += 1;
        }
        Ok(v)
    }

    /// A character escape's code point, or `None` for a class escape (`\d`, …).
    fn escape_char(&mut self, in_class: bool) -> R<Option<i64>> {
        let c = self.peek();
        if c < 0 {
            return Err("\\ at end of pattern");
        }
        self.i += 1;
        let ch = char::from_u32(c as u32).unwrap_or('\0');
        Ok(Some(match ch {
            'd' | 'D' | 'w' | 'W' | 's' | 'S' => return Ok(None),
            'p' | 'P' if self.unicode => {
                self.property()?;
                return Ok(None);
            }
            'n' => 10,
            'r' => 13,
            't' => 9,
            'v' => 11,
            'f' => 12,
            'b' if in_class => 8,
            '0' if !(48..=57).contains(&self.peek()) => 0,
            'x' => self.hex(2)?,
            'u' => {
                if self.eat('{') {
                    let mut v = 0;
                    let mut digits = 0;
                    while self.peek() != '}' as i64 {
                        let d = hex_value(self.peek()).ok_or("Invalid Unicode escape")?;
                        v = v * 16 + d;
                        digits += 1;
                        self.i += 1;
                        if v > 0x10FFFF {
                            return Err("Invalid Unicode escape");
                        }
                    }
                    self.i += 1;
                    if digits == 0 {
                        return Err("Invalid Unicode escape");
                    }
                    v
                } else {
                    self.hex(4)?
                }
            }
            'c' => {
                let l = self.peek();
                if char::from_u32(l as u32).is_some_and(|x| x.is_ascii_alphabetic()) {
                    self.i += 1;
                    l % 32
                } else {
                    return Err("Invalid unicode escape");
                }
            }
            '^' | '$' | '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
            | '/' => c,
            '-' if in_class => c,
            _ => return Err("Invalid escape"),
        }))
    }

    /// `{Name}` or `{Name=Value}` after `\p` (as `__RParser.property`).
    fn property(&mut self) -> R<()> {
        use crate::unicode_names::{BINARY, GC, SCRIPTS};
        if !self.eat('{') {
            return Err("Invalid property name");
        }
        let (mut name, mut value, mut eq) = (String::new(), String::new(), false);
        loop {
            let c = self.peek();
            if c < 0 {
                return Err("Invalid property name");
            }
            self.i += 1;
            let ch = char::from_u32(c as u32).unwrap_or('\0');
            if ch == '}' {
                break;
            }
            if ch == '=' && !eq {
                eq = true;
                continue;
            }
            if !(ch.is_ascii_alphanumeric() || ch == '_') {
                return Err("Invalid property name");
            }
            if eq { value.push(ch) } else { name.push(ch) }
        }
        let has = |list: &[&str], n: &str| list.binary_search(&n).is_ok();
        let ok = if eq {
            match name.as_str() {
                "General_Category" | "gc" => has(GC, &value),
                "Script" | "sc" | "Script_Extensions" | "scx" => has(SCRIPTS, &value),
                _ => false,
            }
        } else {
            has(GC, &name) || has(BINARY, &name)
        };
        if ok {
            Ok(())
        } else {
            Err("Invalid property name")
        }
    }

    fn escape(&mut self) -> R<Atom> {
        let c = self.peek();
        if c == 'b' as i64 || c == 'B' as i64 {
            self.i += 1;
            return Ok(Atom::Assertion);
        }
        if (49..=57).contains(&c) {
            let n = self.number().unwrap_or(0);
            self.max_backref = self.max_backref.max(n);
            return Ok(Atom::Repeatable);
        }
        if c == 'k' as i64 {
            self.i += 1;
            if !self.eat('<') {
                return Err("Invalid named reference");
            }
            let name = self.group_name()?;
            self.refs.push(name);
            return Ok(Atom::Repeatable);
        }
        self.escape_char(false)?;
        Ok(Atom::Repeatable)
    }

    fn char_class(&mut self) -> R<()> {
        if self.vmode {
            let neg = self.eat('^');
            if self.class_set_contents()? && neg {
                return Err("Negated character class may contain strings");
            }
            return Ok(());
        }
        self.eat('^');
        loop {
            let c = self.peek();
            if c < 0 {
                return Err("Unterminated character class");
            }
            if c == ']' as i64 {
                self.i += 1;
                return Ok(());
            }
            let lo = self.class_atom()?;
            if self.peek() == '-' as i64
                && self.i + 1 < self.p.len()
                && self.p[self.i + 1] != ']' as i64
            {
                self.i += 1;
                let hi = self.class_atom()?;
                match (lo, hi) {
                    (Some(lo), Some(hi)) if hi < lo => {
                        return Err("Range out of order in character class");
                    }
                    (Some(_), Some(_)) => {}
                    _ => return Err("Invalid character class"),
                }
            }
        }
    }

    fn is_op(&self, op: char) -> bool {
        self.peek() == op as i64 && self.p.get(self.i + 1) == Some(&(op as i64))
    }

    /// A `v`-mode class's operands up to `]` (as `__RParser.classSetContents`); whether it may
    /// contain strings.
    fn class_set_contents(&mut self) -> R<bool> {
        if self.eat(']') {
            return Ok(false);
        }
        let mut strings = self.class_set_operand()?;
        let op = if self.is_op('&') {
            '&'
        } else if self.is_op('-') {
            '-'
        } else {
            '\0'
        };
        loop {
            if self.eat(']') {
                return Ok(strings);
            }
            if self.peek() < 0 {
                return Err("Unterminated character class");
            }
            if op == '\0' {
                if self.is_op('&') || self.is_op('-') {
                    return Err("Invalid set operation in character class");
                }
                strings |= self.class_set_operand()?;
            } else {
                if !self.is_op(op) {
                    return Err("Invalid set operation in character class");
                }
                self.i += 2;
                let b = self.class_set_operand()?;
                // (An intersection keeps strings both have; a subtraction those of the left.)
                if op == '&' {
                    strings &= b;
                }
            }
        }
    }

    fn class_set_operand(&mut self) -> R<bool> {
        let c = self.peek();
        if c < 0 {
            return Err("Unterminated character class");
        }
        if c == '[' as i64 {
            self.i += 1;
            let neg = self.eat('^');
            let strings = self.class_set_contents()?;
            if neg && strings {
                return Err("Negated character class may contain strings");
            }
            return Ok(strings && !neg);
        }
        if c == '\\' as i64 && self.p.get(self.i + 1) == Some(&('q' as i64)) {
            self.i += 2;
            if !self.eat('{') {
                return Err("Invalid escape");
            }
            let (mut len, mut strings) = (0, false);
            loop {
                let d = self.peek();
                if d < 0 {
                    return Err("Unterminated character class");
                }
                self.i += 1;
                if d == '}' as i64 || d == '|' as i64 {
                    strings |= len != 1;
                    len = 0;
                    if d == '}' as i64 {
                        return Ok(strings);
                    }
                    continue;
                }
                if d == '\\' as i64 && self.escape_char(true)?.is_none() {
                    return Err("Invalid escape");
                }
                len += 1;
            }
        }
        let lo = self.class_atom()?;
        if lo.is_some() && self.peek() == '-' as i64 && !self.is_op('-') {
            self.i += 1;
            match (lo, self.class_atom()?) {
                (Some(lo), Some(hi)) if hi < lo => {
                    return Err("Range out of order in character class");
                }
                (Some(_), Some(_)) => {}
                _ => return Err("Invalid character class"),
            }
        }
        Ok(false)
    }

    fn class_atom(&mut self) -> R<Option<i64>> {
        let c = self.peek();
        self.i += 1;
        if c == '\\' as i64 {
            self.escape_char(true)
        } else {
            Ok(Some(c))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::validate;

    #[test]
    fn valid_patterns() {
        for p in [
            r"\d+(\.\d+)?",
            r"^(?<year>\d{4})-(?<m>\d\d)$",
            r"(a|b)*c{2,}?",
            r"[a-z\d_-]+",
            r"(?<=\$)\d+(?!px)",
            r"(\w)\1",
            r"\k<x>(?<x>a)",
            r"a{,5}",
            r"",
            r"\u{1F600}\x41\cJ",
        ] {
            assert_eq!(validate(p, "gimsuy"), Ok(()), "{p}");
        }
    }

    #[test]
    fn unicode_properties_and_v_sets() {
        for (p, f) in [
            (r"\p{L}", "u"),
            (r"\p{Letter}", "u"),
            (r"\p{gc=Lu}", "u"),
            (r"\p{Script=Greek}", "u"),
            (r"\p{scx=Hira}", "u"),
            (r"\P{Alphabetic}", "u"),
            (r"[\p{L}--[a-z]]", "v"),
            (r"[\p{L}&&\p{ASCII}]", "v"),
            (r"[[a-c][x-z]]", "v"),
            (r"[\q{abc|d}]", "v"),
        ] {
            assert_eq!(validate(p, f), Ok(()), "/{p}/{f}");
        }
        for (p, f, why) in [
            (r"\p{Nope}", "u", "Invalid property name"),
            (r"\p{gc=Greek}", "u", "Invalid property name"),
            (
                r"[^\q{ab}]",
                "v",
                "Negated character class may contain strings",
            ),
            (
                r"[a--b&&c]",
                "v",
                "Invalid set operation in character class",
            ),
        ] {
            let e = validate(p, f).unwrap_err();
            assert!(e.ends_with(why), "/{p}/{f}: {e}");
        }
    }

    #[test]
    fn invalid_patterns() {
        for (p, msg) in [
            ("(abc", "Unterminated group"),
            ("abc)", "Unmatched ')'"),
            ("*a", "Nothing to repeat"),
            ("a**", "Nothing to repeat"),
            ("^*", "Nothing to repeat"),
            ("[b-a]", "Range out of order in character class"),
            ("[abc", "Unterminated character class"),
            ("a{3,2}", "numbers out of order in {} quantifier"),
            ("(?<n>a)(?<n>b)", "Duplicate capture group name"),
            (r"\k<nope>", "Invalid named capture referenced"),
            (r"(a)\2", "Invalid escape"),
            (r"\q", "Invalid escape"),
            ("(?x)", "Invalid group"),
            ("a\\", "\\ at end of pattern"),
        ] {
            let e = validate(p, "").unwrap_err();
            assert!(e.ends_with(msg), "{p}: {e}");
        }
        assert!(validate("a", "gg").is_err());
        assert!(validate("a", "x").is_err());
    }
}
