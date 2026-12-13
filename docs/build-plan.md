# Echo AI build plan

## ▶ Resume here

The Mac launcher defaults to the Rust controller. It serves `/echo` on loopback port `8768`, answers the Dot’s TCP discovery probe on Wi-Fi port `8767`, and accepts authenticated TLS device links on port `8770`. The paired Dot’s settings and credentials are imported into `~/.config/echo-ai/controller.sqlite3`. Set the new local `admin` password before permanent cutover.

The December 13 native smoke test verified the physical Dot’s TLS control and PCM links, telemetry, identify and ring preview requests, reconnect after a controller restart, and a complete **Hey Jarvis** turn with Mock playback. Action-button and mute handling passed in the simulator. The previous ChatGPT launcher is running via `--echomuse`. A separate ChatGPT turn still reported the usage limit. Realtime hardware verification requires an API key.

## Workspace boundaries

| Location | Responsibility |
| --- | --- |
| `apps/dashboard` | Authenticated device console, ring editor, telemetry, and logs |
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
