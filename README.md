# Echo AI

Echo AI runs a Rust controller and voice Core on macOS. The controller connects directly to an already-paired Echo Dot, and the Core streams audio to the selected voice provider.

## Import your paired Echo Dot

Run once from this checkout. The importer copies the Dot’s existing pairing, TLS identity, settings, ring palettes, and recent logs into `~/.config/echo-ai/controller.sqlite3`.

```sh
echomuse="$HOME/Developer/EchoMuse/controller"
cargo run --locked --release -p echo-ai-controller -- import-dot \
  --database "$echomuse/echomuse.db" \
  --tls-directory "$echomuse/tls" \
  --ring-database "$HOME/.config/echo-ai/ring.sqlite3"
cargo run --locked --release -p echo-ai-controller -- set-admin-password
```

If several devices are paired, pass `--device-id` to `import-dot`. Run `set-admin-password` again to reset the local `admin` login and sign out existing sessions.

## Start Echo AI on the Mac

Stop any previous Echo AI launcher. With the Dot and Mac on the same Wi-Fi, run this from the Echo AI checkout.

```sh
python3 -B deployment/macos/run.py --mock
```

Open [Echo AI](http://127.0.0.1:8768/echo) on the Mac and sign in as `admin`. The Dot probes Wi-Fi port `8767` for discovery and opens its device links over TLS on port `8770`. Use `--interface` to select a different Wi-Fi interface or `--device-port` to match its existing TLS port.

Say **“Hey Jarvis”** or press the action button, then speak. Mock mode returns a test tone. The dashboard shows connection status, device telemetry, and logs. It also lets you identify the Dot, set volume, and preview or save ring colors by voice phase. Press the action button during a turn to cancel it.

For OpenAI Realtime, launch without `--mock` and enter your API project key at the hidden prompt. Ask **“What’s the weather like tomorrow in Moscow?”** to exercise the Open-Meteo forecast tool. [Open-Meteo forecast API](https://open-meteo.com/en/docs)

## Use a ChatGPT subscription on macOS

Install `whisper-cli` (`brew install whisper-cpp`) and `uv`, then set up local speech and authorize Echo AI.

```sh
echo_config="$HOME/.config/echo-ai"
mkdir -p -m 700 "$echo_config"
uv venv "$echo_config/chatgpt-venv"
uv pip install --python "$echo_config/chatgpt-venv/bin/python" \
  -r deployment/macos/chatgpt/requirements.txt
uvx --from huggingface-hub hf download ggerganov/whisper.cpp ggml-tiny.bin --local-dir "$echo_config"
"$echo_config/chatgpt-venv/bin/python" -B deployment/macos/chatgpt/account.py
python3 -B deployment/macos/run.py --chatgpt
```

Approve Echo AI in the browser and wait for the terminal to confirm sign-in before launching. Stop a previous launcher before switching voice modes. For day-to-day ChatGPT use, rerun `python3 -B deployment/macos/run.py --chatgpt` and open the same dashboard. If the activity log reports a usage limit, the request reached ChatGPT and needs to wait for the sharing allowance to reset. Test the Dot with `--mock` or use Realtime with a separate API project key. The Mac transcribes speech locally with Whisper and reads the text reply using its system voice. Temporary audio is removed when the turn ends. This mode uses one turn at a time and defaults to English recognition. Set `ECHO_AI_SPEECH_LANGUAGE` to a Whisper language code or `auto` to change recognition. Set `ECHO_AI_CHATGPT_MODEL` to select a model available to your account. [Sign in with ChatGPT](https://developers.openai.com/siwc/token-sharing-open-source) · [Whisper model](https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-tiny.bin)

## Run a local voice test

Install Rust through `rustup`, then run from this repository. The included toolchain file selects Rust 1.96.

```sh
mkdir -p ~/.config/echo-ai
(umask 077; set -C; openssl rand -hex 32 > ~/.config/echo-ai/voice-token)
export ECHO_AI_VOICE_TOKEN="$(cat ~/.config/echo-ai/voice-token)"
cargo run --locked -p echo-ai-core -- --config config/development.example.toml
```

Generate the token once and reuse it across terminals. In a second terminal, run a simulated voice turn. The mock responds with a half-second tone.

```sh
export ECHO_AI_VOICE_TOKEN="$(cat ~/.config/echo-ai/voice-token)"
cargo run --locked -p assistantctl -- health
cargo run --locked -p assistantctl -- ready
cargo run --locked -p assistantctl -- voice test
```

Use `--json` for machine-readable output. `--output reply.wav` saves the reply to a new file. The voice command also accepts `--input question.wav` with mono 16-bit PCM at 16 or 24 kHz.

## Roll back to the pinned controller

The fallback launcher uses the original pairing database and the Python bridge. Stop the native launcher before running it.

```sh
python3 -B deployment/macos/run.py --echomuse "$HOME/Developer/EchoMuse" --mock
```

Add `--chatgpt` in place of `--mock` to restore ChatGPT mode. The bridge targets commit `ff7a65a07d6e71ba6173b47c6890fe009efef1ee`. Keep this checkout and its original data until the native controller passes the physical Dot checks.

## Enable OpenAI Realtime

Use an OpenAI API project key with Realtime access. Set the key only in the Core terminal. The example uses `gpt-realtime-2.1` and the `marin` voice. [API quickstart](https://developers.openai.com/api/docs/quickstart) · [Realtime WebSocket guide](https://developers.openai.com/api/docs/guides/voice-websockets?voice-api=realtime)

Stop the mock Core and run the following in macOS zsh. The controller can stay running and uses the restarted Core on the next turn.

```zsh
read -rs 'OPENAI_API_KEY?OpenAI API key: '
export OPENAI_API_KEY
export ECHO_AI_VOICE_TOKEN="$(cat ~/.config/echo-ai/voice-token)"
cargo run --locked -p echo-ai-core -- --config config/openai.example.toml
unset OPENAI_API_KEY
```

Press the Echo's action button or speak the configured wake word, then ask a short question. To test the provider independently of the Echo, give `assistantctl voice test` a WAV containing a spoken question and save the reply with `--output`.

`/health` reports process liveness. `/ready` reports whether the Core has a free turn slot. An OpenAI connection opens only when a turn starts. If the Echo shows a voice error, check the Core logs and retry after confirming Realtime access and connectivity.

## Voice protocol

`GET /v1/connect/voice` upgrades to a loopback WebSocket using `Authorization: Bearer <voice-token>`. The client sends a JSON `start` with `input` and `output` formats. Core replies with `ready`, a turn ID, and the accepted formats. The controller requests `pcm16_mono_16000` input and `pcm16_mono_48000` output. The provider uses `pcm16_mono_24000` in each direction.

Binary frames carry up to 8 KiB of mono signed 16-bit little-endian PCM. Clients may send `finish_input` when local capture ends, or `cancel` to terminate the turn. The Core emits `thinking` at end of speech and `speaking` before the first reply audio, followed by `finished` with an outcome or `error` with a code. Each connection carries one turn. An input or output limit, timeout, cancellation, or disconnect ends the turn. A later activation starts a fresh connection.

The native controller and Realtime provider keep turn audio in memory. Active-turn audio goes to OpenAI when using its provider.

## Checks

The simulated Dot test generates a temporary certificate with the system `openssl`. The Python checks cover the rollback bridge and the ChatGPT speech helper.

```sh
cargo fmt --all --check
cargo check --locked --workspace --all-targets
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --workspace --release
python3 scripts/check_architecture.py
"$HOME/Developer/EchoMuse/controller/.venv/bin/python" -B -m unittest discover -s integrations/echomuse-controller-bridge
"$HOME/.config/echo-ai/chatgpt-venv/bin/python" -B -m unittest discover -s deployment/macos/chatgpt
```
