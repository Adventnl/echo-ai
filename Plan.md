Personal AI Operating Layer — Master Engineering & Build Plan
Project objective: Build a privately owned, extensible, always-available AI ecosystem that connects my computers, servers, smart-home devices, applications, coding environments and personal information through a single intelligent assistant.

The rooted Amazon Echo Dot will be our first physical interface, not the actual system itself.

The final product should combine the capabilities of ChatGPT, Alexa, a personal systems administrator, a software development agent, a smart-home controller and a cross-device operating layer into one unified system that we own and control.

The entire project should be engineered as permanent infrastructure, not a temporary integration or an experimental ChatGPT speaker.

Part I — Project foundations
1. Current hardware and software status
Based on our previous EchoMuse and Echo Dot setup sessions, this is where we are starting.
Component	Current status
Amazon Echo Dot	Ready  2nd generation
Device codename	biscuit_puffin
Processor architecture	ARMv7, 32-bit
Original operating system	Fire OS / Android
Bootloader exploitation	Completed using Amonet
Root access	Verified
MacBook ADB connection	Verified
emOS provisioning	Reported complete
EchoMuse firmware	v2.20.0-ea.4
Boot partition A	emOS flashed and verified in previous setup
Boot partition B	Original boot image retained
Wi-Fi connection	Previously established
Local IP address	192.168.3.34 — may change
Device registration	Previously reported online
EchoMuse repository	~/Developer/EchoMuse
Custom AI backend	Not started
OpenAI integration	Not started
End-to-end voice testing	Not yet verified
Cross-device ecosystem	Not started

We previously confirmed that the Echo was accessible from your MacBook with root-level ADB access. The more recent setup also reported successful emOS provisioning and network registration. An earlier controller installation encountered an SSL error while downloading a wake-word model, so our first engineering checkpoint must verify the current controller and audio pipeline rather than assume everything is functional.

We do not need to root the Echo again. We should not reflash it unnecessarily.
2. What EchoMuse already provides
I reviewed the upstream EchoMuse repository, including its device-controller protocol, emOS documentation, voice pipeline and firmware releases.

EchoMuse already solves several difficult hardware-engineering problems:
- A custom Linux userspace through emOS.
- Microphone array access and audio processing.
- Speaker playback and volume control.
- Acoustic echo cancellation and noise suppression.
- LED ring control and physical button handling.
- Local wake-word detection.
- Voice activity detection.
- Network communication and device provisioning.
- Device configuration and firmware updates.
- Multi-device management.
- Recovery and rollback functionality.
Its device firmware and controller communicate using separate WebSocket connections for control and data, with an additional on-demand shell connection. Recent versions support private listening sessions where microphone audio is transmitted after activation rather than continuously. 

GitHub+2

There is one important architectural finding: the upstream EchoMuse controller is specifically designed around Home Assistant's Assist pipeline and the ESPHome Voice Assistant API. The previous generic voice-backend WebSocket integration was removed. Consequently, connecting our own AI backend will require an adapter or a targeted controller modification, rather than simply entering an OpenAI API key. 

GitHub+1

That is entirely compatible with what we want to build.
Our ownership strategy
Reuse existing engineering

emOS, hardware drivers, microphone processing, speakers, LEDs and wake-word infrastructure.


Build and own

AI intelligence, memory, tools, permissions, task orchestration, device agents, APIs and management software.



Replace upstream components only when they become a measurable limitation.
This prevents us from spending months rewriting audio drivers before we can even have a conversation with the assistant.

Part II — Product vision
3. What we are ultimately building
The system must operate independently of any particular interface, AI provider, computer or smart-home platform.
All endpoints communicate with one central intelligence and authorization layer.
For example, you should be able to start a conversation with the Echo in your bedroom, continue it on your MacBook, assign a coding task to your Ubuntu server, check its progress from your phone, and receive the completed result through another Echo in your living room.

There should be no separate assistant brains.
4. Non-negotiable engineering principles
Principle	Requirement
Ownership	We own the core software and its data.
Local-first	Use local infrastructure whenever practical.
Provider independence	OpenAI is a provider, not the entire architecture.
Interface independence	Voice, CLI, desktop and mobile use the same core.
Security	Deny access by default.
Privacy	No unnecessary recording or transmission of conversations.
Modularity	Every major subsystem has an explicit interface.
Asynchronous execution	Long-running tasks never block ordinary conversations.
Extensibility	New devices and tools can be added without rewriting the core.
Reliability	Recover automatically from crashes and network disconnections.
Performance	Native, resource-efficient services rather than unnecessary software layers.
Observability	Every meaningful operation can be inspected and diagnosed.
Testability	Every feature has objective acceptance criteria.
Maintainability	Strict separation of routes, services, domain logic and infrastructure.


Part III — System architecture
5. Architectural decisions
We should use a modular monolith with distributed device agents.

We do not need Kubernetes, dozens of microservices, Redis clusters or complicated enterprise infrastructure. Initially, the entire AI Core can run as one efficient Rust application, with independently testable internal modules.
Decision	Implementation
Architecture	Modular monolith
Backend language	Rust
Runtime	Tokio
HTTP framework	Axum
Serialization	Serde
Database	SQLite with WAL
Database access	SQLx
Communication	HTTPS and secure WebSockets
Audio processing	Native PCM and resampling
Background tasks	Persistent job queue
Configuration	TOML
Logging	Tracing
API documentation	OpenAPI
Deployment	Native executable and systemd
Remote access	WireGuard-compatible private network
External tools	MCP and native adapters
Testing	Unit, integration, contract and hardware tests

