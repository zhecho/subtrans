#!/bin/bash
set -e
cd "$(dirname "$0")"
if [ ! -d ".venv" ]; then
    echo "First run: creating virtual environment and installing dependencies..."
    python3 -m venv .venv
    source .venv/bin/activate
    pip install -q -r requirements.txt
else
    source .venv/bin/activate
fi
echo "Starting Netflix ASR+MT server on http://127.0.0.1:8765"
echo "Models will download on first use (~1.7GB, cached after)"
python3 server.py
