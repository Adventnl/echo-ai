import os
from pathlib import Path
import re


DEFAULT_MODEL = "gpt-6-luna"
MODEL_ENV = "ECHO_AI_CHATGPT_MODEL"
MODEL_FILE_ENV = "ECHO_AI_CHATGPT_MODEL_FILE"


def selected_model():
    if path := os.environ.get(MODEL_FILE_ENV):
        try:
            with Path(path).open(encoding="utf-8") as model_file:
                model = model_file.read(129)
            if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.:-]{0,127}", model):
                raise ValueError("Invalid saved ChatGPT model")
            return model
        except FileNotFoundError:
            pass
    return os.environ.get(MODEL_ENV) or DEFAULT_MODEL
