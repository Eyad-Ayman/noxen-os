//! Calculator: keeps the typed expression and evaluates it with the usual
//! precedence (× ÷ before + −), like the Android and iOS calculators. The
//! scientific keys add brackets, powers, roots, factorials and functions.

#[derive(Default, Clone)]
pub struct Calc {
    /// What the user typed, with the display symbols (× ÷ −)
    pub expr: String,
    /// Live preview of the result, or the final result after "="
    pub result: String,
    /// Angles in radians instead of degrees: AC keeps the choice
    pub rad: bool,
    /// "=" was pressed: the next digit starts a new expression
    done: bool,
}

const MAX: usize = 40;
const FUNCS: [&str; 6] = ["sin", "cos", "tan", "ln", "log", "exp"];

fn is_op(c: char) -> bool {
    matches!(c, '+' | '−' | '×' | '÷')
}

/// A value ends here: an operator or a power can follow
fn ends_value(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '.' | ')' | 'π' | 'e' | '!')
}

impl Calc {
    fn clear(&mut self) {
        *self = Calc { rad: self.rad, ..Calc::default() };
    }

    fn last(&self) -> Option<char> {
        self.expr.chars().last()
    }

    fn room(&self) -> bool {
        self.expr.chars().count() < MAX
    }

    pub fn key(&mut self, k: &str) {
        match k {
            "AC" => self.clear(),
            "⌫" => {
                if self.done {
                    self.clear();
                } else {
                    // "sin(" goes in one tap
                    let f = FUNCS.iter().map(|f| format!("{f}(")).find(|f| self.expr.ends_with(f.as_str()));
                    match f {
                        Some(f) => self.expr.truncate(self.expr.len() - f.len()),
                        None => {
                            self.expr.pop();
                        }
                    }
                }
            }
            "=" => {
                if let Some(v) = eval_in(&self.expr, self.rad) {
                    self.result = format_num(v);
                    self.expr = self.result.clone();
                    self.done = true;
                    return;
                } else if !self.expr.is_empty() {
                    self.result = "Error".into();
                    return;
                }
            }
            "deg" => self.rad = !self.rad,
            "±" => self.negate(),
            "%" => {
                // Percent of the last number: 50% -> 0.5
                let (head, num) = self.split_last();
                if let Ok(v) = num.replace('−', "-").parse::<f64>() {
                    self.expr = format!("{head}{}", format_num(v / 100.0));
                }
                self.done = false;
            }
            "+" | "−" | "×" | "÷" => {
                self.done = false;
                let op = k.chars().next().unwrap();
                match self.last() {
                    // at the start, in a bracket or in a power: only a sign
                    None | Some('(') | Some('^') | Some('√') => {
                        if op == '−' {
                            self.expr.push('−');
                        }
                    }
                    // Replace an operator typed twice
                    Some(c) if is_op(c) => {
                        let before = self.expr.chars().rev().nth(1);
                        if before.map(|b| !matches!(b, '(' | '^' | '√')).unwrap_or(false) {
                            self.expr.pop();
                            self.expr.push(op);
                        }
                    }
                    Some('.') => {
                        self.expr.pop();
                        self.expr.push(op);
                    }
                    Some(_) => self.expr.push(op),
                }
            }
            "." => {
                if self.done {
                    self.clear();
                }
                let (_, num) = self.split_last();
                if !num.contains('.') {
                    self.times_after_value();
                    if num.is_empty() || num == "−" {
                        self.expr.push('0');
                    }
                    self.expr.push('.');
                }
            }
            "(" | "√" | "π" | "e" | "sin" | "cos" | "tan" | "ln" | "log" | "exp" => {
                if self.done {
                    self.clear();
                }
                if self.room() {
                    if self.last().map(ends_value).unwrap_or(false) {
                        self.expr.push('×');
                    }
                    self.expr.push_str(k);
                    if FUNCS.contains(&k) {
                        self.expr.push('(');
                    }
                }
            }
            ")" => {
                let open = self.expr.matches('(').count() > self.expr.matches(')').count();
                if open && self.last().map(ends_value).unwrap_or(false) {
                    self.expr.push(')');
                }
            }
            "^" | "x²" | "x!" | "1/x" => {
                if self.room() && self.last().map(ends_value).unwrap_or(false) {
                    self.done = false;
                    let (head, num) = self.split_last();
                    match k {
                        "1/x" if num.is_empty() => self.expr = format!("1÷({})", self.expr),
                        "1/x" => self.expr = format!("{head}(1÷{num})"),
                        _ => {
                            // the sign belongs to the number: (−5)², not −(5²)
                            if num.starts_with('−') {
                                self.expr = format!("{head}({num})");
                            }
                            self.expr.push_str(match k {
                                "x²" => "^2",
                                "x!" => "!",
                                _ => "^",
                            });
                        }
                    }
                }
            }
            d if d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()) => {
                if self.done {
                    self.clear();
                }
                self.times_after_value();
                let (_, num) = self.split_last();
                // No leading zeros like "007"
                if num == "0" || num == "−0" {
                    self.expr.pop();
                }
                if self.room() {
                    self.expr.push_str(d);
                }
            }
            _ => {}
        }
        self.preview();
    }

    /// A number after a bracket, π or a factorial: multiplied by it
    fn times_after_value(&mut self) {
        if matches!(self.last(), Some(')' | 'π' | 'e' | '!')) {
            self.expr.push('×');
        }
    }

    /// Splits "12+3.5" into ("12+", "3.5"). "1e20" is one number
    fn split_last(&self) -> (String, String) {
        let chars: Vec<char> = self.expr.chars().collect();
        let digit = |i: usize| chars[i].is_ascii_digit() || chars[i] == '.';
        let mut i = chars.len();
        loop {
            while i > 0 && digit(i - 1) {
                i -= 1;
            }
            let more = i < chars.len();
            if more && i >= 2 && chars[i - 1] == 'e' && digit(i - 2) {
                i -= 1;
            } else if more && i >= 3 && chars[i - 1] == '−' && chars[i - 2] == 'e' && digit(i - 3) {
                i -= 2;
            } else {
                break;
            }
        }
        // A minus at the start, or right after another operator, is a sign
        if i > 0 && chars[i - 1] == '−' && (i == 1 || is_op(chars[i - 2]) || matches!(chars[i - 2], '(' | '^' | '√')) {
            i -= 1;
        }
        (chars[..i].iter().collect(), chars[i..].iter().collect())
    }

    fn negate(&mut self) {
        let (head, num) = self.split_last();
        if num.is_empty() {
            return;
        }
        self.expr = match num.strip_prefix('−') {
            Some(rest) => format!("{head}{rest}"),
            None => format!("{head}−{num}"),
        };
        self.done = false;
    }

    fn preview(&mut self) {
        let sum = self.expr.chars().skip(1).any(is_op) || self.expr.chars().any(|c| matches!(c, '^' | '!' | '(' | '√' | 'π' | 'e'));
        self.result = match eval_in(&self.expr, self.rad) {
            // Show a preview only once there is an operation to preview
            Some(v) if sum => format_num(v),
            _ => String::new(),
        };
    }
}

