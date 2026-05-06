import numpy as np
import mlx_whisper

MODEL = "mlx-community/whisper-large-v3-turbo"


class ASREngine:
    def __init__(self):
        self.model_name = "large-v3-turbo"
        self.ready = False
        self._warm_up()

    def _warm_up(self):
        silence = np.zeros(1600, dtype=np.float32)
        mlx_whisper.transcribe(silence, path_or_hf_repo=MODEL)
        self.ready = True

    def transcribe(self, audio: np.ndarray) -> dict:
        """Returns dict with 'text' and 'segments' list of {start, end, text}."""
        result = mlx_whisper.transcribe(
            audio,
            path_or_hf_repo=MODEL,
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
