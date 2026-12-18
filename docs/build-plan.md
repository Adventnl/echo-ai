# Echo AI build plan

## ▶ Resume here

Home Base routes ordinary turns through ChatGPT plan sharing and accepts **Work mode, …** and **Work status [number]** with `./launch --chatgpt --work-repo "$PWD"`. A local worker runs one read-only Codex job at a time and keeps recent results across restarts. Quick replies use Echo's saved facts, recent turns, and the optional `voice-projects.md` context. An isolated Core returned spoken PCM for queueing and reporting a simulated job. Next verify the commands with live Codex and the Dot, and decide which checkout to configure on the server.

In ChatGPT mode, type a model ID under **Voice settings** and save it. GPT-6 Luna is the default. The saved ID is stored in `~/.config/echo-ai/chatgpt-model` and read on the next model request.

Run `./launch` for the native controller and mock voice, or `./launch --chatgpt` for ChatGPT voice. The launcher prints the dashboard URL on the Mac’s Wi-Fi IP at port `8768`. This mode skips dashboard sign-in. The Python launcher without `--lan-dashboard` serves the password-protected dashboard on loopback. The Dot uses Wi-Fi port `8767` for its discovery probe and authenticated TLS on port `8770`. Paired device state lives in `~/.config/echo-ai/controller.sqlite3`.

The dashboard opens to fleet status and a searchable, paginated inventory. Devices open on Status, with volume and ring controls in Settings and date-grouped logs in Diagnostics. The pinned EchoMuse bridge exposes its configuration, Wi-Fi, updates, and console through the same dashboard. ChatGPT voice uses Apple dictation on macOS 26+, with Whisper as a fallback. The Mac has Kokoro English speech installed. Voice turns replay recent conversation and explicitly saved facts, and use web search for live information. Live tests completed a weather search, recalled a saved fact, and returned spoken PCM through Core. The physical Dot reconnected after restart. Verify wake-word capture and audible playback on the Dot. Realtime hardware verification requires an API key.

## Workspace boundaries

| Location | Responsibility |
| --- | --- |
| `apps/dashboard` | Fleet status, device management, and diagnostics |
| `apps/controller` | Dot discovery, TLS transport, device sessions, dashboard API, and local state |
| `apps/core-server` | Process startup and shutdown, configuration, HTTP routes, turn admission, and WebSocket transport |
| `apps/management-cli` | Health and readiness commands, paced voice test, and WAV file I/O |
| `crates/protocol` | Core and Dot wire types and limits |
| `crates/voice` | Provider and endpoint interfaces, turn lifecycle, streaming state, PCM interpolation |
| `providers/local-command`, `providers/mock`, `providers/openai` | Local voice command, mock tone, and OpenAI Realtime implementations |
| `adapters/weather` | Location lookup and daily forecasts from Open-Meteo |
| `integrations/echomuse-controller-bridge` | Rollback adapter for the pinned upstream controller |
| `deployment/macos` | Build and run the Core and native controller |

The server holds a semaphore permit for each upgraded turn. The voice engine owns the turn deadline and audio budgets and awaits each downstream write to apply backpressure. Each Realtime turn owns one socket. Keep provider-specific messages inside the provider. The broader product roadmap lives in [Plan.md](../Plan.md).
