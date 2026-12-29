//! Recognizes a request that takes working out, so that the large model, which reasons,
//! answers it without depending on the small one handing it over.

/// Parts of a message that ask for a calculation, a proof or the solution of an exercise,
/// written without accents.
const REQUESTS: [&str; 16] = [
    "resuelv",
    "resolver",
    "calcula",
    "demuestra",
    "ejercicio",
    "probabilidad",
    "ecuacion",
    "derivada",
    "integral de",
    "raiz cuadrada",
    "solve",
    "calculate",
    "prove that",
    "probability",
    "equation",
    "square root",
];

/// Parts of a question that asks for a result when the message gives numbers, written
/// without accents.
const QUESTIONS: [&str; 7] = [
    "cuant",
    "cual es",
    "que velocidad",
    "how much",
    "how many",
    "what is",
    "what's",
];

/// Fewest numbers in a question for it to need working out.
const NUMBERS: usize = 2;

/// Whether the message asks Koi to work something out.
pub fn asks_for_calculation(message: &str) -> bool {
    let text: String = message.to_lowercase().chars().map(unaccented).collect();
    let asks: bool = REQUESTS.iter().any(|request: &&str| text.contains(request));
    let questions: bool = QUESTIONS
        .iter()
        .any(|question: &&str| text.contains(question));
    asks || (questions && count_numbers(&text) >= NUMBERS)
}

/// The vowel without its accent, so that a word is found however it is written.
fn unaccented(letter: char) -> char {
    match letter {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' => 'u',
        other => other,
    }
}

/// How many numbers the text writes with digits.
fn count_numbers(text: &str) -> usize {
    text.split(|next: char| !next.is_ascii_digit())
        .filter(|digits: &&str| !digits.is_empty())
        .count()
}
