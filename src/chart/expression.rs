//! Reads a formula, either of `x`, such as `2x^2 - sin(x)`, or of named values, such as
//! `bill / people`, and computes it.

/// Deepest nesting a formula may have.
const DEPTH: usize = 32;

/// A function of one number that a formula may call, such as `sin`.
type Mathematical = fn(f64) -> f64;

/// Functions that a formula may call, those whose name starts like another one first.
const FUNCTIONS: [(&str, Mathematical); 11] = [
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

/// Letters that are taken as parameters when a formula uses them.
const PARAMETER_LETTERS: &str = "abckmnt";

/// A formula ready to be computed.
pub enum Expression {
    Number(f64),
    Variable,
    Parameter(usize),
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
    /// The formula written in `text`, or none if it cannot be read. `parameters` are the
    /// letters known to stand for one, and those the formula adds are appended to them.
    pub fn parse(text: &str, parameters: &mut Vec<String>) -> Option<Self> {
        Self::read(text, parameters, false)
    }

    /// The formula written in `text` over the values called `names`, or none if it cannot be
    /// read or uses any other name. A parameter is the position of its name.
    pub fn parse_named(text: &str, names: &[String]) -> Option<Self> {
        Self::read(text, &mut names.to_vec(), true)
    }

    /// Reads a whole formula. With `whole_names` a name is a word among the parameters,
    /// else `x` and the parameters are single letters.
    fn read(text: &str, parameters: &mut Vec<String>, whole_names: bool) -> Option<Self> {
        let text: String = text
            .replace('²', "^2")
            .replace('³', "^3")
            .replace("**", "^")
            .replace(['·', '×'], "*")
            .replace('−', "-")
            .replace('π', "pi")
            .to_lowercase();
        let mut reader: Reader<'_> = Reader {
            parameters,
            characters: text.chars().filter(|next: &char| *next != ' ').collect(),
            position: 0,
            depth: 0,
            whole_names,
        };
        let expression: Self = reader.sum()?;
        (reader.position == reader.characters.len()).then_some(expression)
    }

    /// Value of the formula at `x` with these values of its parameters, which is not
    /// finite where it has none.
    pub fn at(&self, x: f64, parameters: &[f64]) -> f64 {
        match self {
            Self::Number(number) => *number,
            Self::Variable => x,
            Self::Parameter(index) => parameters.get(*index).copied().unwrap_or(f64::NAN),
            Self::Negative(inner) => -inner.at(x, parameters),
            Self::Function(function, inner) => function(inner.at(x, parameters)),
            Self::Operation(operator, left, right) => {
                let (left, right): (f64, f64) = (left.at(x, parameters), right.at(x, parameters));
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
struct Reader<'a> {
    parameters: &'a mut Vec<String>,
    characters: Vec<char>,
    position: usize,
    depth: usize,
    whole_names: bool,
}

impl Reader<'_> {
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

    /// A number, `x`, a parameter, a constant, a function or a formula in parentheses.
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

    /// The variable, a constant, a function with its argument or a parameter.
    fn named(&mut self) -> Option<Expression> {
        if self.whole_names {
            return self.whole_name();
        }
        if self.word("x") {
            return Some(Expression::Variable);
        }
        if self.word("pi") {
            return Some(Expression::Number(std::f64::consts::PI));
        }
        for (name, function) in FUNCTIONS {
            if self.word(name) {
                return self.call(function);
            }
        }
        if self.word("e") {
            return Some(Expression::Number(std::f64::consts::E));
        }
        self.parameter()
    }

    /// A whole word that names a value, a function or a constant.
    fn whole_name(&mut self) -> Option<Expression> {
        let start: usize = self.position;
        while self
            .next()
            .is_some_and(|next: char| next.is_alphanumeric() || next == '_')
        {
            self.position += 1;
        }
        let word: String = self.characters[start..self.position].iter().collect();
        if let Some(index) = self
            .parameters
            .iter()
            .position(|name: &String| *name == word)
        {
            return Some(Expression::Parameter(index));
        }
        match word.as_str() {
            "pi" => Some(Expression::Number(std::f64::consts::PI)),
            "e" => Some(Expression::Number(std::f64::consts::E)),
            _ => {
                let (_, function): (&str, Mathematical) = FUNCTIONS
                    .into_iter()
                    .find(|(name, _): &(&str, Mathematical)| *name == word)?;
                self.call(function)
            }
        }
    }

    /// The function applied to the value that comes next.
    fn call(&mut self, function: Mathematical) -> Option<Expression> {
        let argument: Expression = self.value()?;
        Some(Expression::Function(function, Box::new(argument)))
    }

    /// The parameter that comes next, which is added to the known ones if it is new.
    fn parameter(&mut self) -> Option<Expression> {
        let letter: char = self.next()?;
        let known: Option<usize> = self
            .parameters
            .iter()
            .position(|name: &String| name.chars().eq([letter]));
        let index: usize = match known {
            Some(index) => index,
            None if PARAMETER_LETTERS.contains(letter) => {
                self.parameters.push(letter.to_string());
                self.parameters.len() - 1
            }
            None => return None,
        };
        self.position += 1;
        Some(Expression::Parameter(index))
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