We can move individual subsystems into separate services later if actual performance measurements justify it.
6. Complete repository structure
Create a new repository independent of EchoMuse. For now, use personal-ai as a working repository name rather than deciding on permanent branding.
personal-ai/
├── Cargo.toml
├── Cargo.lock
├── README.md
├── AGENTS.md
├── ROADMAP.md
├── SECURITY.md
├── rust-toolchain.toml
│
├── apps/
│   ├── core-server/
│   ├── device-agent/
│   ├── management-cli/
│   ├── desktop/
│   ├── mobile/
│   └── web/
│
├── crates/
│   ├── domain/
│   ├── protocol/
│   ├── configuration/
│   ├── intelligence/
│   ├── conversation/
│   ├── voice/
│   ├── audio/
│   ├── memory/
│   ├── permissions/
│   ├── authentication/
│   ├── tool-engine/
│   ├── task-engine/
│   ├── scheduler/
│   ├── device-registry/
│   ├── file-transfer/
│   ├── notifications/
│   ├── events/
│   ├── persistence/
│   └── observability/
│
├── providers/
│   ├── openai/
│   ├── anthropic/
│   ├── local-models/
│   └── mock/
│
├── adapters/
│   ├── echomuse/
│   ├── codex/
│   ├── mcp/
│   ├── home-assistant/
│   ├── mqtt/
│   ├── weather/
│   ├── web-search/
│   ├── calendar/
│   └── media/
│
├── platform/
│   ├── macos/
│   ├── windows/
│   └── linux/
│
├── integrations/
│   └── echomuse-controller-bridge/
│
├── firmware/
│   ├── documentation/
│   └── patches/
│
├── config/
│   ├── development.example.toml
│   ├── production.example.toml
│   └── policies.example.toml
│
├── migrations/
├── scripts/
├── deployment/
│   ├── systemd/
│   ├── macos/
│   └── windows/
│
├── tests/
│   ├── integration/
│   ├── contracts/
│   ├── hardware/
│   ├── security/
│   ├── performance/
│   └── fixtures/
│
└── docs/
    ├── architecture/
    ├── protocols/
    ├── decisions/
    ├── threat-model/
    ├── troubleshooting/
    └── deployment/


This represents the intended mature repository. Do not generate all these directories as empty placeholders on day one. Each crate or application should be introduced when its implementation becomes necessary.
7. Mandatory code-quality rules
Given how large this system could become, we need to prevent architectural deterioration from the beginning.
Area	Rule
Functions	Small, focused and clearly named
Rust files	Prefer 100–300 lines where natural
Large files	Review files exceeding 500 lines
Domain logic	Never embedded inside HTTP routes
Platform operations	Never mixed directly into AI reasoning
Data models	Strongly typed DTOs and domain types
Errors	Typed, meaningful error handling
Async operations	No blocking calls on Tokio worker threads
Dependencies	Justified and audited
Secrets	Never committed to Git
Testing	Required for critical behavior
Duplication	Extract genuine shared logic
Module boundaries	Explicit, with no circular dependencies
Unsafe Rust	Restricted to justified platform-specific requirements
Refactoring	Preserve behavior and pass regression tests

Do not arbitrarily split a coherent 350-line module into ten meaningless files merely to satisfy a line limit. The objective is maintainability and clarity, not achieving a particular number.

Use your preferred three-pass engineering workflow:
1. Implement the required behavior correctly.
2. Review and improve architecture, security and maintainability.
3. Verify behavior, performance, error handling and regression tests.
Every milestone must pass formatting, linting, compilation and applicable tests.

Part IV — Echo Dot hardware integration
8. How EchoMuse should connect to our system
There are three possible approaches.

Approach A — Existing controller + custom adapter

Retain the existing Python controller and implement a small integration that forwards conversation audio and events to our Rust Core.

Lowest initial risk. Preserves upstream hardware functionality.

Recommended for the initial implementation




Approach B — Maintain our own EchoMuse controller fork

Replace its Home Assistant conversation dependency with a first-class backend interface while preserving its device management and audio pipeline.

Appropriate once we have a functional proof of concept.




Approach C — Fully native Rust controller

Implement the EchoMuse device protocol ourselves and gradually replace the Python controller.

Maximum ownership, but substantially more engineering and testing.



EchoMuse is MIT licensed, making an adapted controller or fork practical, subject to preserving its license notices and complying with separately licensed dependencies. 

GitHub

Approach A → B → C, only as necessary. We should never rewrite reliable code solely because it is written in another language.
9. EchoMuse protocol implementation
The current upstream protocol documents the following communication planes. 

GitHub

Connection	Data	Purpose
/control	JSON	Registration, buttons, LEDs and configuration
/data	Binary	Microphone, speaker and media audio
/shell/{device_id}	Binary	On-demand device shell

The controller can be discovered through mDNS.

Our bridge must account for device registration, authentication, microphone sessions, audio framing, playback, wake events, mute state, disconnects and capability negotiation.

The root shell is not part of the ordinary assistant API. It should be restricted to administrative recovery and maintenance.

Importantly, the upstream documentation describes the current main branch. Your installed firmware is an earlier-access version. We need to inspect the corresponding firmware and controller revisions rather than assume every newer protocol feature is supported by your Dot.
10. Echo endpoint capabilities
The Echo adapter should eventually provide the following capabilities to the rest of the system.
Capability	Implementation goal
voice.listen	Begin a listening session
voice.stop	Stop listening
voice.speak	Play AI-generated speech
voice.interrupt	Cancel current speech
audio.play	Play supported audio
audio.stop	Stop playback
audio.set_volume	Adjust volume
audio.get_volume	Query volume
led.set_state	Display assistant status
device.get_status	Query connection and health
device.get_capabilities	Report supported features
device.get_mute_state	Check microphone mute
device.configure	Authorized configuration changes
device.reboot	Administrative restart

None of these capabilities should be directly coupled to OpenAI.

A future custom speaker, another Echo, or a mobile device should be able to implement the same abstract voice-endpoint interface.
11. Audio pipeline
Microphone array
Echo Dot hardware

EchoMuse audio processing
Noise suppression, echo cancellation, wake word

Controller bridge
Authenticated audio stream and session events

Rust voice engine
Buffering, resampling, session management

AI voice provider
Speech understanding, reasoning, tool calls

Streaming audio response
Playback conversion and interruption handling

Echo Dot speaker
Natural spoken response

The OpenAI Realtime API supports streaming audio input and output, conversational state and function calls over WebSockets. Its PCM audio configuration supports 24 kHz mono audio, so we must implement explicit conversion between the Echo's negotiated audio format and the provider's requirements. 

OpenAI API+1

Audio engineering requirements include bounded buffers, streaming resampling, sample-format validation, interruption handling, stale-session rejection, playback cancellation, backpressure, jitter handling, reconnection, accurate end-of-speech detection and avoiding unnecessary transcoding.

We should not save raw microphone recordings by default.
12. Wake words
Initially, use an existing supported wake word to establish the complete pipeline.

Eventually, support:
- Hey ChatGPT
- Hey Assistant
- A custom assistant name
- Multiple configurable wake words
- Physical action-button activation
- Follow-up conversation mode
- Per-room sensitivity settings
- Temporary mute and do-not-disturb
EchoMuse already uses openWakeWord and supports local wake recognition. Its newer versions also implement multi-Echo wake arbitration, helping ensure that only one speaker responds when several hear the same utterance. 

