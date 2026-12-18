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
```

If several devices are paired, pass `--device-id` to `import-dot`.

## Start Echo AI on the Mac

Stop any previous Echo AI launcher. With the Dot and Mac on the same Wi-Fi, run this from the Echo AI checkout.

```sh
./launch
```

Open the printed dashboard URL on the Mac or another device on the same Wi-Fi. It uses the Mac’s Wi-Fi IP and port `8768` by default. Use `./launch --dashboard-port 9000` to change the dashboard port. Anyone who can reach this dashboard can view activity, including voice transcripts and ChatGPT reply excerpts, and change device settings. Use it on a trusted network.

The Dot probes Wi-Fi port `8767` for discovery and opens its device links over TLS on port `8770`. Use `--interface` to select a different Wi-Fi interface or `--device-port` to match its existing TLS port.

Say **“Hey Jarvis”** or press the action button, then speak. Mock mode returns a test tone. Overview shows fleet and voice service status. Open a device to see its network and resources, adjust volume and ring colors, or review voice activity. Diagnostics groups logs by date and pages through older records. Press the action button during a turn to cancel it.

For OpenAI Realtime, run `./launch --realtime` and enter your API project key at the hidden prompt. Ask **“What’s the weather like tomorrow in Moscow?”** to exercise the Open-Meteo forecast tool. [Open-Meteo forecast API](https://open-meteo.com/en/docs)

For a password-protected dashboard on the Mac, run `cargo run --locked --release -p echo-ai-controller -- set-admin-password`, then start with `python3 -B deployment/macos/run.py --mock`. Open [Echo AI](http://127.0.0.1:8768/echo) and sign in as `admin`.

## Use a ChatGPT subscription on macOS

Install `uv` and the Xcode command-line tools on macOS 26 or newer. Echo uses Apple's on-device dictation with the same transcription engine as Comarchy. For older systems or automatic language detection, install `whisper-cli` (`brew install whisper-cpp`) and download the optional Whisper model below.

```sh
echo_config="$HOME/.config/echo-ai"
mkdir -p -m 700 "$echo_config"
uv venv "$echo_config/chatgpt-venv"
uv pip install --python "$echo_config/chatgpt-venv/bin/python" \
  -r deployment/macos/chatgpt/requirements.txt
"$echo_config/chatgpt-venv/bin/python" -B deployment/macos/chatgpt/account.py
./launch --chatgpt
```

Approve Echo AI in the browser, launch it, and say **“Hey Jarvis”** followed by your question. The Mac transcribes the recording locally and sends the resulting text to ChatGPT. The Dot reads the reply. If ChatGPT reaches its sharing limit, the Dot reads a local notice. OpenAI Realtime uses a separate API project key.

- Say **“Remember that …”** to save a fact and **“Forget that …”** with the same wording to remove it. Echo also sends up to six recent successful turns from the past hour with follow-up questions. Echo's local memory is scoped to the signed-in account. ChatGPT plan sharing leaves your ChatGPT chats and saved memories in ChatGPT. [Sign in with ChatGPT](https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites)
- Put preferences, active projects, and other context you want Echo to use in `~/.config/echo-ai/voice-projects.md`. You can copy over details you want to keep from ChatGPT's memory settings. You can also point `ECHO_AI_PROJECT_CONTEXT` at an existing file. Echo includes up to 6,000 bytes of the file as context on each model request.
- Echo uses ChatGPT web search for live information. For weather, it can use a place you named or asked it to remember, or an approximate network location from IPinfo. If that estimate disagrees with the Mac's time zone, Echo discards it. Set `ECHO_AI_NETWORK_LOCATION=0` to turn off the network lookup.
- Activity keeps excerpts of what the Mac heard and how ChatGPT replied. Temporary audio is discarded. For the password-protected, loopback-only dashboard, run `python3 -B deployment/macos/run.py --chatgpt`.

For the optional local Kokoro English voice, install the package and place `kokoro-v1.0.int8.onnx` and `voices-v1.0.bin` from the release in `~/.config/echo-ai/`. Without the model files, Echo uses macOS speech. Set `ECHO_AI_SPEECH_VOICE` to choose an installed macOS voice. [Kokoro model files](https://github.com/thewh1teagle/kokoro-onnx/releases/tag/model-files-v1.1)

```sh
uv pip install --python "$echo_config/chatgpt-venv/bin/python" 'kokoro-onnx==0.6.0'
```

Set `ECHO_AI_SPEECH_LANGUAGE` to a language such as `en-US` or to `auto` for Whisper language detection.

In the native dashboard, open **Voice settings**, type a ChatGPT model ID available to your account, and click **Save model**. **GPT-6 Luna** is the default. A saved model applies to the next reply and persists across restarts. Until you save a model, `ECHO_AI_CHATGPT_MODEL` can override the default at launch.

```sh
uvx --from huggingface-hub hf download ggerganov/whisper.cpp ggml-tiny.bin --local-dir "$echo_config"
```

## Use Work Mode

Install Codex CLI and sign in with ChatGPT. Start Echo with the root of one local Git checkout.

```sh
codex login status
./launch --chatgpt --work-repo "$PWD"
```

Say **“Work mode, explain how this project handles voice timeouts.”** Echo reads the job number immediately. Say **“Work status”** for the latest job or **“Work status 2”** for a specific job. Ordinary questions still get a short spoken reply through ChatGPT plan sharing.

The worker runs read-only Codex investigations on the Mac where Echo is launched. The paired Dot can submit work, so enable it where you control who can speak to the device. Jobs run one at a time and time out after five minutes. Queued jobs and recent results are stored per checkout. If Echo stops during a job, submit that job again after restarting.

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

Add `--chatgpt` in place of `--mock` to restore ChatGPT mode. Open `/echo` for the Echo AI dashboard. The bridge adds fleet and per-device settings, Wi-Fi management, software updates, and an on-demand device console using EchoMuse’s existing APIs. The original EchoMuse management tools remain available at `/dashboard`. The bridge targets commit `ff7a65a07d6e71ba6173b47c6890fe009efef1ee`. Keep this checkout and its original data until the native controller passes the physical Dot checks.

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

Binary frames carry up to 8 KiB of mono signed 16-bit little-endian PCM. Clients may send `finish_input` when local capture ends, or `cancel` to terminate the turn. The Core emits `thinking` at end of speech and `speaking` before the first reply audio, followed by `finished` with an outcome or `error` with a code. Clients can send `Echo-Reply-Text: 1` on upgrade to receive a bounded `reply` event when the provider returns text. A usage-limit error can follow local recovery audio. Each connection carries one turn. An input or output limit, timeout, cancellation, or disconnect ends the turn. A later activation starts a fresh connection.

Clients can send `Echo-Transcript-Text: 1` on upgrade to receive a bounded `transcript` event when the provider returns recognized speech. The native controller and Realtime provider keep turn audio in memory. Active-turn audio goes to OpenAI when using its provider.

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
