"""Koi voice server: speaks the sentences received over a local socket with Fun-CosyVoice3,
or with Kokoro when KOI_VOICE_ENGINE says so.

Every line sent to the server is a JSON object. {"type": "speak", "text": "..."} queues a
sentence, optionally with the "voice" file that says it and the "level" that scales its
samples, {"type": "context", "text": "..."} tells what the user said, so that nothing is
laughed at when it is serious, and {"type": "stop"} silences the current reply and starts a new one.

The server writes back {"type": "voice", "playing": true} when the voice starts to sound and
the same with false once it has been quiet for a moment. It also writes {"type": "sentence"}
every time it finishes a sentence of the current reply.
"""
import ctypes
import gc
import hashlib
import json
import logging
import os
import queue
import re
import shutil
import socket
import sys
import threading
from functools import partial
from pathlib import Path
from typing import Iterator

os.environ.setdefault("MIOPEN_FIND_MODE", "FAST")

import numpy as np
import sounddevice as sd

USES_KOKORO: bool = os.environ.get("KOI_VOICE_ENGINE") == "kokoro"

VOICE_DIRECTORY: Path = Path(__file__).resolve().parent
sys.path.insert(0, str(VOICE_DIRECTORY))
sys.path.insert(0, str(VOICE_DIRECTORY / "third_party" / "Matcha-TTS"))

if USES_KOKORO:
    from kokoro_engine import SAMPLE_RATE, KokoroEngine
else:
    import torch
    from cosyvoice.cli.cosyvoice import AutoModel
    from cosyvoice.utils.frontend_utils import contains_chinese, split_paragraph

from naturalness import Naturalizer, voice_actions
from prosody import ProsodyTracker, is_serious
from speech_text import SpeechNumbers, prepare_speech

HOST: str = "127.0.0.1"
PORT: int = 18766
MODEL_PATH: Path = Path(os.environ.get(
    "KOI_VOICE_MODEL", str(VOICE_DIRECTORY / "models" / "Fun-CosyVoice3-0.5B")))
VOICES_DIRECTORY: Path = VOICE_DIRECTORY / "voices"
DEFAULT_VOICE: str = os.environ.get("KOI_VOICE", "voice-01.wav")
REFERENCE_LANGUAGE: str = "spanish"
END_OF_PROMPT: str = "<|endofprompt|>"
INSTRUCTION: str = "You are a helpful assistant. Please speak in {language}." + END_OF_PROMPT
SPEAKER_CACHE: Path = Path.home() / ".koi" / "voice_cache"
SPEAKER: str = "koi"
KANA: re.Pattern[str] = re.compile(r"[\u3040-\u30ff]")
PLAYBACK_FRAME_SECONDS: float = 0.04
IDLE_SECONDS: float = 30.0
QUIET_SECONDS: float = 0.5
FIRST_CHUNK_TOKENS: int = 15
FLOW_STEPS: int = 6
SERIOUS_REPLIES: int = 2
WARMUP_SENTENCES: tuple[str, ...] = (
    "Sure, I can do that.",
    "I found three files in your documents folder, and the newest one changed today.",
)

logger: logging.Logger = logging.getLogger("koi.voice")


def clean_markdown(text: str) -> str:
    """Remove the Markdown formatting that should not be read aloud."""
    text = re.sub(r"`([^`]+)`", r"\1", text)
    text = re.sub(r"!?\[([^]]*)]\([^)]+\)", r"\1", text)
    text = re.sub(r"(?m)^\s*(?:#{1,6}|>|[-+*]|\d+[.)])\s+", "", text)
    text = re.sub(r"[*_~|]+", "", text)
    return re.sub(r"\s+", " ", text).strip()


def play_level(samples: np.ndarray, level: float) -> np.ndarray:
    """Scale the samples of the voice, keeping them inside the range of the output."""
    return np.clip(samples * level, -1.0, 1.0).astype(np.float32)