GitHub

A custom wake word should be introduced only after we establish a baseline for false activations and missed activations.
13. Assistant LED behavior
Standby
Idle

Listening
Microphone active

Thinking
Processing

Speaking
Playing response

Muted
Listening disabled

Approval
Action pending

Success
Task completed

Offline
Connection failure

Notification
New message


Proposed LED state design. Actual animations must be mapped to the hardware-supported commands.
LED state must reflect the real assistant state, not just run decorative animations.

For example, microphone activation must always be visually indicated. A muted device must never silently resume listening because of a server-side command.

Part V — AI Core
14. Intelligence engine
The intelligence engine is responsible for understanding requests and deciding how to accomplish them.

It should support several execution paths.
Request type	Processing
Simple conversation	Fast conversational model
Weather or current information	External data tool
General knowledge	Conversational model
Complex reasoning	Higher-capability model
Personal information	Memory retrieval
Device command	Structured tool execution
Long-running operation	Persistent task engine
Software development	Dedicated coding agent
Scheduled request	Scheduler
Sensitive operation	Permission and approval engine

The model must not be responsible for enforcing its own permissions. It can propose an action, but deterministic Rust code decides whether that action is allowed.
15. AI provider abstraction
Do not hardcode the entire system around a specific OpenAI model.
pub trait IntelligenceProvider {
    async fn generate(
        &self,
        request: IntelligenceRequest,
    ) -> Result<IntelligenceResponse, ProviderError>;

    async fn stream(
        &self,
        request: IntelligenceRequest,
    ) -> Result<ResponseStream, ProviderError>;
}


This is an illustrative interface; the actual implementation must account for asynchronous trait dispatch, streaming lifetimes and provider-specific capabilities.

We should have separate abstractions for text generation, realtime voice, transcription, speech synthesis and embeddings.

Potential providers eventually include OpenAI, Anthropic, Gemini and local models running through Ollama or llama.cpp. We could use your RTX 3060 machine for suitable local inference workloads.

Initially, implement only OpenAI and a deterministic mock provider used for automated tests.
16. Dual voice architecture
Support two different voice processing modes without changing the rest of the application.
Realtime mode
Natural conversationsMicrophone audio

Realtime AI

Spoken response
Low latency, natural interruptions and conversational speech.


Pipeline mode
Greater provider flexibilitySpeech-to-text

Text AI

Text-to-speech
Independent models, local processing options and cost control.



Start with realtime mode. Add pipeline mode as an alternative rather than maintaining two incomplete implementations from the beginning.
17. Conversation engine
Every conversation needs its own identity and state.

A conversation should contain:
Conversation ID
User ID
Originating device
Active endpoint
Session state
Message history
Referenced memories
Available capabilities
Active tasks
Pending approvals
Creation timestamp
Last activity timestamp


The conversation engine must support independent conversations, cross-device continuation, temporary sessions, historical sessions, interruption, context truncation and resuming a conversation.

Not every device should automatically expose every conversation. For example, a private conversation on your phone should not unexpectedly be continued through a shared living-room speaker.
18. Assistant state machine
Every transition should be explicit, testable and logged where appropriate.

The task queue has its own lifecycle. A coding job must continue even after the originating conversation returns to idle.
19. Memory engine
The assistant needs more than a database containing chat transcripts.
Memory type	Example
Working memory	Current conversation context
Episodic memory	Previous conversations
Semantic memory	Facts and preferences
Project memory	MuseBase repositories and architecture
Device memory	Computer names and capabilities
Operational memory	Previous commands and outcomes
Procedural memory	Approved recurring workflows

Memory records should include provenance, creation time, modification time, owner, confidence where applicable, sensitivity level and visibility rules.

The memory engine should support creating, searching, updating, correcting, exporting and deleting records.

Initially use SQLite full-text search. Add semantic retrieval and embeddings later, when simple retrieval proves insufficient.

Do not automatically turn every conversation into permanent memory. The system should distinguish between temporary context and information worth retaining.
20. Context assembly
Before contacting a model, the Core constructs a bounded context containing only relevant information.
System instructions
    +
Current user identity
    +
Relevant conversation history
    +
Retrieved memories
    +
Available authorized tools
    +
Relevant device state
    +
Current request


This prevents enormous, expensive prompts and reduces unnecessary disclosure of private information.

A weather question does not need the contents of your repositories, filesystem, device credentials or previous coding conversations.

Part VI — Tools and capabilities
21. Universal tool engine
Every operation the assistant can perform should be registered as a structured tool.

Each tool must define its name, description, input schema, output schema, risk level, required capabilities, authorization policy, timeout, retry behavior and execution handler.

Example:
{
  "name": "filesystem.transfer",
  "description": "Transfer files between authorized devices",
  "input": {
    "source_device": "macbook",
    "source_path": "Downloads/report.pdf",
    "destination_device": "home-server",
    "destination_path": "Incoming/report.pdf"
  },
  "risk": "write",
  "required_permissions": [
    "filesystem.read",
    "filesystem.write"
  ],
  "execution_mode": "background"
}


The model proposes structured arguments. The Rust Core validates them, resolves device identities, evaluates permissions and executes the appropriate operation.
22. Complete planned tool catalogue

General intelligence

web.search · web.fetch · weather.current · weather.forecast · calculator.evaluate · knowledge.search




Device management

device.list · device.status · device.health · device.capabilities · device.wake · device.restart




Filesystem

filesystem.list · filesystem.search · filesystem.read · filesystem.write · filesystem.copy · filesystem.move · filesystem.transfer · filesystem.delete · filesystem.hash




Operating systems

system.info · system.resources · system.list_processes · system.launch_application · system.stop_process · system.execute




Server administration

server.service_status · server.start_service · server.stop_service · server.restart_service · server.logs · server.storage · server.backup




Networking

network.interfaces · network.status · network.open_ports · network.diagnostics · network.firewall_inspect · network.firewall_modify




Software development

git.repositories · git.status · git.diff · git.branch · git.worktree · coding.run_agent · coding.run_tests · coding.build · coding.task_status · coding.cancel · coding.create_pull_request




Personal assistance

calendar.events · calendar.create_event · reminder.create · reminder.list · reminder.cancel · memory.search · memory.save · memory.update




Media

media.search · media.play · media.pause · media.resume · media.stop · media.skip · media.volume · media.group




Smart home

iot.devices · iot.get_state · iot.set_state · iot.scenes · iot.activate_scene · iot.automation