/// Evaluates "12+3×4" → 24. None when incomplete or invalid (division by zero).
/// Angles in degrees
pub fn eval(expr: &str) -> Option<f64> {
    eval_in(expr, false)
}

pub fn eval_in(expr: &str, rad: bool) -> Option<f64> {
    let mut p = Parser { c: expr.chars().collect(), i: 0, rad, deep: 0 };
    let v = p.sum()?;
    (p.i == p.c.len() && v.is_finite()).then_some(v)
}

struct Parser {
    c: Vec<char>,
    i: usize,
    rad: bool,
    /// brackets in brackets: a pasted wall of them must not fill the stack
    deep: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(op @ ('+' | '−')) = self.peek() {
            self.i += 1;
            let b = self.product()?;
            v = if op == '+' { v + b } else { v - b };
        }
        Some(v)
    }

    fn product(&mut self) -> Option<f64> {
        let mut v = self.signed()?;
        loop {
            match self.peek() {
                Some('×') => {
                    self.i += 1;
                    v *= self.signed()?;
                }
                Some('÷') => {
                    self.i += 1;
                    let b = self.signed()?;
                    if b == 0.0 {
                        return None;
                    }
                    v /= b;
                }
                // 2π, 3(4+1)
                Some(c) if matches!(c, '(' | 'π' | '√') || c.is_ascii_alphabetic() => v *= self.power()?,
                _ => return Some(v),
            }
        }
    }

    fn signed(&mut self) -> Option<f64> {
        self.deep += 1;
        if self.deep > 64 {
            return None;
        }
        let v = if self.peek() == Some('−') {
            self.i += 1;
            -self.signed()?
        } else {
            self.power()?
        };
        self.deep -= 1;
        Some(v)
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.value()?;
        if self.peek() == Some('^') {
            self.i += 1;
            return Some(base.powf(self.signed()?));
        }
        Some(base)
    }

    fn value(&mut self) -> Option<f64> {
        let mut v = self.atom()?;
        while self.peek() == Some('!') {
            self.i += 1;
            if v < 0.0 || v.fract() != 0.0 || v > 170.0 {
                return None;
            }
            v = (1..=v as u32).map(f64::from).product();
        }
        Some(v)
    }

    fn atom(&mut self) -> Option<f64> {
        match self.peek()? {
            '(' => {
                self.i += 1;
                self.bracket()
            }
            'π' => {
                self.i += 1;
                Some(std::f64::consts::PI)
            }
            '√' => {
                self.i += 1;
                self.deep += 1;
                if self.deep > 64 {
                    return None;
                }
                let v = self.value()?;
                self.deep -= 1;
                (v >= 0.0).then(|| v.sqrt())
            }
            c if c.is_ascii_digit() || c == '.' => self.number(),
            c if c.is_ascii_alphabetic() => self.function(),
            _ => None,
        }
    }

    /// After "(": up to its ")", which can be missing at the end
    fn bracket(&mut self) -> Option<f64> {
        let v = self.sum()?;
        match self.peek() {
            Some(')') => {
                self.i += 1;
                Some(v)
            }
            None => Some(v),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<f64> {
        let digit = |c: Option<&char>| c.map(|c| c.is_ascii_digit()).unwrap_or(false);
        let mut s = String::new();
        while let Some(c) = self.peek().filter(|c| c.is_ascii_digit() || *c == '.') {
            s.push(c);
            self.i += 1;
        }
        // 1e20, 1e−9: how a long result is written
        if self.peek() == Some('e') {
            let minus = self.c.get(self.i + 1) == Some(&'−');
            let from = self.i + 1 + minus as usize;
            if digit(self.c.get(from)) {
                s.push_str(if minus { "e-" } else { "e" });
                self.i = from;
                while let Some(c) = self.peek().filter(char::is_ascii_digit) {
                    s.push(c);
                    self.i += 1;
                }
            }
        }
        s.parse().ok()
    }

    fn function(&mut self) -> Option<f64> {
        let from = self.i;
        while self.peek().map(|c| c.is_ascii_alphabetic()).unwrap_or(false) {
            self.i += 1;
        }
        let name: String = self.c[from..self.i].iter().collect();
        if name == "e" {
            return Some(std::f64::consts::E);
        }
        if !FUNCS.contains(&name.as_str()) || self.peek() != Some('(') {
            return None;
        }
        self.i += 1;
        let x = self.bracket()?;
        let a = if self.rad { x } else { x.to_radians() };
        // sin(180°) is 0, not 0.0000000000000001
        let clean = |v: f64| if v.abs() < 1e-15 { 0.0 } else { v };
        match name.as_str() {
            "sin" => Some(clean(a.sin())),
            "cos" => Some(clean(a.cos())),
            "tan" => (clean(a.cos()) != 0.0).then(|| clean(a.tan())),
            "ln" => (x > 0.0).then(|| x.ln()),
            "log" => (x > 0.0).then(|| x.log10()),
            _ => Some(x.exp()),
        }
    }
}

/// 0.1+0.2 shows "0.3", big and tiny numbers in scientific notation
pub fn format_num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    let s = if !(1e-9..1e15).contains(&a) {
        let s = format!("{v:.6e}");
        // 1.500000e3 -> 1.5e3
        match s.split_once('e') {
            Some((m, e)) => {
                let m = m.trim_end_matches('0').trim_end_matches('.');
                format!("{m}e{e}")
            }
            None => s,
        }
    } else {
        let s = format!("{v:.10}");
        let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
        if s == "-0" { "0".into() } else { s }
    };
    s.replace('-', "−")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(keys: &[&str]) -> Calc {
        let mut c = Calc::default();
        for k in keys {
            c.key(k);
        }
        c
    }

    #[test]
    fn precedence() {
        assert_eq!(eval("2+3×4"), Some(14.0));
        assert_eq!(eval("10−4÷2"), Some(8.0));
        assert_eq!(eval("−3×−2"), Some(6.0));
        assert_eq!(eval("1÷0"), None);
        assert_eq!(eval("2+"), None);
    }

    #[test]
    fn typing() {
        let c = run(&["1", "2", "+", "3", "="]);
        assert_eq!(c.result, "15");
        let c = run(&["0", ".", "1", "+", "0", ".", "2", "="]);
        assert_eq!(c.result, "0.3");
        let c = run(&["5", "+", "×", "2"]);
        assert_eq!(c.expr, "5×2");
        assert_eq!(c.result, "10");
        let c = run(&["0", "0", "7"]);
        assert_eq!(c.expr, "7");
        let c = run(&["1", "÷", "0", "="]);
        assert_eq!(c.result, "Error");
    }

    #[test]
    fn sign_and_percent() {
        let c = run(&["5", "±"]);
        assert_eq!(c.expr, "−5");
        let c = run(&["2", "0", "0", "×", "5", "0", "%", "="]);
        assert_eq!(c.result, "100");
        let c = run(&["9", "−", "3", "±", "="]);
        assert_eq!(c.result, "12");
    }

    #[test]
    fn after_equals() {
        let c = run(&["2", "×", "3", "=", "+", "1", "="]);
        assert_eq!(c.result, "7");
        let c = run(&["2", "×", "3", "=", "4"]);
        assert_eq!(c.expr, "4");
    }

    #[test]
    fn scientific() {
        assert_eq!(eval("2^3^2"), Some(512.0));
        assert_eq!(eval("−3^2"), Some(-9.0));
        assert_eq!(eval("(2+3)×4"), Some(20.0));
        assert_eq!(eval("√9+5!"), Some(123.0));
        assert_eq!(eval("2(3+4"), Some(14.0));
        assert_eq!(eval("sin(30)").map(format_num).as_deref(), Some("0.5"));
        assert_eq!(eval("sin(180)"), Some(0.0));
        assert_eq!(eval("tan(90)"), None);
        assert_eq!(eval("log(1000)").map(format_num).as_deref(), Some("3"));
        assert_eq!(eval("1e20×2"), Some(2e20));
        assert_eq!(eval("1e−2"), Some(0.01));
        assert_eq!(eval("ln(0)"), None);
        assert_eq!(eval("√−4"), None);
        assert_eq!(eval("2.5!"), None);
        assert_eq!(eval("foo(2)"), None);
        assert_eq!(eval(&"(".repeat(50_000)), None);
        assert_eq!(eval(&"−".repeat(50_000)), None);
        assert_eq!(eval(&"√".repeat(50_000)), None);
        assert!((eval_in("sin(π÷2)", true).unwrap() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn scientific_typing() {
        assert_eq!(run(&["5", "±", "x²"]).expr, "(−5)^2");
        assert_eq!(run(&["5", "±", "x²"]).result, "25");
        assert_eq!(run(&["4", "1/x", "="]).result, "0.25");
        assert_eq!(run(&["8", "÷", "4", "1/x", "="]).result, "32");
        assert_eq!(run(&["2", "π"]).expr, "2×π");
        assert_eq!(run(&["(", "1", "+", "2", ")", "3"]).expr, "(1+2)×3");
        assert_eq!(run(&["sin", "⌫"]).expr, "");
        assert_eq!(run(&["2", ")"]).expr, "2");
        assert_eq!(run(&["(", "+", "×", "−", "+"]).expr, "(−");
        assert!(run(&["deg", "5", "AC"]).rad);
    }

    #[test]
    fn formatting() {
        assert_eq!(format_num(1.0 / 3.0), "0.3333333333");
        assert_eq!(format_num(-2.5), "−2.5");
        assert_eq!(format_num(1e20), "1e20");
    }
}