def release_memory() -> None:
    """Give back the memory that is only needed while speaking.

    The working set of the process leaves RAM and returns page by page when it is used.
    """
    gc.collect()
    if not USES_KOKORO and torch.cuda.is_available():
        torch.cuda.empty_cache()
    kernel: ctypes.WinDLL = ctypes.WinDLL("kernel32")
    kernel.GetCurrentProcess.restype = ctypes.c_void_p
    kernel.SetProcessWorkingSetSize.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t]
    everything: int = ctypes.c_size_t(-1).value
    kernel.SetProcessWorkingSetSize(kernel.GetCurrentProcess(), everything, everything)


class Reply:
    """Speech state that lasts for one reply of the assistant."""

    def __init__(self) -> None:
        self.cancelled: threading.Event = threading.Event()
        self.numbers: SpeechNumbers = SpeechNumbers()
        self.serious: bool = False
        self.prosody: ProsodyTracker = ProsodyTracker()


class Voice:
    """Synthesizes queued sentences in one thread and plays them in another."""

    def __init__(self) -> None:
        self._load_model()
        self.reply: Reply = Reply()
        self.lock: threading.Lock = threading.Lock()
        self.listeners: set[socket.socket] = set()
        self.sentences: queue.Queue[tuple[Reply, str, str]] = queue.Queue()
        self.level: float = 1.0
        self.naturalizer: Naturalizer = Naturalizer()
        self.serious_left: int = 0
        self.audio: queue.Queue[tuple[Reply, np.ndarray | None]] = queue.Queue(maxsize=4)
        threading.Thread(target=self._synthesis_loop, daemon=True).start()
        threading.Thread(target=self._playback_loop, daemon=True).start()

    def _load_model(self) -> None:
        """Load the model and prepare it to speak."""
        self.model: AutoModel = AutoModel(
            model_dir=str(MODEL_PATH), fp16=True, text_frontend=False)
        self.sample_rate: int = self.model.sample_rate
        self.instructed_languages: dict[str, str] = {}
        self._tune()
        self._load_speaker(DEFAULT_VOICE)
        self._warm_up()

    def speak(self, text: str, voice: str, level: float) -> None:
        """Queue one sentence of the current reply."""
        with self.lock:
            self.level = max(0.0, level)
            self.sentences.put((self.reply, text, voice))

    def hear(self, text: str) -> None:
        """Keep the current reply and the next one serious if the user said something that is."""
        with self.lock:
            self.serious_left = (
                SERIOUS_REPLIES if is_serious(text) else max(0, self.serious_left - 1))
            self.reply.serious = self.serious_left > 0

    def stop(self) -> None:
        """Silence the current reply and start a new one."""
        with self.lock:
            self.reply.cancelled.set()
            self.reply = Reply()

    def _report(self, message: dict) -> None:
        """Send a message about the voice to every client."""
        line: bytes = (json.dumps(message) + "\n").encode("utf-8")
        for listener in list(self.listeners):
            try:
                listener.sendall(line)
            except OSError:
                self.listeners.discard(listener)

    def _tune(self) -> None:
        """Trade a little flow precision and a shorter first chunk for faster speech."""
        self.model.model.token_hop_len = FIRST_CHUNK_TOKENS
        self.model.model.token_max_hop_len = 4 * FIRST_CHUNK_TOKENS
        decoder: torch.nn.Module = self.model.model.flow.decoder
        forward: partial = partial(decoder.forward)

        def fewer_steps(*args: object, **options: object) -> object:
            options["n_timesteps"] = FLOW_STEPS
            return forward(*args, **options)

        decoder.forward = fewer_steps

    def _warm_up(self) -> None:
        """Synthesize unheard sentences so that the first reply does not pay the cold start."""
        SpeechNumbers().observe(WARMUP_SENTENCES[1])
        for sentence in WARMUP_SENTENCES:
            for _ in self.model.inference_zero_shot(
                    sentence, "", "", zero_shot_spk_id=self._speaker_id(DEFAULT_VOICE),
                    stream=True, text_frontend=False):
                pass

    def _speaker_id(self, voice: str) -> str:
        """Name under which the features of a voice are registered."""
        return f"{SPEAKER}-{Path(voice).stem}"

    def _load_speaker(self, voice: str) -> str:
        """Register a reference voice, reusing its cached features, and return its name."""
        name: str = self._speaker_id(voice)
        if name in self.model.frontend.spk2info:
            return name
        reference: Path = VOICES_DIRECTORY / voice
        transcript: str = reference.with_suffix(".txt").read_text(encoding="utf-8-sig").strip()
        prompt: str = INSTRUCTION.format(language=REFERENCE_LANGUAGE) + transcript
        identity: str = repr((reference.name, reference.stat().st_mtime_ns, prompt, str(MODEL_PATH)))
        digest: str = hashlib.sha256(identity.encode("utf-8")).hexdigest()[:24]
        cache: Path = SPEAKER_CACHE / f"{digest}.pt"
        if cache.is_file():
            self.model.frontend.spk2info[name] = torch.load(
                cache, map_location="cpu", weights_only=True)
        else:
            self.model.add_zero_shot_spk(prompt, str(reference), name)
            cache.parent.mkdir(parents=True, exist_ok=True)
            torch.save(self.model.frontend.spk2info[name], cache)
        self.model.frontend.release_reference_sessions()
        gc.collect()
        return name

    def _speaker_for(self, voice: str, language: str | None) -> str:
        """Return the speaker that pronounces `language` with `voice`, preparing it if needed."""
        name: str = self._load_speaker(voice)
        if language is None or language.casefold() == REFERENCE_LANGUAGE:
            return name
        instructed: str = name + "-instruct"
        if language != self.instructed_languages.get(name):
            speaker: dict = dict(self.model.frontend.spk2info[name])
            speaker.pop("llm_prompt_speech_token", None)
            speaker.pop("llm_prompt_speech_token_len", None)
            instruction: str = INSTRUCTION.format(language=language)
            speaker["prompt_text"], speaker["prompt_text_len"] = (
                self.model.frontend._extract_text_token(instruction))
            self.model.frontend.spk2info[instructed] = speaker
            self.instructed_languages[name] = language
        return instructed

    def _synthesis_loop(self) -> None:
        """Turn queued sentences into audio until the server closes."""
        current: Reply | None = None
        while True:
            reply: Reply
            text: str
            voice: str
            reply, text, voice = self.sentences.get()
            if reply.cancelled.is_set():
                continue
            if reply is not current:
                current = reply
                self.naturalizer.start_reply()
            try:
                self._synthesize(reply, text, voice)
            except Exception:
                logger.exception("Could not synthesize a sentence")
            self._queue_audio(reply, None)

    def _synthesize(self, reply: Reply, sentence: str, voice: str) -> None:
        """Queue the audio of one sentence, preceded by a natural pause."""
        text: str = clean_markdown(voice_actions(sentence))
        if not any(character.isalnum() for character in text):
            return
        reply.numbers.observe(text)
        text = reply.numbers.normalize(prepare_speech(text, {}, reply.numbers.code))
        reply.serious = reply.serious or is_serious(text)
        prosody = reply.prosody.analyze(text, False)
        pause: float
        pause, text = self.naturalizer.plan(
            prosody.text, False, reply.numbers.code,
            idle=self.audio.empty(), prosody=prosody, serious=reply.serious)
        if pause > 0:
            silence: np.ndarray = np.zeros(
                int(self.sample_rate * pause * prosody.pause_scale), dtype=np.float32)
            self._queue_audio(reply, silence)
        for samples in self._chunks(reply, text, voice):
            if reply.cancelled.is_set():
                return
            self._queue_audio(reply, samples * prosody.gain)

    def _chunks(self, reply: Reply, text: str, voice: str) -> Iterator[np.ndarray]:
        """Yield the audio of `text` as the model produces it."""
        tokenize = partial(self.model.frontend.tokenizer.encode,
                           allowed_special=self.model.frontend.allowed_special)
        language: str = "zh" if contains_chinese(text) or KANA.search(text) else "en"
        phrases: list[str] = split_paragraph(
            text, tokenize, language,
            token_max_n=80, token_min_n=60, merge_len=20, comma_split=False)
        speaker: str = self._speaker_for(voice, reply.numbers.name)
        for phrase in phrases:
            for chunk in self.model.inference_zero_shot(
                    phrase, "", "", zero_shot_spk_id=speaker,
                    stream=True, speed=1.0, text_frontend=False):
                samples: np.ndarray = chunk["tts_speech"].detach().cpu().numpy()
                yield samples.astype(np.float32).reshape(-1)

    def _queue_audio(self, reply: Reply, samples: np.ndarray | None) -> None:
        """Wait for room in the playback queue, giving up if the reply is stopped."""
        while not reply.cancelled.is_set():
            try:
                self.audio.put((reply, samples), timeout=0.05)
                return
            except queue.Full:
                continue

    def _playback_loop(self) -> None:
        """Play queued audio in short frames so that stopping takes effect at once."""
        frame: int = max(1, int(self.sample_rate * PLAYBACK_FRAME_SECONDS))
        stream: sd.OutputStream = sd.OutputStream(
            samplerate=self.sample_rate, channels=1, dtype="float32", latency="low")
        stream.start()
        released: bool = False
        playing: bool = False
        while True:
            reply: Reply
            samples: np.ndarray | None
            try:
                reply, samples = self.audio.get(
                    timeout=QUIET_SECONDS if playing else IDLE_SECONDS)
            except queue.Empty:
                if playing:
                    playing = False
                    self._report({"type": "voice", "playing": False})
                    continue
                if not released and self.sentences.empty():
                    release_memory()
                    released = True
                continue
            released = False
            if samples is None:
                if not reply.cancelled.is_set():
                    self._report({"type": "sentence"})
                continue
            if not playing and not reply.cancelled.is_set() and samples.any():
                playing = True
                self._report({"type": "voice", "playing": True})
            for start in range(0, len(samples), frame):
                if reply.cancelled.is_set():
                    break
                stream.write(play_level(samples[start:start + frame], self.level))