Task orchestration

task.create · task.status · task.list · task.cancel · task.retry · task.schedule · task.result




Notifications

notification.send · notification.schedule · notification.list · notification.acknowledge




This is the intended mature catalogue, not the initial implementation scope.
23. MCP integration
The Core should eventually operate both as an MCP client and as an MCP server.

As a client, it can connect to existing MCP servers for additional capabilities. As a server, it can expose selected capabilities of our own ecosystem to other authorized AI applications.

MCP tools must pass through the same permission engine as native tools.

Installing an MCP integration must not automatically give it unrestricted access to the server or local filesystem. Each integration should have an independently configured trust boundary.

Part VII — Native cross-device agents
24. Device Agent architecture
Every authorized computer runs a lightweight native Rust background service.
Agents establish authenticated outbound connections. No public inbound agent ports are necessary.
Each agent should implement its own local authorization checks, so a compromised Core cannot automatically bypass every restriction on another device.
25. Agent lifecycle
State	Meaning
Unregistered	Not part of the ecosystem
Pending approval	Pairing requested
Registered	Identity verified
Connecting	Attempting connection
Online	Ready to accept permitted jobs
Busy	Executing tasks
Degraded	Some capabilities unavailable
Offline	Not currently reachable
Revoked	No longer trusted

Device identity should be independent of IP address.

Pairing should generate a unique device identity and cryptographic credentials, followed by explicit owner approval.

Do not use one shared password across every device.
26. Operating-system support
Feature	macOS	Windows	Ubuntu
Filesystem operations	Yes	Yes	Yes
Hardware statistics	Yes	Yes	Yes
Process management	Yes	Yes	Yes
Native app launching	Yes	Yes	Yes
File transfer	Yes	Yes	Yes
Coding agents	Yes	Yes	Yes
Service management	launchd	Windows Services	systemd
Notifications	Native	Native	Where supported
Firewall management	Restricted	Restricted	Restricted
Background startup	launchd	Service/task	systemd

Desktop features that require an interactive user session should be handled by a separate session component where needed. A Windows system service, for example, should not be assumed to have ordinary access to the logged-in user's desktop.
27. Cross-device file transfer
Example request:
Send the latest MuseBase build from my server to my MacBook.

Execution flow:
Resolve source device
    ↓
Resolve authorized repository
    ↓
Identify requested build
    ↓
Validate source and destination paths
    ↓
Check permissions and available space
    ↓
Create transfer job
    ↓
Stream file in chunks
    ↓
Verify checksum
    ↓
Atomically finalize destination
    ↓
Notify user


The file transfer engine must support large files without loading them completely into RAM, resumable transfers, checksum verification, transfer cancellation, progress reporting, conflict handling and temporary files.

Where practical, transfer file data directly between authorized agents instead of relaying everything through the AI Core.

The central model does not need to receive the actual contents of files it is simply transferring.

Part VIII — Software development orchestration
28. Codex integration
This is one of the most valuable capabilities for your existing software development workflow.

You should eventually be able to say:
Hey ChatGPT, run Codex on MuseBase, investigate why the login page is failing, fix the issue, run the tests and tell me when it's finished.

The system should handle the development lifecycle without requiring you to manually open a terminal.
1. Understand the development request.
2. Find MuseBase in the registered repository catalogue.
3. Select the authorized development machine.
4. Evaluate execution permissions.
5. Create an isolated Git worktree and task branch.
6. Launch the configured coding agent.
7. Capture structured progress, logs and approvals.
8. Run repository-specific validation commands.
9. Collect changes, test results and final summary.
10. Request review or create an authorized pull request.
11. Notify the originating user.

Codex supports non-interactive execution through codex exec, which provides a practical foundation for the first coding-agent adapter. Sandbox and execution options should be validated against the installed CLI version. 

OpenAI Developers

29. Repository registry
Every authorized repository should have its own configuration.
[[repositories]]
id = "musebase"
name = "MuseBase"
device = "home-server"
path = "/srv/workspaces/musebase"
default_branch = "main"

[repositories.permissions]
read = true
modify = true
create_branch = true
push = false
deploy = false
access_secrets = false

[repositories.validation]
commands = [
    "npm run lint",
    "npm run test",
    "npm run build"
]


These paths and commands are examples. The actual registry must use the verified repository locations and scripts.

Other projects such as your Mini Program, Mocha Browser, Scout, personal infrastructure and future applications can be registered independently.
30. Coding task management
A coding job should expose:
Task ID
Repository
Assigned machine
Coding provider
Original prompt
Current state
Working branch
Working directory
Elapsed time
Latest progress event
Pending approvals
Changed files
Test results
Execution logs
Final summary


The assistant should be able to manage multiple simultaneous jobs.
Coding sessions

Illustrative CLI / desktop view
MuseBase

Running

Investigate login failure


Mocha Browser

Testing

Improve tab management


Scout

Approval required

Add Rust validation rules


Personal AI

Queued

Run integration tests



Future voice commands should include checking progress, stopping a task, continuing a session, reading its errors, responding to approval requests and summarizing code changes.

Production deployments must remain a separately authorized capability.

Part IX — Background processing and automation
31. Persistent task engine
Unlike a regular chatbot, our assistant needs to initiate work and continue accepting new requests while that work executes.

Tasks must survive conversation termination, device disconnects and Core restarts where recovery is possible.
Tasks transition through persistent states independently of conversations.
Essential functionality includes idempotency keys, execution leases, cancellation, timeouts, priority queues, retry policies, resource limits, crash recovery and progress events.

Retries must not blindly repeat destructive or non-idempotent actions. When the result of an interrupted operation is unknown, the system should reconcile its actual state before proceeding.
32. Scheduler
Eventually, support natural-language scheduling:
Request	Execution
Every morning, check my server	Recurring health check
Remind me tomorrow at 10	Scheduled notification
Run MuseBase tests every night	Recurring coding job
Tell me if disk usage exceeds 90%	Conditional monitor
Back up my projects every Sunday	Scheduled backup
Notify me when Codex finishes	Task completion subscription
Turn off the lights at midnight	Smart-home schedule

The scheduler should store timezone-aware timestamps and clearly distinguish one-time jobs, recurring jobs, event-triggered workflows and conditional monitoring.
33. Notification engine
Notifications need independent delivery channels: Echo speakers, desktop notifications, mobile push, CLI events, web interfaces and optional messaging integrations.

The routing engine should know where a request originated, which devices are currently online, whether the notification is private, and whether the user has enabled quiet hours.

