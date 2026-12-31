"""Speaks with Kokoro, a small model that runs on the processor of any computer."""
import re
from pathlib import Path

import numpy as np
from kokoro_onnx import Kokoro
from misaki import ja, zh

SAMPLE_RATE: int = 24000
VOICES: dict[str, tuple[str, ...]] = {
    "en": ("af_heart", "am_michael", "af_bella", "am_fenrir"),
    "es": ("ef_dora", "em_alex"),
    "fr": ("ff_siwis",),
    "ja": ("jf_alpha", "jm_kumo"),
    "zh": ("zf_xiaoxiao", "zm_yunxi"),
}
ESPEAK_LANGUAGES: dict[str, str] = {"en": "en-us", "es": "es", "fr": "fr-fr"}
KANA: re.Pattern[str] = re.compile(r"[\u3040-\u30ff]")
HAN: re.Pattern[str] = re.compile(r"[\u4e00-\u9fff]")
SOUND_TAGS: re.Pattern[str] = re.compile(r"\[(?:breath|cough|laughter)\]")


def spoken_language(text: str, detected: str | None) -> str:
    """The language to pronounce `text` in, trusting its script over what was detected."""
    if KANA.search(text):
        return "ja"
    if HAN.search(text):
        return "ja" if detected == "ja" else "zh"
    return detected if detected in ESPEAK_LANGUAGES else "en"


class KokoroEngine:
    """Kokoro with the converters that turn Japanese and Chinese into its sounds."""

    def __init__(self, folder: Path) -> None:
        self.model: Kokoro = Kokoro(
            str(folder / "kokoro-v1.0.onnx"), str(folder / "voices-v1.0.bin"))
        self.converters: dict[str, object] = {}

    def speak(self, text: str, detected: str | None, voice: str) -> np.ndarray | None:
        """Return the samples of `text`, or nothing if only sound tags are left of it.

        The number of the chosen voice picks one among those of the language of the text.
        """
        text = SOUND_TAGS.sub("", text).strip()
        if not any(character.isalnum() for character in text):
            return None
        language: str = spoken_language(text, detected)
        number: str = "".join(filter(str.isdigit, Path(voice).stem)) or "1"
        names: tuple[str, ...] = VOICES[language]
        name: str = names[(int(number) - 1) % len(names)]
        samples: np.ndarray
        if language in ESPEAK_LANGUAGES:
            samples, _ = self.model.create(text, voice=name, lang=ESPEAK_LANGUAGES[language])
        else:
            phonemes: str = self._converter(language)(text)[0]
            samples, _ = self.model.create(phonemes, voice=name, is_phonemes=True)
        return samples.astype(np.float32).reshape(-1)

    def _converter(self, language: str) -> object:
        """The converter of Japanese or Chinese, loaded the first time it is needed."""
        if language not in self.converters:
            self.converters[language] = (
                ja.JAG2P(version="cutlet") if language == "ja" else zh.ZHG2P())
        return self.converters[language]
