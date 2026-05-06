import torch
from transformers import AutoModelForSeq2SeqLM, AutoTokenizer

MODEL_ID = "facebook/nllb-200-distilled-1.3B"
_DEVICE = "mps" if torch.backends.mps.is_available() else "cpu"


class Translator:
    def __init__(self):
        self.tokenizer = AutoTokenizer.from_pretrained(MODEL_ID)
        self.model = (
            AutoModelForSeq2SeqLM.from_pretrained(MODEL_ID, torch_dtype=torch.float16)
            .to(_DEVICE)
            .eval()
        )

    def translate(self, text: str, target_lang: str) -> str:
        """Translate text to target_lang (NLLB language code e.g. 'bul_Cyrl')."""
        inputs = self.tokenizer(
            text, return_tensors="pt", padding=True, truncation=True, max_length=512
        ).to(_DEVICE)
        with torch.no_grad():
            tokens = self.model.generate(
                **inputs,
                forced_bos_token_id=self.tokenizer.convert_tokens_to_ids(target_lang),
                max_new_tokens=300,
                do_sample=False,
            )
        return self.tokenizer.batch_decode(tokens, skip_special_tokens=True)[0]