A coding job completing at 3 AM should not automatically shout its results through every speaker in the house.

Part X — Security architecture
34. Trust boundaries
Security must be built into the project from its first commit.

We are developing something that could access source code, computers, files, smart-home systems, network infrastructure and production servers. A successful attack against a poorly designed version could compromise the entire environment.
AI model
Understands requests and proposes actions

Structured tool validation
Validate schema, arguments and target resources

Permission engine
Allow, deny or require owner approval

Device agent authorization
Independent local policy enforcement

Actual operating-system operation


The model must never be capable of bypassing this chain.
35. Permission classifications
Level	Examples	Default
L0 — Public information	Weather, calculations	Automatic
L1 — Read-only	CPU usage, disk usage	Authorized devices
L2 — Private read	Personal files, repository contents	Scoped access
L3 — Reversible writes	File transfers, launching apps	Scoped access
L4 — Sensitive actions	Deletion, service restarts, Git push	Approval or explicit policy
L5 — Privileged operations	Firewall changes, production deployment	Strong approval
L6 — Critical security changes	Credentials, identity policies, remote access configuration	Administrative interface only by default

A voice wake word is not authentication.

Anyone in the room, including a television or a recorded voice, could potentially activate the speaker. Sensitive operations therefore need confirmation on a separately authenticated device, not merely another spoken response.
36. Example permission policy
default = "deny"

[[rules]]
tool = "weather.*"
decision = "allow"

[[rules]]
tool = "system.resources"
device = "home-server"
decision = "allow"

[[rules]]
tool = "filesystem.read"
device = "macbook"
paths = ["~/Documents/Shared"]
decision = "allow"

[[rules]]
tool = "coding.run_agent"
repositories = ["musebase"]
decision = "allow"

[[rules]]
tool = "network.firewall_modify"
decision = "require_approval"

[[rules]]
tool = "filesystem.delete"
decision = "require_approval"

[[rules]]
tool = "system.execute_privileged"
decision = "deny"


The actual policy engine must implement precise path matching, canonicalization, resource constraints and explicit rule precedence. A simple string-prefix comparison is not sufficient for filesystem security.
37. Security threat model
Threat	Protection
Unauthorized person speaking to Echo	Separate authentication for sensitive actions
Malicious website instructions	Treat fetched content as untrusted data
Prompt injection in repositories	Independent tool authorization
Compromised device	Per-device identities and revocation
Leaked API keys	OS keychain or restricted credential storage
Network interception	TLS and authenticated connections
Replayed commands	Nonces, expiration and request identifiers
Path traversal	Canonical paths and constrained filesystem roots
Malicious MCP tools	Integration-specific scopes
Arbitrary shell execution	Structured tools and sandboxing
Compromised coding task	Isolated worktrees and restricted credentials
Dangerous firewall modifications	Approval, explicit network scope and recovery
Database theft	Restricted access and encrypted sensitive data
Runaway automation	Quotas, deadlines and emergency cancellation

The Echo Dot 2nd generation also has a particular hardware privacy limitation: EchoMuse documents that its mute function operates through software/audio-chip controls rather than a physical microphone disconnection. We should preserve and respect that mute state, while not overstating its hardware isolation. 

GitHub

38. Emergency controls
There must be a management command capable of putting the entire system into restricted mode.
assistantctl lockdown
assistantctl unlock
assistantctl devices revoke macbook
assistantctl tasks cancel --all
assistantctl approvals list
assistantctl audit tail
assistantctl secrets rotate


Lockdown should stop new execution, revoke outstanding approvals and attempt to cancel running operations. It must report operations that could not be safely cancelled.

Part XI — Smart home and media
39. IoT architecture
Home Assistant should become an optional integration, not the operating foundation of the project.
Technology	Role
Home Assistant	Existing smart-home integrations
MQTT	Lightweight IoT communication
Matter	Supported interoperable devices
Zigbee	Devices through a compatible coordinator
Bluetooth LE	Nearby compatible accessories
Native HTTP APIs	Custom devices and services
ESPHome	Custom embedded hardware
mDNS	Local service discovery

Our AI Core should normalize devices into capabilities rather than tying intelligence to vendor-specific commands.

A light from one manufacturer and a light from another manufacturer should both expose the same conceptual set_brightness operation when supported.
40. Unified device registry
Every registered entity should have a common representation.
{
  "id": "bedroom-light",
  "name": "Bedroom light",
  "type": "light",
  "room": "bedroom",
  "integration": "home-assistant",
  "capabilities": [
    "power",
    "brightness",
    "color_temperature"
  ],
  "state": {
    "online": true,
    "power": true
  }
}


This allows natural commands like “turn everything off in my bedroom except my computer” to resolve against real device identities and supported capabilities.
41. Entertainment engine
Eventually support local music libraries, internet radio, supported streaming integrations, media playback on computers, speaker groups and synchronized multi-room playback.

Entertainment playback and AI conversation audio should have independent lifecycles.

When a request begins, the system should temporarily reduce media volume or pause playback, play the assistant's response and restore the previous playback state.

Streaming services such as Spotify, Apple Music and YouTube must use supported integrations and account for their playback and authorization restrictions.

Part XII — Management interfaces
42. CLI-first development
The CLI is the first full interface we will build after establishing the Echo integration.
assistantctl chat "How are you?"

assistantctl devices list
assistantctl devices status echo-bedroom

assistantctl voice test
assistantctl voice speak "Hello"

assistantctl tools list
assistantctl tools inspect system.resources

assistantctl tasks list
assistantctl tasks status TASK_ID
assistantctl tasks cancel TASK_ID

assistantctl coding run musebase "Fix login"

assistantctl memory search "MuseBase"
assistantctl memory list

assistantctl approvals list
assistantctl approvals approve APPROVAL_ID

assistantctl doctor
assistantctl logs --follow


The CLI should have structured JSON output for automation as well as human-readable output.

Every capability accessible through voice should also be available through a supported programmatic interface.
43. Desktop application
Eventually build a compact, terminal-first desktop application that follows the design principles you've established for your coding cockpit rather than a generic AI SaaS dashboard.





PERSONAL AI / CONTROL

● ONLINE

WORKSPACEAssistant

Sessions

Tasks

Devices

Memory

Permissions

Settings


DEVICES
Echo Dot


MacBook


Server


Desktop PC


assistant / live



Check my server and run MuseBase tests.
12:24:01 · Echo / Bedroom$ system.resources

CPU: 12.4%

