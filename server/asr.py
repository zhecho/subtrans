import numpy as np
import mlx_whisper

from model_store import WHISPER_DIR, WHISPER_REPO, whisper_downloaded

_MODEL = str(WHISPER_DIR) if whisper_downloaded() else WHISPER_REPO


class ASREngine:
    def __init__(self):
        self.model_name = "large-v3-turbo"
        self.ready = False
        self._warm_up()

    def _warm_up(self):
        silence = np.zeros(1600, dtype=np.float32)
        mlx_whisper.transcribe(silence, path_or_hf_repo=_MODEL)
        self.ready = True

    def transcribe(self, audio: np.ndarray) -> dict:
        """Returns dict with 'text' and 'segments' list of {start, end, text}."""
        result = mlx_whisper.transcribe(
            audio,
            path_or_hf_repo=_MODEL,
            word_timestamps=True,
            task="transcribe",
        )
        segments = result.get("segments", [])
        return {
            "text": result.get("text", "").strip(),
            "segments": [
                {"start": s["start"], "end": s["end"], "text": s["text"].strip()}
                for s in segments
            ],
        }
