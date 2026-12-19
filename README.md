# Codeclip

https://github.com/user-attachments/assets/9684abec-5054-4e50-aaa0-d47602acb9a1

For large repositories, you can configure Codeclip to run hundreds of agents in parallel. While some read your diff, others trace dependencies across your codebase. One narrated clip shows you what changed, what it affects, and why it matters.

Ask a question about a repository and get a narrated HTML video with a seekable timeline, captions, themes and links back to the code. The local CLI builds the clip on your machine and calls your model and voice providers directly. You don't need a Codeclip account!

## Quickstart

Install from source on macOS or Linux with Git, stable Rust and Cargo (edition 2024), Node.js 22 or 24, and pnpm 10 or 11. On macOS, install the Xcode command line tools.

```sh
git clone https://github.com/sidhantchadda/codeclip.git
cd codeclip
node install.mjs
export PATH="$HOME/.local/bin:$PATH"
codeclip generate --help
```

The installer puts `codeclip` in `~/.local/bin` and bundles the matching player under `~/.local/libexec/codeclip`. Set `PREFIX` to change that location. Keep Node.js installed and add the bin directory to your shell’s PATH. If you already have an older hosted build, check `which codeclip` before running. The source build runs locally by default.

Set `OPENAI_API_KEY` and `ELEVENLABS_API_KEY` in your shell with your usual secret manager. For a personal preview on macOS, install Zoe Premium or Ava Premium and use `--tts macos` to skip the ElevenLabs key.

**Provider charges apply.** The default requests premium speed tiers. To try Codeclip on its own source at standard rates, run this from the checkout.

```sh
codeclip generate . --cost-saving --output codeclip-output/first \
  --prompt "How does the story plan become a timed animation?"
```

Open `codeclip-output/first/video.html` in a browser. The audio and animation are embedded, so playback works offline. Omit `--output` to create a unique run directory automatically.

## Configure generation

Use `codeclip generate --help` for all options and their defaults. Flags apply to one run.

```sh
codeclip generate . --prompt "How does login work?" \
  --max-investigators 12 --max-parallel-agents 6 \
  --video-length-seconds 90 --max-parallel-generations 4 \
  --animation-model gpt-6.2-sol --animation-reasoning-effort high
```

This lets Codeclip plan up to 12 investigation tasks, run six at once, and later animate up to four scenes at a time. The planner can choose fewer tasks. Raising the total can increase model usage. Check `exploration.planned_investigators` and `exploration.completed_investigators` in `metrics.json`.

| Stage | Flags | Defaults |
| --- | --- | --- |
| Investigation | `--max-investigators`, `--max-parallel-agents` | 4 tasks, 4 at once |
| Investigation and report | `--model`, `--reasoning-effort` | `gpt-6-luna`, `none` |
| Script and scenes | `--story-model`, `--story-reasoning-effort` | `gpt-6.2-sol`, `medium` |
| Target length | `--video-length-seconds` | About 60 seconds, timed to the narration |
| Narration | `--tts`, `--tts-model`, `--voice`, `--tts-speed` | ElevenLabs with a key, `eleven_v4`, built-in voice ID, 1.0× |
| Animation | `--animation-model`, `--animation-reasoning-effort`, `--max-parallel-generations` | `gpt-6.2-sol`, `high`, 8 scenes at once |
| Animation repairs | `--repair-model`, `--repair-reasoning-effort` | `gpt-6-luna`, `medium` |

- By default Sol uses Ultrafast and Luna uses Fast. Use `--fast` to request Fast throughout, or `--cost-saving` for standard rates. Your provider may limit available models and tiers.
- Use `--brief path/to/question.md` for longer requests and `--json` for machine-readable progress.
- Check `metrics.json` and `animation-generation-metrics.json` for usage and estimates. Check `cost.pricing_complete` before relying on totals.

## Data and trust

Run on repositories you are authorized to share with your providers. The investigation sends selected source excerpts and context to the configured model endpoint. ElevenLabs receives narration text when selected. Apple speech runs on-device for personal previews. Only point `--model-base-url` and `--tts-base-url` at trusted endpoints. They receive the corresponding API keys.

The output directory contains a report, script, audio, source references and diagnostics. Review these files and the HTML before sharing. Source links can include local paths, and generated scenes contain executable JavaScript. Use an isolated environment when evaluating unfamiliar code.

## Development

The [investigator](core/src/exploration.rs) produces a report with evidence. The [story planner](core/src/story.rs) turns it into narration and scene guidance. The [animation stage](core/src/animation_generation.rs) generates and checks TypeScript, then the [player builder](visuals/player-build.mjs) bundles the result. The [local command](core/src/cli.rs) uses the same Rust library you can embed in an application.

Run the tests from the checkout with local provider fixtures. No API keys or credits are required.

```sh
pnpm --dir visuals install --frozen-lockfile --ignore-scripts
cargo test --locked --all-features
```

Set `CODECLIP_TEST_BIN` to an absolute path to test an installed executable. To test offline playback, set `PLAYWRIGHT_MODULE` to a Playwright module path and `PLAYWRIGHT_CHANNEL` to an installed Chromium channel.

Codeclip source is covered by the [MIT license](LICENSE). See [third-party notices](THIRD_PARTY.md) for dependencies, including GSAP.
