//! Sums typed into the launcher: numbers, `+ - * / ^`, `%` after a number
//! for a hundredth of it, brackets, a few functions and `pi` and `e`. What
//! this can't read, `qalc` may, where it is installed (units, currencies).

/// The value of `text`, where it reads as a sum and is one: something more
/// than a number alone, as a number typed is not to be summed.
pub fn eval(text: &str) -> Option<f64> {
    let tokens = tokens(text)?;
    let summed = tokens
        .iter()
        .any(|token| matches!(token, Token::Op(_) | Token::Name(_) | Token::Open | Token::Percent));
    if !summed {
        return None;
    }
    let mut parser = Parser { tokens, at: 0 };
    let value = parser.sum()?;
    (parser.at == parser.tokens.len() && value.is_finite()).then_some(value)
}

/// A value as it is shown: whole numbers without a point, the rest to ten
/// places, trailing zeros gone.
pub fn show(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{value:.0}");
    }
    let text = format!("{value:.10}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Op(char),
    Percent,
    Open,
    Close,
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut all = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if c.is_whitespace() {
            at += 1;
        } else if c.is_ascii_digit() || c == '.' || c == ',' {
            let start = at;
            while at < chars.len() && (chars[at].is_ascii_digit() || chars[at] == '.' || chars[at] == ',') {
                at += 1;
            }
            let number: String = chars[start..at]
                .iter()
                .map(|c| if *c == ',' { '.' } else { *c })
                .collect();
            all.push(Token::Number(number.parse().ok()?));
        } else if c.is_alphabetic() {
            let start = at;
            while at < chars.len() && chars[at].is_alphanumeric() {
                at += 1;
            }
            all.push(Token::Name(chars[start..at].iter().collect::<String>().to_lowercase()));
        } else {
            all.push(match c {
                '+' | '-' | '*' | '/' | '^' => Token::Op(c),
                '×' => Token::Op('*'),
                '÷' => Token::Op('/'),
                '%' => Token::Percent,
                '(' => Token::Open,
                ')' => Token::Close,
                _ => return None,
            });
            at += 1;
        }
    }
    Some(all)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn take(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    /// Terms added and taken away.
    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        while let Some(Token::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.at += 1;
            let right = self.product()?;
            value = if op == '+' { value + right } else { value - right };
        }
        Some(value)
    }

    /// Factors multiplied and divided.
    fn product(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        while let Some(Token::Op(op @ ('*' | '/'))) = self.peek().cloned() {
            self.at += 1;
            let right = self.unary()?;
            value = if op == '*' { value * right } else { value / right };
        }
        Some(value)
    }

    /// A power, to the right: 2^3^2 is 2^9, and -2^2 is -4.
    fn power(&mut self) -> Option<f64> {
        let base = self.percent()?;
        if let Some(Token::Op('^')) = self.peek() {
            self.at += 1;
            let exponent = self.unary()?;
            return Some(base.powf(exponent));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Op('-')) => {
                self.at += 1;
                Some(-self.unary()?)
            }
            Some(Token::Op('+')) => {
                self.at += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    /// An atom, a hundredth of it where `%` follows.
    fn percent(&mut self) -> Option<f64> {
        let mut value = self.atom()?;
        while let Some(Token::Percent) = self.peek() {
            self.at += 1;
            value /= 100.0;
        }
        Some(value)
    }

    fn atom(&mut self) -> Option<f64> {
        match self.take()? {
            Token::Number(value) => Some(value),
            Token::Open => {
                let value = self.sum()?;
                (self.take()? == Token::Close).then_some(value)
            }
            Token::Name(name) => match name.as_str() {
                "pi" | "π" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                _ => {
                    let argument = self.atom_after_name()?;
                    Some(match name.as_str() {
                        "sqrt" => argument.sqrt(),
                        "abs" => argument.abs(),
                        "ln" => argument.ln(),
                        "log" => argument.log10(),
                        "exp" => argument.exp(),
                        "sin" => argument.sin(),
                        "cos" => argument.cos(),
                        "tan" => argument.tan(),
                        "round" => argument.round(),
                        "floor" => argument.floor(),
                        "ceil" => argument.ceil(),
                        _ => return None,
                    })
                }
            },
            _ => None,
        }
    }

    /// What a function is of: in brackets, or the atom right after it.
    fn atom_after_name(&mut self) -> Option<f64> {
        self.percent()
    }
}

/// Whether `qalc` may read `text`: it has a digit, and `qalc` is there.
pub fn qalc_may(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_digit())
        && std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("qalc").is_file()))
}

/// What `qalc` makes of `text`, waited on: for a thread of its own.
pub fn qalc(text: &str) -> Option<String> {
    let out = std::process::Command::new("qalc")
        .args(["-t", text])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let answer = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    // It says the same back, or an error, when it reads nothing.
    let worth = out.status.success() && !answer.is_empty() && answer != text.trim() && !answer.contains("error");
    worth.then_some(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_read_as_arithmetic_has_them() {
        assert_eq!(eval("1 + 2 * 3"), Some(7.0));
        assert_eq!(eval("(1 + 2) * 3"), Some(9.0));
        assert_eq!(eval("2^3^2"), Some(512.0));
        assert_eq!(eval("-2^2"), Some(-4.0));
        assert_eq!(eval("50%"), Some(0.5));
        assert_eq!(eval("200 * 15%"), Some(30.0));
        assert_eq!(eval("1,5 * 2"), Some(3.0));
        assert_eq!(eval("sqrt(16) + abs(-2)"), Some(6.0));
        assert_eq!(eval("round 2.6"), Some(3.0));
        assert_eq!(eval("6 ÷ 4 × 2"), Some(3.0));
        assert!((eval("sin(pi / 2)").unwrap() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn what_is_no_sum_is_none() {
        // A number alone, words, a sum left open, nothing finite.
        assert_eq!(eval("42"), None);
        assert_eq!(eval("firefox"), None);
        assert_eq!(eval("2 +"), None);
        assert_eq!(eval("(2"), None);
        assert_eq!(eval("1 / 0"), None);
        assert_eq!(eval("2 $ 3"), None);
        assert_eq!(eval("foo(2)"), None);
    }

    #[test]
    fn values_show_without_what_says_nothing() {
        assert_eq!(show(7.0), "7");
        assert_eq!(show(0.5), "0.5");
        assert_eq!(show(1.0 / 3.0), "0.3333333333");
        assert_eq!(show(-2.25), "-2.25");
    }
}
