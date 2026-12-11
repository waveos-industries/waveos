# Security Policy

## Reporting a vulnerability

Please do not open a public GitHub issue for security vulnerabilities. Report them privately to the repository maintainers via GitHub Security Advisories (or direct private contact) with:

- A description of the vulnerability and its impact
- Reproduction steps or a minimal proof of concept
- Affected commit or release version

## Security model and boundaries

- **Local daemon authority**: `wave-daemon` runs with the privileges of the local OS user. Local agent execution is not a container or VM isolation boundary; run untrusted workloads inside a dedicated sandbox or isolated environment.
- **Loopback & IPC listeners**: Keep daemon HTTP and IPC endpoints bound to local/loopback interfaces unless explicitly protected by an authenticated transport.
- **Secrets handling**: Never hardcode API keys, tokens, or credentials in `waveos.toml`, source files, commits, or logs. Pass secrets via environment variables or dedicated secret storage.
- **Supply-chain checks**: Dependencies are audited via `cargo audit`, `cargo deny`, and `bun audit` (`make security` and `.github/workflows/audit.yml`).
