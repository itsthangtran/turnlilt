# Turnlilt

Turnlilt is a proposed macOS meeting prompter for people working in English as a second language. It follows a conversation and suggests a response the participant can say aloud. The transcript supports evidence and review, not the main live interface.

**Status:** The [meeting journey](docs/design/README.md#main-flow-decisions) is agreed. No sprint is authorized. There is no app, installer or migration tool in this repository.

The [planned platform boundary](docs/architecture/platform-boundary.md) pairs one portable Rust core with native applications. Only the macOS app is in scope. Testing the core on Windows and Linux does not imply an app release there.

- [Design guide](docs/README.md): product flow, architecture, decisions and evidence standards.
- [Delivery plan](plans/261215-1455-turnlilt/plan.md): sprint backlog, dependencies and review gates.
- [Agent context](AGENTS.md): scope and safety rules for contributors using coding agents.
