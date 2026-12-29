//! Recognizes a request that takes working out, so that the large model, which reasons,
//! answers it without depending on the small one handing it over.

/// Parts of a message that ask for a calculation or a proof.
const REQUESTS: [&str; 16] = [
    "resuelve",
    "resolver",
    "calcula",
    "demuestra",
    "probabilidad",
    "ecuación",
    "ecuacion",
    "derivada",
    "integral de",
    "raíz cuadrada",
    "solve",
    "calculate",
    "prove that",
    "probability",
    "equation",
    "square root",
];

/// Parts of a question that asks for a result when the message gives numbers.
const QUESTIONS: [&str; 8] = [
    "cuánt",
    "cuant",
    "cuál es",
    "cual es",
    "qué velocidad",
    "how much",
    "how many",
    "what is",
];

/// Fewest numbers in a question for it to need working out.
const NUMBERS: usize = 2;

/// Whether the message asks Koi to work something out.
pub fn asks_for_calculation(message: &str) -> bool {
    let text: String = message.to_lowercase();
    let asks: bool = REQUESTS.iter().any(|request: &&str| text.contains(request));
    let questions: bool = QUESTIONS
        .iter()
        .any(|question: &&str| text.contains(question));
    asks || (questions && count_numbers(&text) >= NUMBERS)
}

/// How many numbers the text writes with digits.
fn count_numbers(text: &str) -> usize {
    text.split(|next: char| !next.is_ascii_digit())
        .filter(|digits: &&str| !digits.is_empty())
        .count()
}
