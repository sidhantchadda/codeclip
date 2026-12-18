# Third-party software

The MIT license covers the Codeclip source in this repository. Dependencies retain their own licenses. This source distribution includes dependency manifests and lockfiles. Cargo and pnpm fetch third-party code when you build or install.

- **GSAP 3.15.1** powers animation playback. Copyright 2008–2026 GreenSock. The [GSAP Standard License](https://gsap.com/community/standard-license/) applies separately. The generated HTML includes the GSAP runtime. Retain its notices and review the license before redistributing or adapting the player, especially for visual animation builders.
- **TypeScript** is licensed under Apache-2.0. **Vite** and **vite-plugin-singlefile** are MIT licensed. The locked JavaScript dependencies also include ISC and BSD-3-Clause licenses. Run `pnpm --dir visuals licenses list` after installing dependencies to inspect the packages on your platform.
- **Rust dependencies** include MIT, Apache-2.0, ISC, BSD-3-Clause, Unicode-3.0 and CDLA-Permissive-2.0 terms. Use `cargo metadata --locked --format-version 1` to inspect the precise versions and license expressions, including alternatives and exceptions. Review applicable notices when distributing compiled binaries.

Model services, voice services, system voices and the content of analyzed repositories are governed by their respective terms. No voice files, provider credentials or third-party editor artwork are bundled with this source release.
