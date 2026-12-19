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
codeclip --help
```

The installer puts `codeclip` in `~/.local/bin` and bundles the matching player under `~/.local/libexec/codeclip`. Set `PREFIX` to change that location. Keep Node.js installed and add the bin directory to your shell’s PATH. If you already have an older hosted build, check `which codeclip` before running. The source build runs locally by default.

Set `OPENAI_API_KEY` and `ELEVENLABS_API_KEY` in your shell with your usual secret manager. From any repository, ask a question in quotes.

```sh
codeclip "How does login work?"
```

**Provider charges apply.** Codeclip requests the fastest supported tiers by default. Add `--cheap` for standard model rates. For personal previews on macOS, install Zoe Premium or Ava Premium and use `--voice Zoe` or `--voice Ava` to skip the ElevenLabs key.

Open the printed `video.html` path in a browser. The audio and animation are embedded, so playback works offline.

## Configure generation

```sh
codeclip "How does login work?" --duration 90 --agents 12
codeclip "How does Redis resize a hash table?" --repo ../redis --cheap
```

| Option | Effect for this run |
| --- | --- |
| `--repo PATH` | Read another repository. Defaults to the current directory. |
| `--duration 90` | Aim for 90 seconds of narration. The default target is 60. |
| `--agents 12` | Allow up to 12 investigation tasks and 12 running at once. Both limits default to four. |
| `--deep` | Double the default task and source-reading budgets. Concurrency stays the same. Explicit limits take priority. |
| `--cheap` | Request standard rates. By default Sol uses Ultrafast and Luna uses Fast. |
| `--voice VOICE` | Choose an ElevenLabs voice ID or a named Premium voice on macOS. |
| `-o DIR` | Save to a new directory. Otherwise Codeclip creates a unique run directory. |

Use `codeclip --help-advanced` for per-stage models, reasoning effort, parallelism and provider settings. The planner can choose fewer investigators than requested. Larger budgets can increase costs.

For scripts, `codeclip generate` still accepts the original flags. Use `codeclip generate --help-advanced` for details.

```sh
codeclip generate . --brief question.md --json
```

Check `metrics.json` and `animation-generation-metrics.json` for usage and estimates. Check `cost.pricing_complete` before relying on totals.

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