Memory: 6.2 GB / 16 GB

Status: healthy

$ coding.run_tests musebase

Created task #0042

● Running tests...

Your server is healthy. I've started the MuseBase tests.

Enter a command...




● Core connected

3 devices · 1 active task


Illustrative desktop interface direction, not a prerequisite for the voice MVP.The desktop application should prioritize conversations, active coding sessions, task progress, device status, approvals, memory management and real-time execution logs.

No token dashboards, decorative graphs or unnecessary navigation.

A lightweight cross-platform desktop framework such as Tauri can be evaluated when we reach this milestone.
44. Mobile application
The mobile app should eventually provide a portable interface for the entire system.

Its most important initial features will be authenticated approvals, task notifications, voice conversations, remote device status and an emergency lockdown control.

The mobile application should communicate with the Core through the same API used by every other client.

Part XIII — Storage and communication
45. Database schema
The initial database should evolve through versioned migrations.
Table	Purpose
users	User identities
devices	Registered devices
device_credentials	Device authentication metadata
device_capabilities	Supported operations
conversations	Conversation sessions
messages	Conversation history
memories	Persistent knowledge
memory_sources	Memory provenance
tasks	Persistent jobs
task_events	Job progress
task_results	Execution outcomes
tool_executions	Tool execution records
policies	Access-control configuration
approvals	Pending and completed approvals
audit_events	Security audit records
repositories	Registered coding projects
coding_sessions	Agent execution state
file_transfers	File-transfer progress
notifications	Notification delivery records
schedules	Recurring and scheduled jobs
integrations	External service configuration
provider_usage	AI usage and cost accounting

SQLite is sufficient for the initial single-Core architecture. PostgreSQL can be considered if multi-user concurrency or deployment requirements outgrow it.
46. Core API
GET    /health
GET    /ready

POST   /v1/auth/pair
POST   /v1/auth/refresh

GET    /v1/devices
GET    /v1/devices/{id}
POST   /v1/devices/{id}/commands

POST   /v1/conversations
GET    /v1/conversations/{id}
POST   /v1/conversations/{id}/messages

GET    /v1/tools
POST   /v1/tools/{name}/execute

GET    /v1/tasks
POST   /v1/tasks
GET    /v1/tasks/{id}
POST   /v1/tasks/{id}/cancel

GET    /v1/approvals
POST   /v1/approvals/{id}/approve
POST   /v1/approvals/{id}/deny

GET    /v1/memories
POST   /v1/memories
DELETE /v1/memories/{id}

GET    /v1/repositories
POST   /v1/coding/tasks

WS     /v1/connect/agent
WS     /v1/connect/voice
WS     /v1/events


The API should be versioned from day one, even though implementation will happen incrementally.
47. Internal event protocol
{
  "version": 1,
  "event_id": "unique-event-id",
  "type": "task.completed",
  "source": "home-server",
  "correlation_id": "conversation-or-task-id",
  "timestamp": "2026-12-07T04:22:00Z",
  "payload": {
    "task_id": "task-0042",
    "status": "success"
  }
}


Important events should be persisted before delivery where reliability requires it.

We need structured events for conversation activation, device registration, disconnection, tool execution, approvals, task progress, task completion, scheduled actions and errors.

Part XIV — Infrastructure and deployment
48. Development environment
Initially, run everything on your MacBook.










Echo Dot 2nd Gen
emOS + EchoMuse firmwareWi-Fi voice endpoint

Local network
MacBook — Development machine
EchoMuse controller · Rust Core · SQLite · CLI

Authorized outbound connection
AI provider
Realtime conversation and reasoning


This is the simplest environment for debugging the entire system while we still have physical access to the speaker.
49. Permanent home-server deployment
Once the voice pipeline is reliable, move the always-on components to your Ubuntu server.
/srv/personal-ai/
├── bin/
├── config/
├── data/
│   ├── database/
│   ├── tasks/
│   ├── artifacts/
│   └── transfers/
├── backups/
├── logs/
└── runtime/


Keep hosted production applications, personal assistant infrastructure and coding-agent workspaces separately isolated.

The Core should run as a dedicated unprivileged operating-system user.

Suggested services:
personal-ai-core.service
personal-ai-agent.service
echomuse-controller.service


Use systemd restart policies, resource constraints and restricted filesystem access.
50. Connectivity inside and outside China
Since your development environment has previously involved Chinese internet connectivity, provider access must be tested before making external AI services a dependency of the entire application.

The system must gracefully handle blocked or unavailable provider connections, high latency, DNS failures, interrupted WebSockets and local network disconnections.

The Echo itself should only need connectivity to its local controller. The Core handles external AI requests.

For remote device access, use a private authenticated network rather than publicly exposing the management interfaces.

Basic local device operations should remain available through the CLI even when external AI providers are unreachable.
51. Cost management
OpenAI API usage is a separate consideration from your ChatGPT subscription. Realtime audio sessions incur API usage charges based on model and modality. 

OpenAI API

Implement per-provider budgets, per-session limits, maximum conversation duration, usage records and configurable daily or monthly spending thresholds.

The microphone can remain locally available for wake-word detection without maintaining a permanently active billable cloud conversation.

Part XV — Performance, testing and reliability
52. Initial performance targets
These are engineering targets, not measured capabilities.
Wake acknowledgement≤ 200 ms
After local wake detection
First spoken response≤ 1.5 s
Median for simple requests
Speech interruption≤ 300 ms
After interruption detection
Agent idle memory≤ 30 MB
Without heavy workloads
Agent idle CPU~0%
Event-driven execution
Local tool dispatch≤ 100 ms
Excluding operation runtime
Core idle memory≤ 100 MB
Excluding controller and local models
Initial uptime target99.9%
Measured after permanent deployment


Actual voice latency will depend on the Echo hardware, Wi-Fi, internet connection, AI provider and requested operation.
53. Testing strategy
Test category	Purpose
Unit tests	Validate isolated domain behavior
Integration tests	Validate communication between modules
Protocol tests	Validate EchoMuse messages and audio framing
Contract tests	Validate provider and adapter interfaces
Hardware tests	Validate the physical Echo Dot
Security tests	Validate permissions and trust boundaries
Performance tests	Measure latency and resource consumption
Failure tests	Verify crash and disconnection recovery
Soak tests	Verify long-running reliability
Regression tests	Prevent reintroducing known defects

The assistant must be testable without requiring a physical Echo or paid API requests.

