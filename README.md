# FrameDoctor

[![CI](https://github.com/MiloshMilinkov/FrameDoctor/actions/workflows/ci.yml/badge.svg)](https://github.com/MiloshMilinkov/FrameDoctor/actions/workflows/ci.yml)

> **⚠️ View only — not open source.**
> This code is public for viewing only. Copying, modifying, deploying, redistributing or reusing any part of it (code, design, texts or branding), or using it to train AI models, is not allowed without written permission. See [LICENSE](LICENSE).

A small Windows tray app that makes games run better by fixing real problems, not by applying "booster" tweaks:

- **Health Check** finds performance lost to wrong settings (refresh rate, XMP, wrong GPU, games on a hard drive, and more) and fixes what it safely can, with one-click undo.
- **Session Mode** prepares the PC when a game starts and puts everything back when it closes, even after a crash.
- **Stutter Detective** records frame times during a game and names the likely cause of each spike.

No injection into games, no kernel drivers, no RAM cleaners or registry tweaks, and nothing changes without your click.

![Health Check: the display runs at 60 Hz instead of 144 Hz and the RAM below its rated speed, each with an explanation and a fix](docs/screenshots/health-check.png)

| Session Mode | Stutter Detective |
|---|---|
| ![Session Mode: the PC is prepared for the game in focus, with the power plan raised and OneDrive closed until the game ends](docs/screenshots/session-mode.png) | ![Stutter Detective: frame-time chart of a recorded session with six spikes marked, plus average, 1 % low and 0.1 % low frame rates](docs/screenshots/stutter-detective.png) |

The screenshots show the app's built-in sample data.

## How it was built

FrameDoctor was built with Claude Code, from a written spec through a step-by-step plan, test-first:

- Project rules and commands for the AI agent: [CLAUDE.md](CLAUDE.md)
- Design spec: [docs/superpowers/specs/2026-11-27-framedoctor-design.md](docs/superpowers/specs/2026-11-27-framedoctor-design.md)
- Implementation plan, measurements and review: [docs/superpowers/plans/2026-11-27-framedoctor-milestone-1.md](docs/superpowers/plans/2026-11-27-framedoctor-milestone-1.md)
- The workflow behind it: [claude-workflow](https://github.com/MiloshMilinkov/claude-workflow)

## License

Copyright © 2026 Miloš Milinkov. All rights reserved.

This project is proprietary and **not** open source. No licence is granted to use, copy, modify, deploy or distribute it. See [LICENSE](LICENSE) for the full terms. For permission requests, contact milos300399@gmail.com.

Security issues: see [SECURITY.md](SECURITY.md).
