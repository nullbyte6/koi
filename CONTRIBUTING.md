# Contributing to Koi

Thanks for wanting to help. Bug reports, ideas, translations and code are all welcome.

## Reporting a bug

Open an [issue](https://github.com/nullbyte6/koi/issues) with:

- What you did, what you expected and what happened.
- Your version of Koi and Windows, and your graphics card.
- The relevant lines of the logs in `%USERPROFILE%\.koi\log`.

Logs can contain your own commands, file names and searches. Read them and remove anything private
before sharing them.

## Proposing a change

For anything larger than a small fix, open an issue first, so that nobody works on something that
will not be merged.

1. Fork the repository and create a branch from `main`.
2. Build Koi as described in the [README](README.md#building-from-source).
3. Make your change, keeping it to what the change needs.
4. Run the checks:

   ```powershell
   cargo fmt --check
   ```

   ```powershell
   cargo clippy
   ```

   ```powershell
   cargo build
   ```

5. Open a pull request that says what changes, why, and how you tried it.

## Code style

The full rules are in [AGENTS.md](AGENTS.md), for people and coding agents alike. In short:

- Prefer the straightforward solution, short functions and descriptive names.
- Use standard `rustfmt` formatting, without `#[rustfmt::skip]`.
- Write the type of every variable, constant, static and closure parameter.
- Write comments only as file headers (`//!`) and above types and functions (`///`), in technical
  English. No inline comments. This applies to `.slint` files too.
- Do not add tests, test files or testing dependencies.
- Do not change `.gitignore`.

## Commits

- Start each message with `Add` (something new), `Update` (an improvement) or `Fix` (a bug fix or a
  refactor), and write it in English.
- Keep each commit to one logical change that builds on its own.
- Add important changes to [CHANGELOG.md](CHANGELOG.md), under the current day's version.

## Translations

The interface is written in English, and translations live in `translations/`, one folder per
language. Spanish, in `translations/es/LC_MESSAGES/koi.po`, is a good example to follow. A new
language also has to be offered in the settings, so open an issue first.

## License

By contributing, you agree that your work is released under the
[GNU General Public License v3.0](LICENSE).