Implement a simulated voice endpoint, mock AI provider and mock device agent.
54. Critical failure scenarios
Before permanent deployment, test each of these situations.
Failure	Required behavior
Echo disconnects during speech	Cancel or safely terminate session
AI provider disconnects	Recover or report unavailability
Core crashes during coding job	Reconcile task state after restart
Device agent disappears	Mark device offline
Transfer interrupted	Resume or discard incomplete transfer safely
Database unavailable	Reject state-changing operations
Permission denied	Report denial without execution
Duplicate task request	Avoid unintended duplicate execution
Muted Echo	Never forward microphone audio
Invalid AI tool arguments	Reject them
User cancels a task	Stop safely and report resulting state
Malicious instructions in web content	Do not grant additional authority
Invalid device credentials	Reject connection
Agent reports unsupported operation	Handle gracefully


Part XVI — Complete development roadmap
We should build this project as approximately 18 engineering milestones, with each milestone producing something functional.
Project starting position

1 / 18




















Rooting and provisioning reported complete. Integration validation is next.
Interactive engineering checklist
5 of 117 implementation checkpoints marked complete
4%



00Hardware provisioningReported complete

01Hardware integration validationStart here[ ] Record installed firmware and controller revisions
[ ] Verify current device connection
[ ] Confirm mute, buttons and volume
[ ] Capture valid microphone audio
[ ] Play a known test sound
[ ] Test power-cycle recovery
[ ] Resolve any outstanding wake-word asset errors



02Core repository foundation0/6 checkpoints[ ] Create Rust Cargo workspace
[ ] Introduce configuration and logging
[ ] Implement health and readiness endpoints
[ ] Create management CLI
[ ] Implement simulated device and mock provider
[ ] Establish formatting, linting and CI checks



03EchoMuse controller bridge0/7 checkpoints[ ] Inspect pinned controller source
[ ] Trace voice-session entry and playback path
[ ] Introduce backend adapter interface
[ ] Connect controller to Rust Core
[ ] Implement session event translation
[ ] Stream microphone audio and return PCM playback
[ ] Test cancellation and reconnect behavior



04Realtime voice MVP0/7 checkpoints[ ] Connect OpenAI Realtime provider
[ ] Convert negotiated audio formats
[ ] Stream user audio
[ ] Stream generated audio back to Echo
[ ] Implement session timeout and cancellation
[ ] Support physical action button
[ ] Complete first spoken conversation



05Alexa-quality interaction0/7 checkpoints

06Intelligence and general tools0/7 checkpoints

07Persistent conversation and memory0/7 checkpoints

08Device registry and MacBook agent0/6 checkpoints

09Ubuntu and Windows agents0/6 checkpoints

10Persistent tasks and file transfers0/7 checkpoints

11Coding-agent orchestration0/7 checkpoints

12Security hardening0/7 checkpoints

13Permanent Ubuntu deployment0/6 checkpoints

14Scheduling and notifications0/6 checkpoints

15Media, smart home and multiple Echoes0/6 checkpoints

16Desktop, mobile and web interfaces0/6 checkpoints

17Software independence and optimization0/7 checkpoints

 Copy development checklist
The initial hardware milestones are premarked based on your previous setup reports. The integration validation phase will independently establish the actual current state.

Part XVII — Start coding now
55. What we are building first
We should not start by building memory, coding orchestration, a desktop application or a smart-home engine.

Our first executable product must accomplish this:
You“Hey Assistant, can you hear me?”



Echo Dot“Yes, I can hear you. How can I help?”


Target behavior for our first working prototype.
But unlike a disposable demo, every part of that pipeline must have clean interfaces so we can extend it into the complete ecosystem.
56. First coding sprint
Issue	Task	Priority
ECHO-001	Inspect existing EchoMuse installation	P0
ECHO-002	Verify installed firmware and controller compatibility	P0
ECHO-003	Verify hardware audio input and output	P0
CORE-001	Create Rust workspace	P0
CORE-002	Configuration and structured logging	P0
CORE-003	Implement health endpoints	P0
CORE-004	Define voice-endpoint protocol	P0
CORE-005	Implement mock voice endpoint	P0
BRIDGE-001	Identify controller integration seam	P0
BRIDGE-002	Implement EchoMuse backend adapter	P0
AUDIO-001	Implement audio format conversion	P0
AUDIO-002	Implement bidirectional streaming	P0
AI-001	Implement realtime provider abstraction	P0
AI-002	Implement OpenAI Realtime adapter	P0
VOICE-001	Implement conversation state machine	P0
VOICE-002	Complete end-to-end voice conversation	P0
VOICE-003	Implement reliable cancellation	P1
VOICE-004	Integrate wake-word activation	P1
TEST-001	Create automated integration tests	P0

P0 means blocking the milestone. P1 means important immediately after the initial end-to-end path works.
57. Initial repository setup
On your MacBook, we can first inspect the existing EchoMuse checkout without modifying it.
cd ~/Developer/EchoMuse

git status --short
git rev-parse HEAD
git describe --tags --always
git remote -v

ls -la
ls -la controller
ls -la controller-ea
ls -la device
ls -la emos


Then establish our separate repository.
mkdir -p ~/Developer/personal-ai

cd ~/Developer/personal-ai

git init

rustc --version
cargo --version

cargo new apps/core-server --bin
cargo new apps/management-cli --bin
cargo new crates/protocol --lib
cargo new crates/domain --lib
cargo new crates/voice --lib
cargo new providers/mock --lib


The actual workspace manifest should use compatible Rust editions, shared dependencies and consistent linting configuration.

We should not modify the existing EchoMuse installation until we have recorded its current state.
58. Master instruction for the coding agent
This is the implementation prompt I would use to initiate the project with Codex.
Personal AI Operating Layer — Initial Implementation
You are the principal software architect and systems engineer responsible for implementing a privately owned personal AI operating layer.

The first physical endpoint is an already-rooted and provisioned Amazon Echo Dot 2nd Generation (biscuit_puffin, ARMv7), running EchoMuse/emOS. The existing EchoMuse source repository is located at ~/Developer/EchoMuse.

The new application must be an independent Rust project. Initially it will run on macOS for development, and eventually run permanently on an Ubuntu home server.
Primary objective
Build a modular, secure and extensible AI Core that initially enables natural two-way voice conversations through the Echo Dot, and will eventually support cross-device agents, persistent memory, tool execution, coding orchestration, smart-home control, file transfers, scheduling and remote administration.

