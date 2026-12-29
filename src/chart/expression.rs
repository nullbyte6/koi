//! Reads a formula of `x`, such as `2x^2 - sin(x)`, and computes it.

/// Deepest nesting a formula may have.
const DEPTH: usize = 32;

/// A function of one number that a formula may call, such as `sin`.
type Mathematical = fn(f64) -> f64;

/// A formula ready to be computed.
pub enum Expression {
    Number(f64),
    Variable,
    Negative(Box<Expression>),
    Operation(Operator, Box<Expression>, Box<Expression>),
    Function(Mathematical, Box<Expression>),
}

/// Operation between two parts of a formula.
#[derive(Clone, Copy)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
}

impl Expression {
    /// The formula written in `text`, or none if it cannot be read.
    pub fn parse(text: &str) -> Option<Self> {
        let text: String = text
            .replace('²', "^2")
            .replace('³', "^3")
            .replace("**", "^")
            .replace(['·', '×'], "*")
            .replace('−', "-")
            .replace('π', "pi")
            .to_lowercase();
        let mut reader: Reader = Reader {
            characters: text.chars().filter(|next: &char| *next != ' ').collect(),
            position: 0,
            depth: 0,
        };
        let expression: Self = reader.sum()?;
        (reader.position == reader.characters.len()).then_some(expression)
    }

    /// Value of the formula at `x`, which is not finite where it has none.
    pub fn at(&self, x: f64) -> f64 {
        match self {
            Self::Number(number) => *number,
            Self::Variable => x,
            Self::Negative(inner) => -inner.at(x),
            Self::Function(function, inner) => function(inner.at(x)),
            Self::Operation(operator, left, right) => {
                let (left, right): (f64, f64) = (left.at(x), right.at(x));
                match operator {
                    Operator::Add => left + right,
                    Operator::Subtract => left - right,
                    Operator::Multiply => left * right,
                    Operator::Divide => left / right,
                    Operator::Power => left.powf(right),
                }
            }
        }
    }
}

/// Position while a formula is read.
struct Reader {
    characters: Vec<char>,
    position: usize,
    depth: usize,
}

impl Reader {
    /// The character that comes next.
    fn next(&self) -> Option<char> {
        self.characters.get(self.position).copied()
    }

    /// Moves past the character that comes next if it is `expected`.
    fn take(&mut self, expected: char) -> bool {
        let found: bool = self.next() == Some(expected);
        if found {
            self.position += 1;
        }
        found
    }

    /// Terms added or subtracted.
    fn sum(&mut self) -> Option<Expression> {
        let mut left: Expression = self.product()?;
        loop {
            let operator: Operator = if self.take('+') {
                Operator::Add
            } else if self.take('-') {
                Operator::Subtract
            } else {
                return Some(left);
            };
            left = Expression::Operation(operator, Box::new(left), Box::new(self.product()?));
        }
    }

    /// Factors multiplied or divided. Two written together, as in `2x`, are multiplied.
    fn product(&mut self) -> Option<Expression> {
        let mut left: Expression = self.signed()?;
        loop {
            let together: bool = self
                .next()
                .is_some_and(|next: char| next.is_alphanumeric() || next == '(');
            let operator: Operator = if self.take('*') || together {
                Operator::Multiply
            } else if self.take('/') {
                Operator::Divide
            } else {
                return Some(left);
            };
            left = Expression::Operation(operator, Box::new(left), Box::new(self.signed()?));
        }
    }

    /// A power with the sign in front of it, which applies to all of it.
    fn signed(&mut self) -> Option<Expression> {
        self.depth += 1;
        if self.depth > DEPTH {
            return None;
        }
        let expression: Expression = if self.take('-') {
            Expression::Negative(Box::new(self.signed()?))
        } else if self.take('+') {
            self.signed()?
        } else {
            self.power()?
        };
        self.depth -= 1;
        Some(expression)
    }

    /// A value, maybe raised to another.
    fn power(&mut self) -> Option<Expression> {
        let base: Expression = self.value()?;
        if !self.take('^') {
            return Some(base);
        }
        let exponent: Expression = self.signed()?;
        Some(Expression::Operation(
            Operator::Power,
            Box::new(base),
            Box::new(exponent),
        ))
    }

    /// A number, `x`, a constant, a function or a formula in parentheses.
    fn value(&mut self) -> Option<Expression> {
        if self.take('(') {
            let inner: Expression = self.sum()?;
            return self.take(')').then_some(inner);
        }
        if self
            .next()
            .is_some_and(|next: char| next.is_ascii_digit() || next == '.')
        {
            return self.number();
        }
        self.named()
    }

    /// A number written with digits.
    fn number(&mut self) -> Option<Expression> {
        let start: usize = self.position;
        while self
            .next()
            .is_some_and(|next: char| next.is_ascii_digit() || next == '.')
        {
            self.position += 1;
        }
        let digits: String = self.characters[start..self.position].iter().collect();
        digits.parse().ok().map(Expression::Number)
    }

    /// The variable, a constant or a function with its argument.
    fn named(&mut self) -> Option<Expression> {
        if self.word("x") {
            return Some(Expression::Variable);
        }
        if self.word("pi") {
            return Some(Expression::Number(std::f64::consts::PI));
        }
        let functions: [(&str, Mathematical); 11] = [
            ("sqrt", f64::sqrt),
            ("asin", f64::asin),
            ("acos", f64::acos),
            ("atan", f64::atan),
            ("sin", f64::sin),
            ("cos", f64::cos),
            ("tan", f64::tan),
            ("abs", f64::abs),
            ("exp", f64::exp),
            ("log", f64::log10),
            ("ln", f64::ln),
        ];
        for (name, function) in functions {
            if self.word(name) {
                let argument: Expression = self.value()?;
                return Some(Expression::Function(function, Box::new(argument)));
            }
        }
        self.word("e")
            .then_some(Expression::Number(std::f64::consts::E))
    }

    /// Moves past `word` if it comes next.
    fn word(&mut self, word: &str) -> bool {
        let end: usize = self.position + word.chars().count();
        let found: bool = self
            .characters
            .get(self.position..end)
            .is_some_and(|next: &[char]| next.iter().copied().eq(word.chars()));
        if found {
            self.position = end;
        }
        found
    }
}
