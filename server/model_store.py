"""
Manages local model storage in server/models/.
On first run, models download from HuggingFace.
On subsequent runs, local_files_only=True skips all network calls.
"""
from pathlib import Path
import os

MODELS_DIR = Path(__file__).parent / "models"
NLLB_DIR = MODELS_DIR / "nllb"
WHISPER_DIR = MODELS_DIR / "whisper"

NLLB_ID = "facebook/nllb-200-distilled-1.3B"
WHISPER_REPO = "mlx-community/whisper-large-v3-turbo"


def nllb_downloaded() -> bool:
    return (NLLB_DIR / "config.json").exists()


def whisper_downloaded() -> bool:
    # mlx-whisper stores model files directly in the dir
    return (WHISPER_DIR / "config.json").exists() or (WHISPER_DIR / "weights.npz").exists()


def download_nllb():
    from transformers import AutoModelForSeq2SeqLM, AutoTokenizer
    print(f"Downloading NLLB-1.3B → {NLLB_DIR} (~2.5 GB, one-time)...")
    NLLB_DIR.mkdir(parents=True, exist_ok=True)
    tok = AutoTokenizer.from_pretrained(NLLB_ID)
    tok.save_pretrained(str(NLLB_DIR))
    model = AutoModelForSeq2SeqLM.from_pretrained(NLLB_ID)
    model.save_pretrained(str(NLLB_DIR))
    print("NLLB download complete.")


def download_whisper():
    from huggingface_hub import snapshot_download
    print(f"Downloading whisper-large-v3-turbo (mlx) → {WHISPER_DIR} (~800 MB, one-time)...")
    WHISPER_DIR.mkdir(parents=True, exist_ok=True)
    snapshot_download(repo_id=WHISPER_REPO, local_dir=str(WHISPER_DIR))
    print("Whisper download complete.")


def ensure_models():
    """Download any missing models. Called by start.sh before server starts."""
    if not nllb_downloaded():
        download_nllb()
    else:
        print(f"NLLB: using local model at {NLLB_DIR}")

    if not whisper_downloaded():
        download_whisper()
    else:
        print(f"Whisper: using local model at {WHISPER_DIR}")


if __name__ == "__main__":
    ensure_models()
