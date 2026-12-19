# Codeclip

https://github.com/user-attachments/assets/9684abec-5054-4e50-aaa0-d47602acb9a1

For large repositories, you can configure Codeclip to run hundreds of agents in parallel. While some read your diff, others trace dependencies across your codebase. One narrated clip shows you what changed, what it affects, and why it matters.

Ask a question about a repository and get a narrated HTML video with a seekable timeline, captions, themes and links back to the code. The local CLI builds the clip on your machine and calls your model and voice providers directly. You don't need a Codeclip account!

## Quickstart

Use macOS or Linux with Git, stable Rust and Cargo (edition 2024), Node.js 22 or 24, and pnpm 10 or 11. On macOS, install the Xcode command line tools.

```sh
git clone https://github.com/sidhantchadda/codeclip.git
cd codeclip
node install-local.mjs
export PATH="$HOME/.local/bin:$PATH"
codeclip-local --help
```

The installer builds the Rust executable and installs the matching player under `~/.local/libexec/codeclip-local`. Set `PREFIX` to choose another installation directory. Add its `bin` directory to your shell's PATH. The installation works after you move or remove the checkout. Keep Node.js installed.

Set `OPENAI_API_KEY` and `ELEVENLABS_API_KEY` in your shell using your usual secret manager. Use a [configuration file](codeclip.example.toml) to select models and a voice available to your provider accounts. On macOS, you can skip the ElevenLabs key for a personal preview if you have Zoe Premium or Ava Premium installed.

**Provider charges apply.** The default requests premium speed tiers. The example below requests standard rates. Run it from this checkout to explain Codeclip itself.

```sh
codeclip-local . --cost-saving --output codeclip-output/first \
  --prompt "How does the story plan become a timed animation?"
```

Open `codeclip-output/first/video.html` in a browser. The audio and animation are embedded, so playback works offline. Use a new output directory for each run, or omit `--output` to get a unique one automatically.

For a test with no API keys or provider charges, run the following from the checkout.

```sh
pnpm --dir visuals install --frozen-lockfile --ignore-scripts
cargo test --locked --test local
```

## Configure generation

Pass a TOML file with `--config`. Copy the [annotated example](codeclip.example.toml) or include just the settings you want to change. Omitted settings use their defaults.

### Investigation parallelism

By default, Codeclip plans up to four investigation tasks and can run all four at once. To let Codeclip plan up to 12 tasks while running at most four at a time, save this as `codeclip.toml`.

```toml
[exploration]
max_investigators = 12   # Total tasks for the clip
max_parallel_agents = 4  # Tasks that can run at once
```

```sh
codeclip-local . --config codeclip.toml --prompt "How does login work?"
```

The planner may choose fewer tasks. Raising the total can increase model usage. Raising the parallel limit can reduce waiting, up to your provider’s rate limits. To see how many tasks ran, check `exploration.planned_investigators` and `exploration.completed_investigators` in `metrics.json`.

### Models, narration and animation

These are the local defaults for the most common settings. Scene generation has its own parallel limit, independent of the investigators.

```toml
[model]
speed = "fastest"
name = "gpt-6-luna"
reasoning_effort = "none"
story_name = "gpt-6.2-sol"
story_reasoning_effort = "medium"

[story]
target_duration_seconds = 60  # Approximate clip length

[tts]
model = "eleven_v4"
voice = "r1KmysJdVYZjJCm4mL3b"
speed = 1.0  # Speaking rate from 0.7 to 1.2

[rendering]
max_parallel_generations = 8  # Scenes generated at once
generation_model = "gpt-6.2-sol"
generation_reasoning_effort = "high"
repair_model = "gpt-6-luna"
repair_reasoning_effort = "medium"
```

- `fastest` selects Ultrafast for GPT-6.2 Sol and Fast for GPT-6 Luna. For models outside the built-in list, it omits the tier.
- `--fast` and `--cost-saving` override the file for one run. Your provider may limit access to particular models, reasoning settings or tiers.
- Use `--brief path/to/question.md` for longer requests and `--json` for machine-readable progress.
- Check `metrics.json` and `animation-generation-metrics.json` for usage. Cost estimates depend on your configured rates and model coverage. Check `cost.pricing_complete` before using the totals.

## Data and trust

Run on repositories you are authorized to share with your providers. The investigation sends selected source excerpts and context to the configured model endpoint. ElevenLabs receives narration text when selected. Apple speech runs on-device for personal previews. Only use trusted configuration files because they control endpoints and credential environment variable names.

The output directory contains a report, script, audio, source references and diagnostics. Review these files and the HTML before sharing. Source links can include local paths, and generated scenes contain executable JavaScript. Use an isolated environment when evaluating unfamiliar code.

## Development

The [investigator](core/src/exploration.rs) produces a report with evidence. The [story planner](core/src/story.rs) turns it into narration and scene guidance. The [animation stage](core/src/animation_generation.rs) generates and checks TypeScript, then the [player builder](visuals/player-build.mjs) bundles the result. The [local command](core/src/cli.rs) uses the same Rust library you can embed in an application.

After installing the visual dependencies, run `cargo test --locked --all-features`. Tests use local provider fixtures. Set `CODECLIP_TEST_BIN` to an absolute path to test an installed executable. To test offline playback, set `PLAYWRIGHT_MODULE` to a Playwright module path and `PLAYWRIGHT_CHANNEL` to an installed Chromium channel.

Codeclip source is covered by the [MIT license](LICENSE). See [third-party notices](THIRD_PARTY.md) for dependencies, including GSAP.
