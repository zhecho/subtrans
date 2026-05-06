import asyncio
import json
import logging
import os

import numpy as np
import uvicorn
from fastapi import FastAPI, WebSocket
from fastapi.middleware.cors import CORSMiddleware

from asr import ASREngine
from translator import Translator

logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
log = logging.getLogger(__name__)

app = FastAPI()
app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_methods=["*"],
    allow_headers=["*"],
)

asr_engine = ASREngine()
translator = Translator()


@app.get("/health")
def health():
    return {
        "whisper": asr_engine.ready,
        "nllb": True,
        "whisper_model": asr_engine.model_name,
        "nllb_model": "nllb-200-distilled-1.3B",
    }


@app.websocket("/ws")
async def websocket_endpoint(websocket: WebSocket):
    await websocket.accept()
    log.info("WebSocket client connected")
    try:
        async for raw in websocket.iter_text():
            msg = json.loads(raw)
            asyncio.create_task(_handle(websocket, msg))
    except Exception as e:
        log.info(f"WebSocket disconnected: {e}")


async def _handle(ws: WebSocket, msg: dict):
    msg_id = msg.get("id", "")
    msg_type = msg.get("type", "")

    loop = asyncio.get_running_loop()

    if msg_type == "translate":
        translated = await loop.run_in_executor(
            None, translator.translate, msg["text"], msg["target_lang"]
        )
        await ws.send_text(json.dumps({
            "id": msg_id,
            "type": "translate_result",
            "translated": translated,
        }))

    elif msg_type == "asr":
        audio = np.frombuffer(bytes.fromhex(msg["audio"]), dtype=np.float32)
        result = await loop.run_in_executor(
            None, asr_engine.transcribe, audio
        )
        translated_segments = []
        for seg in result["segments"]:
            t = await loop.run_in_executor(
                None, translator.translate, seg["text"], msg["target_lang"]
            )
            translated_segments.append({**seg, "translated": t})
        await ws.send_text(json.dumps({
            "id": msg_id,
            "type": "asr_result",
            "segments": translated_segments,
        }))


if __name__ == "__main__":
    port = int(os.environ.get("PORT", 8765))
    uvicorn.run(app, host="127.0.0.1", port=port, log_level="info")