The Echo Dot is a voice endpoint. It must never become the central intelligence or orchestration layer.
Phase 1: Inspect and verify
Before implementing changes:
1. Inspect the existing EchoMuse repository, checked-out commit, firmware compatibility, controller configuration and available documentation.
2. Determine the actual installed firmware and controller versions.
3. Verify the device connection, microphone input, speaker output, physical controls and mute state.
4. Trace the existing controller's complete voice lifecycle, from wake detection through microphone streaming to response playback.
5. Identify the smallest reliable integration seam for replacing or adapting its Home Assistant conversation backend.
6. Document unresolved assumptions, protocol differences, dependencies and hardware limitations.
Do not reflash the Echo, alter boot partitions, modify recovery images or reinstall working firmware without explicit approval.

Do not assume the current upstream protocol is identical to the installed firmware.
Phase 2: Core foundation
Create an independent Rust Cargo workspace.

Use Tokio, Axum, Serde, typed domain models, structured tracing and validated configuration where appropriate.

Implement only the foundational crates and applications required for the first milestone.

Establish:
- A Core server application.
- A management CLI.
- Shared protocol types.
- Voice endpoint abstraction.
- AI provider abstraction.
- Conversation state machine.
- A mock AI provider.
- A simulated voice endpoint.
- Health and readiness checks.
- Structured error handling.
- Automated tests.
Do not prematurely create empty modules, unnecessary interfaces, placeholder services or speculative distributed infrastructure.
Phase 3: EchoMuse integration
Preserve the existing EchoMuse device firmware and hardware functionality.

Reuse its microphone handling, speaker playback, wake recognition, audio processing and device management.

Implement a minimal bridge or targeted controller adaptation that exchanges structured session events and bidirectional audio with the Rust Core.

Keep the integration isolated from intelligence, permissions and conversation logic.

Implement explicit audio-format negotiation, bounded buffers, resampling, session identity, cancellation, timeouts and reconnection handling.

Do not record raw microphone audio by default.

Do not expose the EchoMuse root shell as an ordinary AI tool.
Phase 4: AI voice integration
Implement the OpenAI Realtime API behind a provider abstraction.

Keep API credentials exclusively within appropriately protected backend configuration.

Support streaming microphone audio to the provider and streaming generated audio back to the Echo.

Implement conversation activation, speech response, cancellation and clean session termination.

Use a deterministic mock provider for automated tests.

The application must remain capable of reporting errors when external providers are unavailable.
Engineering requirements
Maintain strict module boundaries, thin routes, reusable services, typed interfaces and appropriate platform adapters.

Avoid oversized files, god objects, unnecessary global state, excessive dependencies, uncontrolled task spawning and blocking operations on asynchronous worker threads.

Use small focused modules. Treat files above approximately 500 lines as candidates for architectural review, not as an automatic failure.

Use structured error types and meaningful logs.

Never silently swallow an error.

Never claim a feature works unless its implementation and appropriate tests establish that it works.

Run formatting, compilation, linting and tests after each meaningful implementation phase.

Use the three-pass workflow: implement, review and improve, then validate.
Security requirements
The architecture must be deny-by-default.

The AI model may propose structured tool calls but must not directly authorize privileged execution.

Introduce explicit security boundaries between voice endpoints, the Core, external providers and future device agents.

Never expose unrestricted host command execution, public management endpoints or root-level access to the language model.

Preserve physical mute behavior.

Never commit credentials, private keys, access tokens or personal device configuration to version control.
Scope restrictions
Do not implement the complete mature ecosystem yet.

Do not build a desktop dashboard, mobile application, large memory subsystem, IoT engine or coding orchestration system before the first voice integration succeeds.

Do not rewrite EchoMuse firmware or its complete controller simply to change implementation languages.

Keep future extension points clear without overengineering their implementations.
Initial acceptance criteria
The first milestone is complete only when:
- The Rust Core starts reliably on macOS.
- The management CLI can query Core health.
- The existing Echo Dot is verified to be connected.
- Microphone audio reaches the Rust integration.
- Generated or test audio plays through the Echo speaker.
- A spoken user request receives a natural spoken AI response.
- Sessions can terminate and recover from disconnections.
- Mute state is respected.
- No unnecessary microphone recording occurs.
- Automated mock-provider and protocol tests pass.
- The implementation and startup process are documented.
Begin with repository inspection and hardware integration verification. Then implement the smallest complete vertical slice from the Echo microphone through the Rust Core to an AI provider and back to the Echo speaker.

Report concrete findings, changed files, executed tests, remaining blockers and the next implementable milestone. Do not substitute plans or placeholder implementations for working functionality.





Part XVIII — Definition of the finished product
When the entire system is mature, these should all be ordinary interactions.

What's the weather today?

It'll be warm this afternoon, with rain expected later.




How's my server doing?

All services are healthy. Your main storage volume is at 42% capacity.




Run Codex on MuseBase and fix the login page.

I've created an isolated coding task. I'll notify you when the tests finish.




Send the latest build to my PC.

The transfer has started. I'll verify the file when it arrives.




Open port 8080 for my development server.

Should this be accessible only on your local network? I'll need your approval before changing the firewall.




Remind me to review the coding task tomorrow.

Reminder scheduled for tomorrow.




Turn off everything in my bedroom.

I've turned off the lights and other authorized devices. Your computer is still running.



Illustrative future interactions, dependent on implemented integrations and permissions.
Reference documentation
Resource	Purpose
EchoMuse source repository	Upstream hardware integration
Device-controller protocol	Communication and audio framing
EchoMuse voice pipeline	Audio processing and wake behavior
Private listening protocol	Microphone session management
emOS source and documentation	Firmware and operating system
EchoMuse releases	Version compatibility
OpenAI Realtime API	Streaming voice intelligence
Model Context Protocol	External tool integration

Where we begin
The principal unresolved technical question is the exact integration seam in your locally installed EchoMuse controller. I have reviewed the upstream documentation and recovered your previous provisioning context, but I have not inspected your actual local checkout or independently tested your physical speaker in this response.

The architecture, repository naming, performance targets and proposed interface contracts are engineering decisions I've made for this plan; they are not existing implementations.

Our immediate priority is a complete vertical slice:
Echo Dot
    ↕
EchoMuse Controller
    ↕
Our Rust AI Core
    ↕
OpenAI Realtime API


Once we can genuinely speak to your Echo and receive intelligent responses through our own Rust backend, we will have the foundation upon which every other capability in this plan can be built.

We are not building another Alexa skill. We are building the underlying infrastructure for your own personal AI ecosystem.