class KokoroVoice(Voice):
    """The same queues and playback, speaking with Kokoro."""

    def _load_model(self) -> None:
        """Load Kokoro and synthesize an unheard sentence so that the first one is quick."""
        self.engine: KokoroEngine = KokoroEngine(MODEL_PATH)
        self.sample_rate: int = SAMPLE_RATE
        self.engine.speak(WARMUP_SENTENCES[0], "en", DEFAULT_VOICE)

    def _chunks(self, reply: Reply, text: str, voice: str) -> Iterator[np.ndarray]:
        """Yield the audio of `text` in one piece."""
        samples: np.ndarray | None = self.engine.speak(text, reply.numbers.code, voice)
        if samples is not None:
            yield samples


def handle_client(voice: Voice, client: socket.socket) -> None:
    """Obey the commands of one client, dropping it at its first malformed line.

    Whatever the client asked to say is silenced when it leaves.
    """
    spoke: bool = False
    voice.listeners.add(client)
    with client, client.makefile("r", encoding="utf-8") as lines:
        try:
            for line in lines:
                message: dict = json.loads(line)
                if message["type"] == "speak":
                    voice.speak(
                        str(message["text"]),
                        Path(str(message.get("voice", DEFAULT_VOICE))).name,
                        float(message.get("level", 1.0)))
                    spoke = True
                elif message["type"] == "context":
                    voice.hear(str(message["text"]))
                elif message["type"] == "stop":
                    voice.stop()
        except (OSError, ValueError, KeyError, TypeError) as error:
            logger.warning("Client dropped: %s", error)
        finally:
            voice.listeners.discard(client)
            if spoke:
                voice.stop()


def main() -> None:
    """Load the model once and serve clients until interrupted."""
    logging.basicConfig(level=logging.INFO, format="%(asctime)s | %(levelname)s | %(message)s")
    if not USES_KOKORO:
        if shutil.which("ffmpeg") is None:
            raise SystemExit("ffmpeg was not found in PATH")
        torch.backends.cudnn.enabled = False
        torch.backends.cuda.enable_flash_sdp(False)
        torch.backends.cuda.enable_mem_efficient_sdp(False)
    with socket.create_server((HOST, PORT)) as server:
        voice: Voice = KokoroVoice() if USES_KOKORO else Voice()
        device: str = "CPU"
        if not USES_KOKORO and torch.cuda.is_available():
            device = torch.cuda.get_device_name(0)
        logger.info("Voice ready on %s:%d using %s", HOST, PORT, device)
        while True:
            client: socket.socket
            client, _ = server.accept()
            threading.Thread(target=handle_client, args=(voice, client), daemon=True).start()


if __name__ == "__main__":
    main()
